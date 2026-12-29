# Changelog

## v0.3.11 — 2026-12-29

- On macOS, **Find exact copies** and **Find caches** block automatic downloads
  of dataless files and folders during the search. Both explain unchecked paths
  and flag partial results. Ordinary metadata scans can still trigger downloads
  of folders.

## v0.3.10 — 2026-12-27

- On macOS and Linux, **Find caches** lists folders with a verified
  `CACHEDIR.TAG` by logical size. Open a path in the tree and see the total
  without counting nested caches twice.

## v0.3.9 — 2026-12-25

- On macOS and Linux, choose **Find exact copies** in **Largest files** to
  compare a file with same-size files in the current scan. Results group
  renamed copies by file and list hard links and unchecked paths separately.

## v0.3.8 — 2026-12-07

- Filter the desktop Largest files view by modification date in the current scan.

## v0.3.7 — 2026-12-04

- Measure allocated space for regular, compressed, and sparse files on local
  NTFS in the Windows desktop app. View both sizes in object details and compare
  allocated sizes in saved JSON snapshots.
- Add separate installation, usage, and development guides.

## v0.3.6 — 2026-12-02

- Export a finished desktop comparison as CSV with logical byte changes,
  relative paths, and partial-scan and shared-area information.

## v0.3.5 — 2026-11-23

- Add exact root-relative folder exclusions to desktop scans. Show skipped
  folders and save the rules in JSON. Comparisons use the shared area and
  report when an excluded path prevents a whole-folder change from being measured.

## v0.3.4 — 2026-11-21

- Show observed hard-link paths and filesystem link counts in file details for local Unix desktop scans. The index uses the scan memory budget, and sizes still count each path separately.

## v0.3.3 — 2026-11-07

- Compare two saved JSON snapshots without scanning: choose Before and After explicitly (current scan or either of two opened files), with file names, capture dates and direction shown.
- Check a joint memory allowance (held results, the second file, indexes and the diff) before large allocations; on refusal the open snapshots stay available with a clear reason.
- Replacing a result or changing a side resets the diff and the same-area confirmation; stale background results are never shown.
- Several files given on the command line or dropped together are read in turn.
- Add the same controls to the Android and iOS accessibility browsers.

## v0.3.2 — 2026-11-06

- Reopen large JSON snapshots with a memory budget based on the device opening them.
- Keep streaming validation, cancellation and support for JSON schemas 1–3.
- Show import failures in the native mobile accessibility browsers and keep the current result open.

## v0.3.1 — 2026-11-05

- Debounce search input for 200 ms and move filtering/sorting of large results to a bounded, cancellable worker.
- Replace per-node child vectors with a compact tree adjacency index.
- Separate navigation, tree, search and treemap state into UI modules.
- Show loading state instead of stale results and update selection without restarting search.
- Increase Android versionCode and iOS build to 10.

## v0.3.0 — 2026-11-02

- Add persistent automatic and manual scan memory budgets using platform memory readings and pressure signals.
- Replace fixed scan object caps with memory admission checks and preserve partial results with explicit stop reasons.
- Distinguish scanner estimates from process measurements; update all seven translations and mobile settings.
- Write JSON schema 3 and CSV schema 2; continue reading JSON schemas 1 and 2. Independent saved-result import limits remain.
- Reduce duplicate sorting of wide directories and fix Linux sampler visibility and Windows cgroup fixtures.


## v0.2.0 — 2026-11-01

### Added

- Open a saved JSON result with the system file dialog on desktop, Android and
  iOS (or drop a `.json` file on the desktop window, or pass it on the command
  line). It opens without scanning or reading the original folder, is marked
  "Saved result" with its capture date, and keeps unknown sizes, errors and
  partial-scan flags. Locations inside the file are never opened, revealed or
  rescanned.
- Compare a saved baseline with a scan from the same session: explicit direction
  with Swap, statuses (added, missing now, grew, shrank, same size, type
  changed, change unknown) with text labels, search, status filters, sorting by
  largest growth or decrease, a list and a folder tree, and a jump to the object
  in the baseline or current result. Totals separate additions, removals and
  changes of existing objects, never count a folder together with its contents,
  and report a confirmed (not total) change whenever part is unknown.
- Absence counts as evidence only where the other result listed the parent
  directory completely; unreadable folders, incomplete scans, unknown sizes,
  overflow and ambiguous names stay "change unknown". No rename or move detection.
- Same-area check: matching, insufficient (person may confirm; labelled as not
  technically verified) and incompatible (never compared).
- Bounded, validating import (size, object count, memory, structure, aggregates,
  versions) that runs in the background and can be cancelled.
- Mobile native browser: Open saved result, a Changes mode, and no
  "show in file manager" for saved results.

### Changed

- Exports are written as **schema 2**: `scope_identity`, per-directory
  `listing_complete` and `app_version`. Schema 1 files remain readable and are
  never treated as more precise than they were. See `docs/format.md` and
  `docs/comparison.md`.
- Version 0.2.0; Android versionCode 8; iOS build 7. Android signing and
  update rules are unchanged.


## v0.1.2 — 2026-10-29

- Keep phone screens inside system safe areas and increase secondary text size.
- Use a native Android search editor for multilingual keyboard composition.
- Display decoded Unicode locations while preserving original URIs for actions
  and exports; explain unavailable allocation metadata and retain logical sizes.

## v0.1.1 — 2026-10-29

- Use a folder-selection start screen and a compact Files/Map workspace on
  phones, with independently scrolling results, single-tap folder navigation,
  proportional size bars and separate object details.
- Move export, scan information and settings into mobile actions, and keep
  system Back navigation within the current view before returning home.
- Use provider-supplied folder names instead of encoded storage URIs in mobile
  navigation; retain the original URI in details and exports.

- Keep global search sizes and proportions tied to the scanned root; open file
  type statistics from either phone view and cancel pending folder selections
  with system Back even after browsing a nested folder.

## v0.1.0 — 2026-10-27

- Add explicit Android release signing with an owner-provided persistent key,
  certificate and version checks, and a separate protected manual CI workflow.
- Document published debug APK identities, migration and disposable upgrade checks.

## v0.1.0-alpha.3 — 2026-10-27

### Added

- Clickable file-type column headers with ascending/descending sorting by
  extension, known size, and file count, plus localized direction labels.
- Persistent language and appearance preferences, plus desktop window size,
  position, and maximized state. Restored windows stay on an available monitor.
- A per-user Windows Setup.exe, built with pinned Inno Setup 7.1.0, including
  Start menu shortcuts and registered uninstall support.
- Android adaptive, round, and monochrome launcher icons with the project glyph
  kept inside the circular safe zone.

### Fixed

- Unknown sizes no longer display a misleading zero-byte total. Partial scans
  distinguish cancellation, object limits, and metadata memory limits; incomplete
  desktop directories can be scanned separately from their object details.
- Failed preference writes are throttled, reported in the UI, and retried without
  attempting filesystem writes on every frame.
- Breadcrumbs use a labeled, horizontally scrolling path bar with separators,
  unframed ancestor links, and a distinct current folder instead of button rows.
  On narrow layouts, Back sits above the path to keep it readable with large text.
- Smaller items opens the complete virtualized group list in one action instead
  of repeatedly regrouping the remaining items. Search and sorting stay within
  the group, and Back returns to its map without losing selection.
- Compact toolbars keep phone actions readable, group export formats in a menu,
  and scroll with content instead of consuming the portrait viewport.
- Android settings respect status/navigation bars, display cutouts, the keyboard,
  and the native footer. Close, Escape, and Android Back dismiss settings.
- Android system appearance reaches the Rust UI and system-bar icon contrast.
- Windows release executables use the GUI subsystem and do not open a console.
- The map divider has a visible label and a wider drag target in both themes.
- File-type columns retain their width while scrolling past long extensions.

## v0.1.0-alpha.2 — 2026-10-26

### Added

- Direct release downloads for Windows, macOS, Linux, Android, and iOS, with
  shared SHA-256 checksums and explicit signing/runtime status.
- A macOS DMG with an Applications shortcut and Linux DEB/TAR.GZ packages,
  alongside portable ZIPs, an installable Android test APK, and separate iOS
  simulator and unsigned device archives.
- Packaging checks for disk-image contents, executable permissions, Debian
  installation paths and ownership, APK signatures, and bundled licenses.

### Changed

- Updated package versions to `0.1.0-alpha.2`; Apple bundles use `0.1.0`, build `2`.
- Included dependency notices for all target platforms and retained notices
  inside installed macOS/iOS apps and Android assets.
- Kept non-macOS runtime support experimental; publishing a build does not
  imply device or screen-reader qualification.

## v0.1.0-alpha.1 — 2026-10-26

### Added

- Background desktop scanning with progress, cancellation, explicit partial
  results, resource limits, and a configurable filesystem-boundary policy.
- Directory navigation, breadcrumbs, name/size sorting, result search, largest
  files, file-type statistics, object details, and system file-manager actions.
- Interactive squarified treemap with shared selection and grouped small items.
- Versioned JSON exports and CSV file-type summaries through system save dialogs.
- System, light, and dark appearance with a restrained neutral visual style.
- Seven interface languages and a bundled offline Japanese font.
- Recursive Android SAF and iOS document-picker analysis through bounded native
  metadata cursors, with cancellation, unknown sizes, and explicit partial results.
- Native mobile result browsing with paging, directory navigation, search, largest
  files, file-type summaries, settings, and system JSON/CSV export.
- Android retained-grant restoration and iOS scoped access for repeated scans.
- Pinned dependencies, desktop/mobile CI build checks, artifact packaging, and
  SHA-256 manifests.

### Changed

- Placed an expandable directory tree above the colored, labeled space map,
  with a resizable divider on wide windows.

- Replaced the primary UI font with bundled Inter Regular 400 and Inter Medium
  500 for headings, retaining Hack monospace and Noto Sans JP fallback.

### Fixed

- Result panes stay separate after window resizing and text scaling, with a
  scrollable fallback when the viewport cannot fit both panes.
- Selected tree rows remain visibly highlighted without hover, and nested or
  grouped selections mark their containing map tile with the selected path.

- Language selection remains open in a dedicated Settings window.
- Desktop windows use the project icon; macOS packages include a complete
  multi-resolution ICNS resource and bundle icon metadata.

- iOS Rust builds request a static library instead of prematurely linking Swift
  symbols into a dynamic library.
- iOS picker presentation supports the legacy window lifecycle used by winit.
- Native metadata results use the same generation checks as the Rust UI;
  separate scan IDs prevent stale cursor cleanup from interrupting a rescan.
- Search matches file names even when opaque provider URIs do not contain them.
- Save cancellation remains distinct from failure; export temporary files are
  removed after completion, and JSON serialization streams to disk.

This first prerelease distributes macOS arm64 binaries with SHA-256 checksums.
Other platforms remain experimental CI builds. Apple bundles use marketing
version `0.1.0`, build `1`; Cargo and Android identify `0.1.0-alpha.1`.
See the platform verification documentation for build and runtime coverage.
