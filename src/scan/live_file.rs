//! Recheck a regular file against the current local scan before and after reading.
use super::{Node, hard_links::FileStamp};
use std::{
    fs::{File, Metadata},
    io,
    path::Path,
};

// Check the handle before reading. Reopen after reading to also detect a rename
// or replacement that did not change the open handle.
pub(super) fn matches(node: &Node, stamp: FileStamp, metadata: &Metadata) -> bool {
    metadata.is_file()
        && FileStamp::from_metadata(metadata) == stamp
        && metadata.len() == node.logical.known
        && metadata.modified().ok() == node.modified
}

pub(super) fn checked_open(node: &Node, stamp: FileStamp) -> Option<File> {
    let file = open_no_follow(node.path.as_deref()?).ok()?;
    matches(node, stamp, &file.metadata().ok()?).then_some(file)
}

pub(super) fn unchanged(file: &File, node: &Node, stamp: FileStamp) -> bool {
    file.metadata().is_ok_and(|m| matches(node, stamp, &m)) && checked_open(node, stamp).is_some()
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
