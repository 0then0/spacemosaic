# Architecture

SpaceMosaic uses one Rust crate and platform bridges. The Rust code handles
storage metadata, result processing, geometry, and rendering. The native
bridges provide platform storage access and mobile controls.

## Rust modules

- `scan`: local and provider metadata traversal, aggregate size measures, bounded background
  scheduling, result filtering, file-type summaries, and export.
- `treemap`: squarified rectangle layout and hit testing, independent of egui.
- `import`: bounded, validating import of exported JSON ([format](format.md)).
- `compare`: scope assessment and the Before/After diff with a memory allowance ([comparison](comparison.md)).
- `job`: cancellable imports, snapshot comparisons, cache and exact copy searches.
  One heavy job runs at a time. Superseded jobs cannot deliver.
- `bridge`: picker acknowledgements and generation-based isolation.
- `provider`: bounded native metadata pages behind the `scan::Storage` cursor.
- `mobile`: paged result access, native commands, and asynchronous save handoff.
- `i18n`: embedded catalogs, language negotiation, and display formatting.
- `theme`: paired light/dark palettes and the system-theme preference.
- `ui`: application coordination and shared presentation helpers. `ui/app.rs`
  handles scanning, preferences and the workspace; `navigation`, `tree`, `search`
  and `treemap` own their respective state and operations. `phone` and `saved`
  provide mobile and saved-result/comparison views.

One scanner worker processes requests. At most one replacement request waits;
submitting another cancels the active session and replaces the pending request.
Each job has its own result channel, cancellation token, and progress snapshot.
The UI only polls its current job, so an old result cannot replace a new one.
Desktop filesystem calls cannot be forcibly interrupted; the worker checks
cancellation between operations. Native providers additionally cancel Android
query signals or iOS file coordination. Providers may still take time to return.
Progress publication is throttled to 100 ms.

Nodes have stable indices within a result, with parent indices preceding
children. A reverse pass aggregates size measures without recursive stack use.
Known bytes, unknown measurements, and overflow are separate fields. Hard links
are counted per path. Symlinks and Windows reparse points are not followed.
Native path bytes/UTF-16 are retained in JSON alongside a human-readable path.
Schema 3 adds explicit memory stop reasons and diagnostics; schema 2 adds scope identity and per-directory listing state; schema 1 stays readable
(see [format](format.md)). Schema 1 also permits an optional `limit_reason` field (`node_limit` or
`memory_limit`) when `limited` is true. Older schema-1 exports without that field
remain readable and receive a generic resource-limit explanation. Cancellation
continues to use the separate `cancelled` flag. These machine fields do not
depend on the UI language.

On macOS and Linux, the desktop hard-link index retains the device, inode
and change time alongside each regular file's existing size and modification
time. The scan budget covers the index. These observations stay out of JSON.
Both on-demand searches use `scan::live_file` to check open handles against
the scan and reopen paths without following symlinks after reading.
This detects changes during a check but cannot freeze the filesystem.
**Find exact copies** starts `scan::copies`. It reads same-size regular
files from the live scan in two 256 KiB buffers, checks cancellation between
reads and retains node indices for display. **Find caches** starts
`scan::caches`, which reads at most 43 bytes per regular `CACHEDIR.TAG` in
the scan. It reuses directory measures and parent indices to exclude nested
caches from the total. Neither search changes the scan or its exports.

On Windows, the scanner uses a metadata-only handle opened with
`FILE_FLAG_OPEN_REPARSE_POINT` and `FILE_FLAG_OPEN_NO_RECALL`. It skips reparse
points and offline or recall-marked files for allocation. The handle must have
a local volume GUID path and report NTFS before its allocation is queried.
For an ordinary stream, the `FileStandardInfo` query returns the space
allocated to the stream in `AllocationSize`. For compressed streams, the
`FileCompressionInfo` query returns the space occupied by the compressed data in
`CompressedFileSize`. For sparse streams, the same field reports the space
allocated to the stream's regions, with holes contributing zero.
A successful zero is a measured value. These observations describe the file's
data stream and are counted per path. See
[FILE_STANDARD_INFO](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_standard_info),
[volume GUID paths](https://learn.microsoft.com/en-us/windows/win32/api/fileapi/nf-fileapi-getfinalpathnamebyhandlew), and
[MS-FSA FileCompressionInformation](https://learn.microsoft.com/en-us/openspecs/windows_protocols/ms-fsa/484bc722-6440-49a0-982a-9ba27cddf513).

The UI caches filtered rows and map membership when navigation or filters
change. Search input is debounced for 200 ms; clearing it skips the debounce.
For results with at least 50,000 nodes, filtering and sorting
(including the Largest page and grouped items) run on one lazy background
worker. There is at most one active and one pending request. New input cancels
the previous job immediately, and navigation/result replacement drops its
response channel. Filtering and merge sorting check cancellation between
bounded batches. Smaller results use the same filtering/sorting operation
synchronously after the debounce. Pending requests show a loading indicator
instead of rows or map tiles from the previous scope. Selecting an existing
match updates the shared selection without rerunning its search.

The tree index uses a contiguous edge array and an offset array, with no
per-node Vec headers or per-directory allocations. On 64-bit targets, a tree
with N nodes and N-1 edges needs 16N bytes for these arrays, excluding visible
rows and expansion state. The UI virtualizes the object list and paints at
most 96 map rectangles; remaining positive-size objects expand through a grouped
list. Zero/unknown weights have no invented rectangle area. Selection remains available in the
object list and details panel.

## Native storage access

Desktop uses `rfd` for directory and export dialogs. Linux uses the desktop
portal backend rather than a bundled GTK application. File-manager actions
invoke fixed system applications with argument arrays, never shell command
strings assembled from file names.

Android uses a `NativeActivity` bridge with SAF tree selection, opaque content
URIs, read-only grants, and query cancellation signals. Retained grants are
checked before restoring the last selected tree. iOS uses UIKit document
picking, balanced security-scoped access, immediately available metadata-only
file coordination, and a temporary file presenter. Picker presentation supports
both scene windows and the legacy window used by winit 0.30.

Rust controls recursive traversal through `scan::Storage`. Each native cursor
opens one directory and returns pages of at most 32 entries and 256 KiB. Rust
aggregates directory sizes from children, retains unknown values and partial
errors, rejects repeated directory locators, and never follows reported links.
Provider URIs remain opaque; Android URIs are never converted to POSIX paths.
Provider identity cannot prove unique block ownership or enforce desktop mount
boundaries. Android allocation sizes remain unknown.

Picker generations isolate selections; distinct monotonic scan IDs also
isolate rescans of the same selection. Late close/cancel callbacks cannot
terminate a newer cursor. Cancellation is recorded before cursor registration
to cover races with queued work. Scan memory uses the adaptive
[policy](memory.md), independently of the bounded page protocol. The result
stays in RAM and has no normal fixed object cap. Critical callbacks also carry
scan-specific IDs and cannot interrupt a newer cursor.

Native list controls page through the same completed Rust result. They do not
walk storage separately. Requests run off the main thread and coalesce during
search or progress updates. Native commands have a bounded queue and reject
stale picker generations and result-row actions during rescanning.

Opening a saved result: desktop reads the chosen file; Android uses `ACTION_OPEN_DOCUMENT`
and iOS a copying document picker, each copying only that file (bounded) to private
temporary storage that Rust reads and deletes. Recorded locators are never actionable.

Exports stream JSON or write the CSV summary to an app-private temporary file.
Android uses `ACTION_CREATE_DOCUMENT` and copies only this export to the
selected output URI. iOS uses a document export picker. Completion, cancellation,
and failure have separate outcomes; matching callbacks remove temporary files.
No source-provider content is read or modified by export.

## Themes and accessibility

The system preference delegates appearance selection to egui's OS theme input;
light and dark choices explicitly override it. Both palettes use neutral
surface steps, no shadows, and a sage section-label accent. Typography and
contrast are tested separately from the storage logic. Animations are disabled.

Desktop enables AccessKit. Mobile uses native browser controls because the
selected egui integration does not supply a complete cross-platform mobile
accessibility adapter. Native controls still require VoiceOver/TalkBack testing;
this project does not claim platform-wide accessibility conformance.

## Dependency updates

See [the toolchain pin](../rust-toolchain.toml) and the [Cargo manifest](../Cargo.toml)
for Rust, eframe, and target-specific dependencies. The manifest pins
`fastframe-i18n` to a commit for system-language detection and BCP 47 tags.

For a fastframe update, review the relevant upstream module, MSRV, and egui
versions; change the immutable commit and lockfile together. Run `cargo tree
-i egui`, format, Clippy, tests, desktop builds, and both mobile build scripts.
Repeat picker and accessibility checks when integration changes. A git `rev`
may need a manual update even when Dependabot has no pending PR.

Dependabot runs monthly with two open version-update PRs per ecosystem. Cargo,
GitHub Actions, and Android Gradle tooling group compatible minor/patch changes;
major changes remain separate. Security updates are not disabled.

Update Gradle wrapper scripts/JAR, distribution URL, and its official SHA-256
together, after checking the Android Gradle Plugin compatibility requirements.
The current wrapper JAR comes from Gradle v8.13.0, SHA-256
`81a82aaea5abcc8ff68b3dfcb58b3c3c429378efd98e7433460610fecd7ae45f`.

## Reference APIs

- [eframe API](https://docs.rs/eframe/)
- [fastframe](https://fastframe.dev/)
- [Android Storage Access Framework](https://developer.android.com/training/data-storage/shared/documents-files)
- [Apple directory access](https://developer.apple.com/documentation/uikit/providing-access-to-directories)
- [Apple metadata-only coordination](https://developer.apple.com/documentation/foundation/nsfilecoordinator/readingoptions/immediatelyavailablemetadataonly)
- [Apple accessibility guidelines](https://developer.apple.com/design/human-interface-guidelines/accessibility)
- [Android accessibility guidelines](https://developer.android.com/guide/topics/ui/accessibility/apps)
