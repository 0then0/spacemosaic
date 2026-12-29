//! Recheck a regular file against the current local scan before and after reading.
use super::{Node, hard_links::FileStamp};
use std::{fs::File, io, os::unix::fs::FileExt, path::Path};

#[cfg(target_os = "macos")]
mod policy;

#[cfg(target_os = "macos")]
pub(super) use policy::protected;

#[cfg(target_os = "linux")]
pub(super) fn protected<T>(work: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    work()
}

#[derive(Debug)]
pub(crate) enum Error {
    Cancelled,
    Source(Issue),
    #[cfg(target_os = "macos")]
    Protection(io::Error),
    #[cfg(target_os = "macos")]
    Restore(io::Error),
}

#[derive(Debug)]
pub(crate) enum Issue {
    Changed,
    Unverified,
    #[cfg(target_os = "macos")]
    Dataless,
    Io(io::Error),
}

impl From<io::Error> for Issue {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl Issue {
    // Virtual files can report an inaccurate length. Only call this a
    // change if the open handle now reports a different size from the scan.
    pub(super) fn unexpected_length(file: &File, size: u64, fallback: Self) -> Self {
        if cfg!(target_os = "macos") && file.metadata().is_ok_and(|m| m.len() != size) {
            Self::Changed
        } else {
            fallback
        }
    }

    pub(crate) fn not_local(&self) -> bool {
        // TN3150 documents EDEADLK (Darwin errno.h) for access under
        // MATERIALIZE_DATALESS_FILES_OFF. The blocker may be a parent.
        #[cfg(target_os = "macos")]
        {
            const EDEADLK: i32 = 11;
            matches!(self, Self::Dataless)
                || matches!(self, Self::Io(e) if e.raw_os_error() == Some(EDEADLK))
        }
        #[cfg(target_os = "linux")]
        false
    }

    pub(crate) fn key(&self) -> &'static str {
        match self {
            Self::Changed => "check_changed",
            _ if self.not_local() => "check_not_local",
            Self::Io(e) if e.kind() == io::ErrorKind::PermissionDenied => "permission_denied",
            Self::Io(e) if e.kind() == io::ErrorKind::NotFound => "check_missing",
            _ => "check_unavailable",
        }
    }
}

pub(super) fn read_exact_at(
    file: &File,
    buffer: &mut [u8],
    offset: u64,
    size: u64,
) -> Result<(), Issue> {
    file.read_exact_at(buffer, offset).map_err(|error| {
        if error.kind() == io::ErrorKind::UnexpectedEof {
            Issue::unexpected_length(file, size, error.into())
        } else {
            error.into()
        }
    })
}

pub(super) fn check_handle(file: &File, node: &Node, stamp: FileStamp) -> Result<(), Issue> {
    let metadata = file.metadata()?;
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const SF_DATALESS: u32 = 0x40000000; // Darwin <sys/stat.h>
        if metadata.st_flags() & SF_DATALESS != 0 {
            return Err(Issue::Dataless);
        }
    }
    let modified = match metadata.modified() {
        Ok(time) => Some(time),
        Err(error) if node.modified.is_some() => return Err(error.into()),
        Err(_) => None,
    };
    if metadata.is_file()
        && FileStamp::from_metadata(&metadata) == stamp
        && metadata.len() == node.logical.known
        && modified == node.modified
    {
        Ok(())
    } else {
        Err(Issue::Changed)
    }
}

pub(super) fn checked_open(node: &Node, stamp: FileStamp) -> Result<File, Issue> {
    let path = node.path.as_deref().ok_or(Issue::Unverified)?;
    #[cfg(all(test, target_os = "macos"))]
    policy::tests::before_open(path)?;
    let file = open_no_follow(path)?;
    check_handle(&file, node, stamp)?;
    Ok(file)
}

// Reopen after reading to detect a rename or replacement of the path.
pub(super) fn unchanged(file: &File, node: &Node, stamp: FileStamp) -> Result<(), Issue> {
    check_handle(file, node, stamp)?;
    checked_open(node, stamp)?;
    Ok(())
}

#[cfg(target_os = "macos")]
pub(super) fn open_no_follow(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    // Darwin <sys/fcntl.h>. Reject symlinks in every component and avoid
    // blocking if a regular file was replaced by a FIFO.
    const O_NOFOLLOW_ANY: i32 = 0x20000000;
    const O_NONBLOCK: i32 = 4;
    // macOS exposes temporary directories through these system aliases.
    let private;
    let path = if path.starts_with("/var") || path.starts_with("/tmp") {
        private = Path::new("/private").join(path.strip_prefix("/").unwrap());
        &private
    } else {
        path
    };
    File::options()
        .read(true)
        .custom_flags(O_NOFOLLOW_ANY | O_NONBLOCK)
        .open(path)
}

#[cfg(target_os = "linux")]
pub(super) fn open_no_follow(path: &Path) -> io::Result<File> {
    use std::{
        ffi::{CString, c_char, c_int},
        os::{
            fd::{AsRawFd, FromRawFd},
            unix::ffi::OsStrExt,
        },
    };
    unsafe extern "C" {
        fn openat(dir: c_int, name: *const c_char, flags: c_int, ...) -> c_int;
    }
    // Linux UAPI <asm/fcntl.h>. Pin each directory while opening its child:
    // O_NOFOLLOW alone only protects the last component.
    const O_NOFOLLOW: i32 = if cfg!(any(
        target_arch = "arm",
        target_arch = "aarch64",
        target_arch = "powerpc",
        target_arch = "powerpc64",
        target_arch = "m68k"
    )) {
        0x8000
    } else {
        0x20000
    };
    const O_DIRECTORY: i32 = O_NOFOLLOW / 2;
    const SPARC: bool = cfg!(any(target_arch = "sparc", target_arch = "sparc64"));
    const O_PATH: i32 = if SPARC { 0x1000000 } else { 0x200000 };
    const O_CLOEXEC: i32 = if SPARC { 0x400000 } else { 0x80000 };
    const O_NONBLOCK: i32 = if SPARC {
        0x4000
    } else if cfg!(any(target_arch = "mips", target_arch = "mips64")) {
        128
    } else {
        2048
    };
    let mut file = File::open("/")?;
    let mut components = path
        .strip_prefix("/")
        .map_err(|_| io::ErrorKind::InvalidInput)?
        .iter()
        .peekable();
    while let Some(part) = components.next() {
        let name = CString::new(part.as_bytes())?;
        let access = if components.peek().is_some() {
            // Search permission suffices for parent directories.
            O_PATH | O_DIRECTORY
        } else {
            O_NONBLOCK
        };
        let flags = O_CLOEXEC | O_NOFOLLOW | access;
        // SAFETY: the directory and NUL-terminated name live through the call.
        // No creation flags are passed, so openat needs no mode argument.
        let fd = unsafe { openat(file.as_raw_fd(), name.as_ptr(), flags) };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: openat returned a fresh descriptor owned by this function.
        file = unsafe { File::from_raw_fd(fd) };
    }
    Ok(file)
}
