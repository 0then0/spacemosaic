//! On-demand CACHEDIR.TAG checks over the files in one local scan.
use super::{
    Kind, Measure, ScanResult,
    live_file::{Error, Issue, check_handle, checked_open, protected, read_exact_at},
};
use crate::job::Job;
use std::{
    cmp::Reverse,
    collections::BTreeSet,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const SIGNATURE: &[u8; 43] = b"Signature: 8a477f597d28d172789f06886806bc55";

pub(crate) struct Directory {
    pub index: usize,
    pub nested: bool,
}

#[derive(Default)]
pub(crate) struct Matches {
    pub directories: Vec<Directory>,
    pub total: Measure,
    pub unchecked: Vec<(usize, Issue)>,
}

pub(crate) type Outcome = Result<Matches, Error>;

pub(crate) fn start(scan: Arc<ScanResult>) -> Job<Outcome> {
    Job::spawn(
        move |cancel, _| find(&scan, cancel, || {}),
        || Err(Error::Cancelled),
    )
}

// An invalid signature is a checked non-match.
fn check(scan: &ScanResult, index: usize) -> Result<bool, Issue> {
    let node = &scan.nodes[index];
    let stamp = scan
        .hard_link_groups
        .as_ref()
        .and_then(|g| g.stamp(index))
        .ok_or(Issue::Unverified)?;
    let file = checked_open(node, stamp)?;
    let mut prefix = [0; SIGNATURE.len()];
    if node.logical.known >= prefix.len() as u64 {
        read_exact_at(&file, &mut prefix, 0, node.logical.known)?;
    }
    check_handle(&file, node, stamp)?;
    Ok(&prefix == SIGNATURE)
}

pub(crate) fn find(scan: &ScanResult, cancel: &AtomicBool, after_check: impl FnMut()) -> Outcome {
    protected(|| find_protected(scan, cancel, after_check))
}

fn find_protected(
    scan: &ScanResult,
    cancel: &AtomicBool,
    mut after_check: impl FnMut(),
) -> Outcome {
    let mut found = Matches::default();
    let mut checked = Vec::new();
    for (index, node) in scan.nodes.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        if node.kind != Kind::File || node.name != "CACHEDIR.TAG" || node.parent.is_none() {
            continue;
        }
        match check(scan, index) {
            Ok(valid) => checked.push((index, valid)),
            Err(issue) => found.unchecked.push((index, issue)),
        }
        after_check();
    }
    // Reopen paths after all prefix reads. Losing a parent tag can turn a
    // nested cache into a top-level one, so settle membership before summing.
    let key = |id: usize| (Reverse(scan.nodes[id].logical.known), id);
    let mut confirmed = BTreeSet::new();
    for (index, valid) in checked {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let node = &scan.nodes[index];
        let stamp = scan
            .hard_link_groups
            .as_ref()
            .and_then(|g| g.stamp(index))
            .expect("checked path has a scan stamp");
        if let Err(issue) = checked_open(node, stamp) {
            found.unchecked.push((index, issue));
        } else if valid && let Some(parent) = node.parent {
            confirmed.insert(key(parent));
        }
    }
    for &(_, index) in &confirmed {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let node = &scan.nodes[index];
        let nested = std::iter::successors(node.parent, |&id| scan.nodes[id].parent)
            .any(|id| confirmed.contains(&key(id)));
        if !nested {
            found.total.add(node.logical);
        }
        found.directories.push(Directory { index, nested });
    }
    (!cancel.load(Ordering::Relaxed))
        .then_some(found)
        .ok_or(Error::Cancelled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        preferences::tests::Fixture,
        scan::{self, Options},
    };
    use std::{
        fs,
        os::unix::fs::{PermissionsExt, symlink},
        path::Path,
        sync::Mutex,
    };

    fn read_tree(root: &Path, options: Options) -> ScanResult {
        scan::scan(root, options, &AtomicBool::new(false), &Mutex::default())
    }

    fn search(scan: &ScanResult) -> Matches {
        find(scan, &AtomicBool::new(false), || {}).unwrap()
    }

    #[test]
    fn only_a_regular_file_with_the_exact_name_and_prefix_marks_a_cache() {
        let files = Fixture::new();
        let root = files.path().with_extension("tree");
        let tag = |dir: &str| root.join(dir).join("CACHEDIR.TAG");
        for name in ["valid", "short", "wrong", "case", "link", "fifo"] {
            fs::create_dir_all(root.join(name)).unwrap();
        }
        let bytes = [SIGNATURE.as_slice(), b"\n# cargo\n"].concat();
        fs::write(tag("valid"), &bytes).unwrap();
        fs::write(tag("short"), &SIGNATURE[..42]).unwrap();
        let mut wrong = *SIGNATURE;
        wrong[42] ^= 1;
        fs::write(tag("wrong"), wrong).unwrap();
        fs::write(root.join("case/cachedir.tag"), SIGNATURE).unwrap();
        symlink(tag("valid"), tag("link")).unwrap();
        assert!(
            std::process::Command::new("mkfifo")
                .arg(tag("fifo"))
                .status()
                .unwrap()
                .success()
        );

        let scan = read_tree(&root, Options::default());
        let found = search(&scan);
        assert!(found.unchecked.is_empty());
        assert_eq!(found.directories.len(), 1);
        assert_eq!(scan.nodes[found.directories[0].index].name, "valid");
        assert_eq!(found.total, Measure::value(Some(bytes.len() as u64)));
    }

    #[test]
    fn missing_inaccessible_and_replaced_tags_are_unchecked_even_with_valid_contents() {
        let files = Fixture::new();
        let root = files.path().with_extension("tree");
        let paths = ["missing", "replacement", "link", "denied"].map(|name| {
            let dir = root.join(name);
            fs::create_dir_all(&dir).unwrap();
            let path = dir.join("CACHEDIR.TAG");
            fs::write(&path, SIGNATURE).unwrap();
            path
        });
        let scan = read_tree(&root, Options::default());
        fs::remove_file(&paths[0]).unwrap();
        fs::rename(&paths[1], files.path()).unwrap();
        fs::copy(files.path(), &paths[1]).unwrap();
        fs::remove_file(&paths[2]).unwrap();
        symlink(&paths[1], &paths[2]).unwrap();
        fs::set_permissions(&paths[3], fs::Permissions::from_mode(0o000)).unwrap();
        let found = search(&scan);
        assert!(found.directories.is_empty());
        assert_eq!(found.unchecked.len(), paths.len());
        for path in paths {
            assert!(
                found
                    .unchecked
                    .iter()
                    .any(|&(i, _)| scan.nodes[i].path.as_ref() == Some(&path))
            );
        }
    }

    #[test]
    fn a_tag_lost_during_search_no_longer_covers_a_nested_cache() {
        let files = Fixture::new();
        let root = files.path().with_extension("tree");
        let nested = root.join("nested");
        fs::create_dir_all(&nested).unwrap();
        let parent_tag = root.join("CACHEDIR.TAG");
        fs::write(&parent_tag, SIGNATURE).unwrap();
        fs::write(nested.join("CACHEDIR.TAG"), SIGNATURE).unwrap();
        let scan = read_tree(&root, Options::default());
        let mut checked = 0;
        let found = find(&scan, &AtomicBool::new(false), || {
            checked += 1;
            if checked == 2 {
                fs::remove_file(&parent_tag).unwrap();
            }
        })
        .unwrap();
        assert_eq!(found.unchecked.len(), 1);
        assert_eq!(
            scan.nodes[found.unchecked[0].0].path.as_ref(),
            Some(&parent_tag)
        );
        assert_eq!(found.directories.len(), 1);
        let remaining = &found.directories[0];
        assert_eq!(scan.nodes[remaining.index].path.as_ref(), Some(&nested));
        assert!(!remaining.nested);
        assert_eq!(found.total, Measure::value(Some(43)));
    }

    #[test]
    fn tagged_root_counts_hard_links_by_path_and_nested_caches_once() {
        let files = Fixture::new();
        let root = files.path().with_extension("tree");
        fs::create_dir_all(root.join("a/b")).unwrap();
        fs::create_dir(root.join("ignored")).unwrap();
        fs::write(root.join("ignored/CACHEDIR.TAG"), SIGNATURE).unwrap();
        fs::write(root.join("CACHEDIR.TAG"), SIGNATURE).unwrap();
        fs::hard_link(root.join("CACHEDIR.TAG"), root.join("a/b/CACHEDIR.TAG")).unwrap();
        let mut options = Options::default();
        options.exclusions.add("ignored").unwrap();
        let scan = read_tree(&root, options);
        let found = search(&scan);
        assert_eq!(found.directories.len(), 2);
        assert_eq!(found.directories[0].index, 0);
        assert!(!found.directories[0].nested);
        assert!(found.directories[1].nested);
        assert_eq!(found.total, Measure::value(Some(86)));
    }

    #[test]
    fn partial_scan_retains_the_unknown_part_of_a_tagged_root() {
        let files = Fixture::new();
        let root = files.path().with_extension("tree");
        fs::create_dir_all(root.join("dir")).unwrap();
        fs::write(root.join("CACHEDIR.TAG"), SIGNATURE).unwrap();
        fs::write(root.join("dir/payload"), [7; 10]).unwrap();
        let scan = read_tree(
            &root,
            Options {
                node_limit: 3,
                ..Default::default()
            },
        );
        assert!(scan.limited);
        let found = search(&scan);
        assert_eq!(found.total.known, 43);
        assert!(found.total.unknown > 0);
    }

    #[test]
    fn totals_use_scan_measures_and_report_overflow() {
        let files = Fixture::new();
        let root = files.path().with_extension("tree");
        for name in ["a", "b"] {
            fs::create_dir_all(root.join(name)).unwrap();
            fs::write(root.join(name).join("CACHEDIR.TAG"), SIGNATURE).unwrap();
        }
        let mut scan = read_tree(&root, Options::default());
        scan.nodes[1].logical.known = u64::MAX;
        assert!(search(&scan).total.overflow);
    }
}
