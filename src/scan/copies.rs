//! Explicit, read-only comparison of regular files from one live desktop scan.
use super::{Kind, Node, ScanResult, hard_links::FileStamp};
use crate::job::Job;
use std::{
    fs::{File, Metadata},
    io,
    os::unix::fs::FileExt,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

const BLOCK: usize = 256 * 1024;

#[derive(Default, Debug)]
pub(crate) struct Matches {
    pub count: usize,
    /// (Independent copy number, node). Consecutive names can share a number.
    pub copies: Vec<(usize, usize)>,
    pub links: Vec<usize>,
    pub unchecked: Vec<usize>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Source,
    Cancelled,
}

pub(crate) type Outcome = Result<Matches, Error>;

pub(crate) fn available(scan: &ScanResult, index: usize) -> bool {
    scan.nodes.get(index).is_some_and(|node| {
        node.kind == Kind::File && node.logical.determined() && node.path.is_some()
    }) && scan
        .hard_link_groups
        .as_ref()
        .and_then(|g| g.stamp(index))
        .is_some()
}

pub(crate) fn start(scan: Arc<ScanResult>, index: usize) -> Job<Outcome> {
    Job::spawn(
        move |cancel, progress| find(&scan, index, cancel, progress, || {}),
        || Err(Error::Cancelled),
    )
}

// Check the handle before reading. Reopen after reading to also detect a rename
// or replacement that did not change the open handle.
fn matches(node: &Node, stamp: FileStamp, metadata: &Metadata) -> bool {
    metadata.is_file()
        && FileStamp::from_metadata(metadata) == stamp
        && metadata.len() == node.logical.known
        && metadata.modified().ok() == node.modified
}

fn checked_open(node: &Node, stamp: FileStamp) -> Option<File> {
    let file = open_no_follow(node.path.as_deref()?).ok()?;
    matches(node, stamp, &file.metadata().ok()?).then_some(file)
}

fn unchanged(file: &File, node: &Node, stamp: FileStamp) -> bool {
    file.metadata().is_ok_and(|m| matches(node, stamp, &m)) && checked_open(node, stamp).is_some()
}

struct Reader<'a, F> {
    cancel: &'a AtomicBool,
    progress: &'a AtomicU64,
    buffers: [Vec<u8>; 2],
    after_block: F,
}

impl<F: FnMut()> Reader<'_, F> {
    fn check(&self) -> Result<(), Error> {
        if self.cancel.load(Ordering::Relaxed) {
            Err(Error::Cancelled)
        } else {
            Ok(())
        }
    }

    /// None means the candidate could not be read. Source failures invalidate
    /// the entire operation, including previously verified copies.
    fn compare(&mut self, source: &File, other: &File, size: u64) -> Result<Option<bool>, Error> {
        let mut offset = 0;
        while offset < size {
            self.check()?;
            let n = (size - offset).min(BLOCK as u64) as usize;
            source
                .read_exact_at(&mut self.buffers[0][..n], offset)
                .map_err(|_| Error::Source)?;
            self.check()?;
            if other
                .read_exact_at(&mut self.buffers[1][..n], offset)
                .is_err()
            {
                return Ok(None);
            }
            self.progress.fetch_add(n as u64, Ordering::Relaxed);
            (self.after_block)();
            if self.buffers[0][..n] != self.buffers[1][..n] {
                return Ok(Some(false));
            }
            offset += n as u64;
        }
        // Some virtual files report a length of zero despite having content.
        self.check()?;
        if !matches!(source.read_at(&mut [0], size), Ok(0)) {
            return Err(Error::Source);
        }
        Ok(matches!(other.read_at(&mut [0], size), Ok(0)).then_some(true))
    }
}

pub(crate) fn find(
    scan: &ScanResult,
    index: usize,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    after_block: impl FnMut(),
) -> Outcome {
    if !available(scan, index) {
        return Err(Error::Source);
    }
    let groups = scan.hard_link_groups.as_ref().ok_or(Error::Source)?;
    let original = &scan.nodes[index];
    let stamp = groups.stamp(index).ok_or(Error::Source)?;
    let mut reader = Reader {
        cancel,
        progress,
        buffers: [vec![0; BLOCK], vec![0; BLOCK]],
        after_block,
    };
    reader.check()?;
    let source = checked_open(original, stamp).ok_or(Error::Source)?;
    let mut found = Matches::default();
    let mut matching_paths = Vec::new();
    for (first, node) in scan.nodes.iter().enumerate() {
        reader.check()?;
        if node.kind != Kind::File {
            continue;
        }
        let paths = groups
            .get(first)
            .map_or(std::slice::from_ref(&first), |g| g.nodes.as_slice());
        if paths[0] != first {
            continue;
        }
        // Compare an inode only once, but check every name independently.
        let mut verified = None;
        for &id in paths {
            reader.check()?;
            let candidate = &scan.nodes[id];
            if id == index || candidate.logical != original.logical {
                continue;
            }
            let Some(other_stamp) = groups.stamp(id) else {
                found.unchecked.push(id);
                continue;
            };
            if other_stamp.inode == stamp.inode {
                matching_paths.push(id);
                continue;
            }
            let equal = match verified {
                Some((prior, equal)) if prior == other_stamp => equal,
                _ => {
                    let Some(file) = checked_open(candidate, other_stamp) else {
                        found.unchecked.push(id);
                        continue;
                    };
                    let equal = reader.compare(&source, &file, original.logical.known)?;
                    reader.check()?;
                    if !unchanged(&source, original, stamp) {
                        return Err(Error::Source);
                    }
                    let Some(equal) = equal.filter(|_| {
                        file.metadata()
                            .is_ok_and(|m| matches(candidate, other_stamp, &m))
                    }) else {
                        found.unchecked.push(id);
                        continue;
                    };
                    verified = Some((other_stamp, equal));
                    equal
                }
            };
            if equal {
                matching_paths.push(id);
            } else if checked_open(candidate, other_stamp).is_none() {
                found.unchecked.push(id);
            }
        }
    }
    // Earlier matches can change while a later file is being read. Reopen
    // each name here and number only groups that still have a valid path.
    // The scan's hard-link index keeps names of one inode consecutive.
    let mut last_copy = None;
    for id in matching_paths {
        reader.check()?;
        let other = groups.stamp(id).expect("matched path has a scan stamp");
        if checked_open(&scan.nodes[id], other).is_none() {
            found.unchecked.push(id);
        } else if other.inode == stamp.inode {
            found.links.push(id);
        } else {
            if last_copy != Some(other.inode) {
                last_copy = Some(other.inode);
                found.count += 1;
            }
            found.copies.push((found.count, id));
        }
    }
    reader.check()?;
    if !unchanged(&source, original, stamp) {
        return Err(Error::Source);
    }
    Ok(found)
}

#[cfg(target_os = "macos")]
fn open_no_follow(path: &Path) -> io::Result<File> {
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
fn open_no_follow(path: &Path) -> io::Result<File> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        preferences::tests::Fixture,
        scan::{self, Options},
    };
    use std::{fs, os::unix::fs::symlink, sync::Mutex, time::UNIX_EPOCH};

    fn pair() -> (Fixture, ScanResult, usize, usize) {
        let files = Fixture::new();
        let source = files.path().with_extension("video");
        let copy = files.path().with_extension("archive");
        fs::write(&source, vec![7; BLOCK * 2 + 11]).unwrap();
        fs::copy(&source, &copy).unwrap();
        let result = scan::scan(
            source.parent().unwrap(),
            Options::default(),
            &AtomicBool::new(false),
            &Mutex::default(),
        );
        let index = result
            .nodes
            .iter()
            .position(|n| n.path.as_ref() == Some(&source))
            .unwrap();
        let other = result
            .nodes
            .iter()
            .position(|n| n.path.as_ref() == Some(&copy))
            .unwrap();
        (files, result, index, other)
    }

    fn during_read(scan: &ScanResult, source: usize, edit: impl FnOnce()) -> Outcome {
        let mut edit = Some(edit);
        let outcome = find(
            scan,
            source,
            &AtomicBool::new(false),
            &AtomicU64::new(0),
            || {
                if let Some(edit) = edit.take() {
                    edit();
                }
            },
        );
        assert!(edit.is_none());
        outcome
    }

    #[test]
    fn changes_to_an_already_read_block_invalidate_the_path_or_the_whole_search() {
        for original in [false, true] {
            let (_files, scan, source, other) = pair();
            let node = &scan.nodes[if original { source } else { other }];
            let outcome = during_read(&scan, source, || {
                let file = File::options()
                    .write(true)
                    .open(node.path.as_ref().unwrap())
                    .unwrap();
                file.write_all_at(&[0], 0).unwrap();
                file.set_modified(UNIX_EPOCH).unwrap();
            });
            if original {
                assert_eq!(outcome.unwrap_err(), Error::Source);
            } else {
                let found = outcome.unwrap();
                assert_eq!(found.unchecked, [other]);
                assert_eq!(found.count, 0);
            }
        }
    }

    #[test]
    fn a_replaced_path_is_never_followed_even_when_it_points_to_the_same_inode() {
        let (files, scan, source, other) = pair();
        let path = scan.nodes[other].path.as_ref().unwrap();
        let moved = files.path().with_extension("moved");
        let found = during_read(&scan, source, || {
            fs::rename(path, &moved).unwrap();
            symlink(&moved, path).unwrap();
        })
        .unwrap();
        assert_eq!(found.unchecked, [other]);
        assert!(open_no_follow(path).is_err());
        let progress = AtomicU64::new(0);
        let found = find(&scan, source, &AtomicBool::new(false), &progress, || {}).unwrap();
        assert_eq!(found.unchecked, [other]);
        assert_eq!(progress.load(Ordering::Relaxed), 0);
        assert_eq!(
            find(&scan, other, &AtomicBool::new(false), &progress, || {}).unwrap_err(),
            Error::Source
        );
    }

    #[test]
    fn replacement_with_matching_length_and_mtime_is_rejected_before_reading() {
        let (files, scan, source, other) = pair();
        let node = &scan.nodes[other];
        let path = node.path.as_ref().unwrap();
        fs::rename(path, files.path()).unwrap();
        fs::copy(files.path(), path).unwrap();
        File::options()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(node.modified.unwrap())
            .unwrap();
        let found = find(
            &scan,
            source,
            &AtomicBool::new(false),
            &AtomicU64::new(0),
            || panic!("read replacement"),
        )
        .unwrap();
        assert_eq!(found.unchecked, [other]);
    }

    #[test]
    fn a_copy_removed_while_reading_another_is_unchecked_before_delivery() {
        let files = Fixture::new();
        let root = files.path().with_extension("copies");
        fs::create_dir(&root).unwrap();
        for name in ["original", "first", "second"] {
            fs::write(root.join(name), [7; 16]).unwrap();
        }
        let scan = scan::scan(
            &root,
            Options::default(),
            &AtomicBool::new(false),
            &Mutex::default(),
        );
        let source = scan
            .nodes
            .iter()
            .position(|n| n.name == "original")
            .unwrap();
        // Use the scanner's actual order, which depends on the filesystem.
        let mut candidates = (1..scan.nodes.len()).filter(|&id| id != source);
        let removed = candidates.next().unwrap();
        let remaining = candidates.next().unwrap();
        let mut blocks = 0;
        let found = find(
            &scan,
            source,
            &AtomicBool::new(false),
            &AtomicU64::new(0),
            || {
                blocks += 1;
                if blocks == 2 {
                    fs::remove_file(scan.nodes[removed].path.as_ref().unwrap()).unwrap();
                }
            },
        )
        .unwrap();
        assert_eq!(blocks, 2);
        assert_eq!(found.unchecked, [removed]);
        assert_eq!(found.count, 1);
        assert_eq!(found.copies, [(1, remaining)]);
    }

    #[test]
    fn cancellation_stops_between_blocks() {
        let (_files, scan, source, _) = pair();
        let progress = AtomicU64::new(0);
        let cancel = AtomicBool::new(false);
        let outcome = find(&scan, source, &cancel, &progress, || {
            cancel.store(true, Ordering::Relaxed)
        });
        assert_eq!(outcome.unwrap_err(), Error::Cancelled);
        assert_eq!(progress.load(Ordering::Relaxed), BLOCK as u64);
    }
}
