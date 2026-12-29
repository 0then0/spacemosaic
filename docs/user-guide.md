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

### Cloud files on macOS

An ordinary scan lists folders and reads metadata. macOS may download folder
contents to resolve a path, even for a metadata request. The scan does not
block these downloads.

**Find exact copies** and **Find caches** ask macOS to block automatic
downloads of [dataless files and folders](https://developer.apple.com/documentation/technotes/tn3150-getting-ready-for-data-less-files)
on the search thread before it looks up any path. If macOS cannot apply this
setting, the search stops before opening files. This protection applies only
to these two searches. Network filesystems and provider background activity
can still use the network.

Both searches continue past unavailable candidates and markers. **Unchecked
paths** lists each affected path and the reason, and the result is partial.
If a parent folder is unavailable locally, the list shows the recorded paths
inside it. Folders outside the original scan remain subject to that scan's
exclusions and completeness warnings.

If the source is unavailable locally, **Find exact copies** stops and discards
all matches. Download the source in Finder, scan again, then repeat the search.
You can do the same for any unchecked cloud files or folders.

## Find caches

On macOS and Linux, choose **Find caches** next to **Largest files** in the
current local scan, or under **More** in a compact window. The command checks
the whole scan regardless of list filters. It is unavailable for saved JSON.

Only folders with a valid [CACHEDIR.TAG](https://bford.info/cachedir/) appear.
For example, Cargo marks its build directory. A folder named `target` alone
does not qualify. The search checks the 43-byte signature of regular files
named exactly `CACHEDIR.TAG`. It skips symbolic links and special files. Missing,
changed or unreadable markers appear under **Unchecked paths**.

The largest caches appear first. Select a path to open that folder in the tree.
Logical sizes come from the scan, including the marker and each hard-link path.
The total counts only the outermost confirmed caches, which can include the
scan root. Nested caches are labelled and already included in their parent.
Exclusions still apply. Incomplete scans, unknown sizes and unchecked markers
can leave the total partial. These figures do not predict reclaimable space.
**Cancel** discards the search. Starting a new scan clears the list.

## Find exact copies

On macOS and Linux, open **Largest files** in the current local scan, select
a regular file and choose **Find exact copies**. In a compact desktop window,
the command is in the file details. Saved JSON results have no such command.

The search compares files of the same logical size byte for byte, regardless
of names, search text, date filter or the visible page. It uses only paths
recorded by this scan. Excluded folders and unscanned areas are outside the
search. Large files can take time to read. The window shows how much data has
been compared. Choose **Cancel** to stop and discard the results.

Each numbered copy is a distinct file. Multiple paths under one number are
hard links to that copy. Hard links to the selected file appear separately.
Changed, missing or unreadable candidates are listed as unchecked. If the
source changes or becomes unreadable, all matches are discarded. Scan again
to check the current files.

Results are read-only. Distinct files can share storage, for example APFS
clones, so their logical sizes cannot predict how much space deletion would
free.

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

Scanning reads only metadata. **Find caches** reads marker prefixes and
**Find exact copies** compares file contents locally. Neither command stores
file contents in the scan or its exports. SpaceMosaic keeps scan results in
memory until you export them. File names, paths, and
provider identifiers can appear in exports, so review a snapshot before sharing
it. A cloud provider may use its own connection to return metadata.
Android may retain an operating-system read grant for the selected folder.
See the [security policy](../SECURITY.md) for export privacy and reporting.
