# Testing SpaceMosaic

Run checks on a disposable directory or simulator. For platform coverage, report
compilation, package inspection, and runtime verification separately. See the
[CI workflow](../.github/workflows/ci.yml) for the automated job definitions and
[CI runs](https://github.com/0then0/spacemosaic/actions/workflows/ci.yml) for their results.

## Automated checks

From the repository root, after [setting up the development tools](building.md):

```sh
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo test --locked --no-default-features
```

The test suite covers filesystem traversal, unknown sizes and partial results,
provider protocol fixtures, cancellation and memory limits, JSON validation and
round trips, comparison, and UI navigation and layout. Rust integration tests
live in `tests/`. Headless UI tests live in `src/ui/tests.rs`. Native dialogs,
real provider behavior, and assistive technologies require runtime checks.

## Package checks

Build and package locally on the intended desktop platform before running the
packaging checks:

```sh
cargo build --release --locked
python3 scripts/package-desktop.py
python3 -m unittest discover -s tests -p 'test_*.py'
```

Platform-specific tests inspect the macOS DMG, icon and signature, the Windows
GUI executable and disposable installer lifecycle, or the Linux archives and
DEB. Android signing configuration tests can run independently:

```sh
python3 -m unittest discover -s tests -p 'test_android_distribution.py'
```

Use the [mobile build instructions](building.md#android) for native builds and
the [Android distribution guide](android-distribution.md#upgrade-verification-on-a-disposable-emulator)
for a disposable APK upgrade.

## Manual checks

Use a folder with nested directories, an empty file, a known-size file,
a file without an extension, and long or non-Latin names.

- **Scan and browse.** Confirm sizes, search, navigation and selection in the
  tree and map. Cancel or replace a scan and verify that the displayed result
  belongs to the active scan. Test unreadable entries and folder exclusions.
- **Allocation.** Where supported, inspect empty, sparse, and compressed files
  and compare reported allocation with the host's filesystem tools. Check that
  links are skipped and that unknown allocation remains distinct from zero.
- **Save and compare.** Export two scans of the same folder after adding,
  removing and resizing files. Open both JSON files after restarting the app,
  verify Before/After, swap direction, and follow a change into its source
  result. Open one after renaming the original folder. Try a damaged JSON file,
  and verify that the existing result stays open.
- **Presentation and accessibility.** Try narrow and wide layouts, large text,
  language and theme changes, keyboard navigation, and the platform screen
  reader. Restart after changing saved preferences and check restored state.
- **Mobile providers.** Try picker cancellation, revoked access, an offline or
  incomplete provider, rotation, and background/foreground transitions. Test a
  folder with more than one provider page, cancel during a blocked request, and
  immediately start another scan. Check JSON/CSV saving at a local and provider
  destination, including cancelled saves and failed writes.
- **Mobile accessibility.** Use TalkBack or VoiceOver with the native folder
  browser. Check picker return, Back, nested navigation, comparison, and export.

When reporting results, include the commit, OS version, architecture, toolchain
and commands. Include the device or simulator model for runtime checks and the
artifact checksum and signing status for distribution checks. Use synthetic paths
and keep provider grants and signing credentials private.
