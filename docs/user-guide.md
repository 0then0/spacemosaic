# User guide

## Scan a folder

Choose a folder to start a background scan. On desktop, you can also drag a
folder into the window or pass its path on the command line. On a phone, use
**Files** and **Map** to switch views and **More** to find settings and export.
Android and iOS also offer an accessible folder browser with native controls.

Use the directory tree, breadcrumbs, search, **Largest files**, and file-type
statistics to locate objects. Select an object to inspect its sizes and location.
Use **Smaller items** to open the list represented by a grouped map tile.

In **Largest files** on desktop, enter a date in **Modified before**
(`YYYY-MM-DD`) to find files last modified before the start of that day in
local time. Combine it with search and sort by logical size or allocated space.
The list reports how many matching files it skipped because their modification
date is unknown. Use **Reset date** to restore the results for the current search.
In a compact desktop window, open **Search and sort** next to the search field
to edit or reset the date. The filter is available for the current local scan.

On desktop, add rules in **Folder exclusions** before starting or repeating a
scan. Enter exact paths relative to the selected root, such as `.git` or
`packages/web/node_modules`, matching each component's spelling and case.
Each scan records its own rules and the paths it skipped. **Complete within
scope** means that scanning finished for the area covered by those rules.

## Understand sizes and partial results

**Logical size** is the length of a file. **Allocated space** is the storage
reported by the filesystem for the file. The two can differ because of
allocation units, compression and sparse regions. Unix metadata provides
allocation where supported. Windows builds with [NTFS allocation support](../CHANGELOG.md)
measure ordinary, compressed and sparse files on local NTFS. Android storage
providers report logical sizes when available. See
[architecture](architecture.md#native-storage-access) for platform storage details.

SpaceMosaic counts hard-linked files per path. On supported Unix desktops,
details show other paths found during the current scan and the filesystem link
count. For example, **Found 1 of 2 links** means one path was observed, possibly
because the other is outside the scan scope. Shared blocks and links affect
how much storage deletion would reclaim.

Symbolic links and Windows reparse points are skipped. Unix scans stay on the
selected filesystem by default. Change the filesystem-boundary option in
**Settings** before rescanning if you need to include mounted filesystems.

A scan observes live metadata. Read errors, disappearing files, missing provider
metadata, cancellation, and memory limits may leave measurements unknown or the
result partial. A confirmed zero still appears as zero. For an incomplete
directory, **Scan this folder separately** on desktop starts a new scan with
that folder as the root. See [scan memory policy](memory.md) for memory settings.

## Save and compare scans

Export JSON to keep the tree, sizes, capture time, exclusions, and partial-result
information. Open it later with **Open saved result**, or drop it onto the
desktop window. Opening JSON uses the saved data. You can compare two saved scans
or a saved scan and the current scan.

Choose **Before** and **After** explicitly. Comparisons use the shared scope and
flag unknown changes. When both results contain allocation measurements, select
**Allocated space** to inspect that dimension. Desktop comparisons can also be
exported as CSV with logical-byte changes. See [comparing results](comparison.md)
and [result format](format.md).

## Preferences and privacy

Open **Settings** to choose appearance, language, text size, or the scan memory
policy. The interface is available in English, Russian, Spanish, German,
French, Japanese and Brazilian Portuguese. Language and appearance choices
are stored locally. Text size applies to the current session.

Desktop settings, including window size and placement, are stored in
`%APPDATA%\SpaceMosaic` on Windows, `~/Library/Application Support/SpaceMosaic`
on macOS, and `$XDG_CONFIG_HOME/spacemosaic` (or `~/.config/spacemosaic`) on
Linux. Wayland compositors manage window placement. On mobile, settings live
in the app's private storage.

SpaceMosaic uses read-only metadata access for files in the selected scope.
It keeps scan results in memory until you export them. File names, paths, and
provider identifiers can appear in exports, so review a snapshot before sharing
it. A cloud provider may use its own connection to return metadata.
Android may retain an operating-system read grant for the selected folder.
See the [security policy](../SECURITY.md) for export privacy and reporting.
