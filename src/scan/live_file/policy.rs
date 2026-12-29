//! Darwin <sys/resource.h>, getiopolicy_np(3) and Apple TN3150.
use super::Error;
use std::{ffi::c_int, io};

const IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES: c_int = 3;
const IOPOL_SCOPE_THREAD: c_int = 1;
const IOPOL_MATERIALIZE_DATALESS_FILES_OFF: c_int = 1;

unsafe extern "C" {
    fn getiopolicy_np(iotype: c_int, scope: c_int) -> c_int;
    fn setiopolicy_np(iotype: c_int, scope: c_int, policy: c_int) -> c_int;
}

fn current() -> io::Result<c_int> {
    // SAFETY: both arguments are integer constants from the Darwin SDK.
    let value = unsafe {
        getiopolicy_np(
            IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
            IOPOL_SCOPE_THREAD,
        )
    };
    if value < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(value)
    }
}

fn set(value: c_int) -> io::Result<()> {
    #[cfg(test)]
    if tests::FAIL_SET.get() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }

    // SAFETY: this changes only the calling thread, using a documented value
    // or the previous policy returned by getiopolicy_np.
    let status = unsafe {
        setiopolicy_np(
            IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
            IOPOL_SCOPE_THREAD,
            value,
        )
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

// Keep the guard inside this synchronous call. Even a metadata lookup can
// materialize an intermediate directory, so run no path operations outside it.
pub(in crate::scan) fn protected<T>(work: impl FnOnce() -> Result<T, Error>) -> Result<T, Error> {
    struct Restore(c_int);
    impl Drop for Restore {
        fn drop(&mut self) {
            // Also restore during unwinding or retry a failed explicit restore.
            let _ = set(self.0);
        }
    }

    let previous = current().map_err(Error::Protection)?;
    set(IOPOL_MATERIALIZE_DATALESS_FILES_OFF).map_err(Error::Protection)?;
    let guard = Restore(previous);
    let result = work();
    set(previous).map_err(Error::Restore)?;
    std::mem::forget(guard);
    result
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::{
        preferences::tests::Fixture,
        scan::{self, Options, ScanResult, caches, copies, live_file::Issue},
    };
    use std::{
        cell::{Cell, RefCell},
        fs,
        path::{Path, PathBuf},
        sync::{
            Mutex,
            atomic::{AtomicBool, AtomicU64, Ordering},
        },
    };

    thread_local! {
        pub(super) static FAIL_SET: Cell<bool> = const { Cell::new(false) };
        static DATALESS: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }

    pub(in crate::scan::live_file) fn before_open(path: &Path) -> io::Result<()> {
        assert!(!FAIL_SET.get(), "path accessed despite policy failure");
        assert_eq!(current().unwrap(), IOPOL_MATERIALIZE_DATALESS_FILES_OFF);
        if DATALESS.with_borrow(|p| p.as_ref().is_some_and(|p| path.starts_with(p))) {
            return Err(io::Error::from_raw_os_error(11)); // Darwin EDEADLK
        }
        Ok(())
    }

    fn tree() -> (Fixture, ScanResult, usize) {
        let files = Fixture::new();
        let root = files.path();
        for dir in ["local", "remote"] {
            fs::create_dir_all(root.join(dir)).unwrap();
            fs::write(root.join(dir).join("copy"), b"same").unwrap();
            fs::write(
                root.join(dir).join("CACHEDIR.TAG"),
                b"Signature: 8a477f597d28d172789f06886806bc55",
            )
            .unwrap();
        }
        fs::write(root.join("source"), b"same").unwrap();
        let scan = scan::scan(
            &root,
            Options::default(),
            &AtomicBool::new(false),
            &Mutex::default(),
        );
        let index = scan.nodes.iter().position(|n| n.name == "source").unwrap();
        (files, scan, index)
    }

    #[test]
    fn both_searches_stop_before_open_when_policy_setup_fails() {
        let (_files, scan, source) = tree();
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let old = current().unwrap();
        FAIL_SET.set(true);
        assert!(matches!(
            copies::find(&scan, source, &cancel, &progress, || panic!()),
            Err(Error::Protection(_))
        ));
        assert!(matches!(
            caches::find(&scan, &cancel, || panic!()),
            Err(Error::Protection(_))
        ));
        FAIL_SET.set(false);
        assert_eq!(current().unwrap(), old);
        assert_eq!(progress.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn reused_thread_restores_policy_after_success_source_error_and_cancellation() {
        let (files, scan, source) = tree();
        let cancel = AtomicBool::new(false);
        let progress = AtomicU64::new(0);
        let old = current().unwrap();
        const ON: c_int = 2;
        set(ON).unwrap();
        let found = copies::find(&scan, source, &cancel, &progress, || {
            assert_eq!(current().unwrap(), IOPOL_MATERIALIZE_DATALESS_FILES_OFF);
        })
        .unwrap();
        assert_eq!(found.count, 2);
        assert_eq!(current().unwrap(), ON);

        DATALESS.replace(Some(files.path().join("source")));
        let error = copies::find(&scan, source, &cancel, &progress, || panic!()).unwrap_err();
        assert!(matches!(error, Error::Source(issue) if issue.not_local()));
        assert_eq!(current().unwrap(), ON);
        DATALESS.replace(None);

        let result = caches::find(&scan, &cancel, || cancel.store(true, Ordering::Relaxed));
        assert!(matches!(result, Err(Error::Cancelled)));
        assert_eq!(current().unwrap(), ON);
        set(old).unwrap();
    }

    #[test]
    fn dataless_leaf_or_parent_skips_only_affected_paths() {
        let (files, scan, source) = tree();
        let cancel = AtomicBool::new(false);
        let remote = files.path().join("remote");
        for parent in [false, true] {
            let block = |name| {
                DATALESS.replace(Some(if parent {
                    remote.clone()
                } else {
                    remote.join(name)
                }))
            };
            let check = |paths: &[(usize, Issue)], name| {
                assert_eq!(paths.len(), 1);
                let (id, issue) = &paths[0];
                assert_eq!(scan.nodes[*id].path.as_ref(), Some(&remote.join(name)));
                assert_eq!(issue.key(), "check_not_local");
                assert!(matches!(issue, Issue::Io(e) if e.raw_os_error() == Some(11)));
            };

            block("copy");
            let found = copies::find(&scan, source, &cancel, &AtomicU64::new(0), || {}).unwrap();
            assert_eq!(found.count, 1);
            assert_eq!(
                scan.nodes[found.copies[0].1].path.as_ref(),
                Some(&files.path().join("local/copy"))
            );
            check(&found.unchecked, "copy");

            block("CACHEDIR.TAG");
            let found = caches::find(&scan, &cancel, || {}).unwrap();
            assert_eq!(found.directories.len(), 1);
            assert_eq!(scan.nodes[found.directories[0].index].name, "local");
            check(&found.unchecked, "CACHEDIR.TAG");
        }
        DATALESS.replace(None);
    }

    #[test]
    fn permission_denial_and_ambiguous_io_are_not_download_refusals() {
        for errno in [1, 13] {
            let issue = Issue::from(io::Error::from_raw_os_error(errno));
            assert_eq!(issue.key(), "permission_denied");
        }
        assert_eq!(
            Issue::from(io::Error::from_raw_os_error(5)).key(),
            "check_unavailable"
        );
        assert_eq!(
            Issue::from(io::Error::from_raw_os_error(11)).key(),
            "check_not_local"
        );
    }
}
