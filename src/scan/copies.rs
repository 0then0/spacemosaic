//! Explicit, read-only comparison of regular files from one live desktop scan.
use super::{
    Kind, ScanResult,
    live_file::{Error, Issue, check_handle, checked_open, protected, read_exact_at, unchanged},
};
use crate::job::Job;
use std::{
    fs::File,
    os::unix::fs::FileExt,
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
    pub unchecked: Vec<(usize, Issue)>,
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

    /// The inner result belongs to this candidate. Source failures invalidate
    /// the entire operation, including previously verified copies.
    fn compare(
        &mut self,
        source: &File,
        other: &File,
        size: u64,
    ) -> Result<Result<bool, Issue>, Error> {
        let mut offset = 0;
        while offset < size {
            self.check()?;
            let n = (size - offset).min(BLOCK as u64) as usize;
            read_exact_at(source, &mut self.buffers[0][..n], offset, size)
                .map_err(Error::Source)?;
            self.check()?;
            if let Err(issue) = read_exact_at(other, &mut self.buffers[1][..n], offset, size) {
                return Ok(Err(issue));
            }
            self.progress.fetch_add(n as u64, Ordering::Relaxed);
            (self.after_block)();
            if self.buffers[0][..n] != self.buffers[1][..n] {
                return Ok(Ok(false));
            }
            offset += n as u64;
        }
        // Some virtual files report a length of zero despite having content.
        self.check()?;
        let check_end = |file: &File| -> Result<(), Issue> {
            if file.read_at(&mut [0], size)? == 0 {
                Ok(())
            } else {
                Err(Issue::unexpected_length(file, size, Issue::Unverified))
            }
        };
        check_end(source).map_err(Error::Source)?;
        Ok(check_end(other).map(|()| true))
    }
}

pub(crate) fn find(
    scan: &ScanResult,
    index: usize,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    after_block: impl FnMut(),
) -> Outcome {
    protected(|| find_protected(scan, index, cancel, progress, after_block))
}

fn find_protected(
    scan: &ScanResult,
    index: usize,
    cancel: &AtomicBool,
    progress: &AtomicU64,
    after_block: impl FnMut(),
) -> Outcome {
    if !available(scan, index) {
        return Err(Error::Source(Issue::Unverified));
    }
    let groups = scan
        .hard_link_groups
        .as_ref()
        .ok_or(Error::Source(Issue::Unverified))?;
    let original = &scan.nodes[index];
    let stamp = groups
        .stamp(index)
        .ok_or(Error::Source(Issue::Unverified))?;
    let mut reader = Reader {
        cancel,
        progress,
        buffers: [vec![0; BLOCK], vec![0; BLOCK]],
        after_block,
    };
    reader.check()?;
    let source = checked_open(original, stamp).map_err(Error::Source)?;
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
                found.unchecked.push((id, Issue::Unverified));
                continue;
            };
            if other_stamp.inode == stamp.inode {
                matching_paths.push(id);
                continue;
            }
            let equal = match verified {
                Some((prior, equal)) if prior == other_stamp => equal,
                _ => {
                    let file = match checked_open(candidate, other_stamp) {
                        Ok(file) => file,
                        Err(issue) => {
                            found.unchecked.push((id, issue));
                            continue;
                        }
                    };
                    let equal = reader.compare(&source, &file, original.logical.known)?;
                    reader.check()?;
                    unchanged(&source, original, stamp).map_err(Error::Source)?;
                    let equal = match equal.and_then(|equal| {
                        check_handle(&file, candidate, other_stamp)?;
                        Ok(equal)
                    }) {
                        Ok(equal) => equal,
                        Err(issue) => {
                            found.unchecked.push((id, issue));
                            continue;
                        }
                    };
                    verified = Some((other_stamp, equal));
                    equal
                }
            };
            if equal {
                matching_paths.push(id);
            } else if let Err(issue) = checked_open(candidate, other_stamp) {
                found.unchecked.push((id, issue));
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
        if let Err(issue) = checked_open(&scan.nodes[id], other) {
            found.unchecked.push((id, issue));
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
    unchanged(&source, original, stamp).map_err(Error::Source)?;
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        preferences::tests::Fixture,
        scan::{self, Options, live_file::open_no_follow},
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
    #[cfg(target_os = "macos")]
    fn resizing_during_comparison_reports_a_changed_file() {
        for original in [false, true] {
            for size in [0, (BLOCK * 3) as u64] {
                let (_files, scan, source, other) = pair();
                let node = &scan.nodes[if original { source } else { other }];
                let outcome = during_read(&scan, source, || {
                    File::options()
                        .write(true)
                        .open(node.path.as_ref().unwrap())
                        .unwrap()
                        .set_len(size)
                        .unwrap();
                });
                if original {
                    assert!(
                        matches!(outcome, Err(Error::Source(Issue::Changed))),
                        "{outcome:?}"
                    );
                } else {
                    let found = outcome.unwrap();
                    assert_eq!(found.count, 0);
                    assert!(
                        matches!(found.unchecked.as_slice(), [(id, Issue::Changed)] if *id == other),
                        "{found:?}"
                    );
                }
            }
        }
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
                assert!(matches!(outcome, Err(Error::Source(Issue::Changed))));
            } else {
                let found = outcome.unwrap();
                assert!(
                    matches!(found.unchecked.as_slice(), [(id, Issue::Changed)] if *id == other)
                );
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
        assert!(
            matches!(found.unchecked.as_slice(), [(id, Issue::Changed | Issue::Io(_))] if *id == other)
        );
        assert!(open_no_follow(path).is_err());
        let progress = AtomicU64::new(0);
        let found = find(&scan, source, &AtomicBool::new(false), &progress, || {}).unwrap();
        assert!(matches!(found.unchecked.as_slice(), [(id, Issue::Io(_))] if *id == other));
        assert_eq!(progress.load(Ordering::Relaxed), 0);
        assert!(matches!(
            find(&scan, other, &AtomicBool::new(false), &progress, || {}),
            Err(Error::Source(Issue::Io(_)))
        ));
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
        assert!(matches!(found.unchecked.as_slice(), [(id, Issue::Changed)] if *id == other));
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
        assert!(
            matches!(found.unchecked.as_slice(), [(id, Issue::Io(e))] if *id == removed && e.kind() == std::io::ErrorKind::NotFound)
        );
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
        assert!(matches!(outcome, Err(Error::Cancelled)));
        assert_eq!(progress.load(Ordering::Relaxed), BLOCK as u64);
    }
}
