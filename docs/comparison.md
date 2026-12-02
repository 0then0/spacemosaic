# Comparing results

A comparison matches two *observations* of recorded sizes: a **baseline**
(before) and a **current** result (after). It is not evidence that anything was
deleted, that disk blocks were freed, or that contents are unchanged. "Same size"
means the recorded sizes are equal; contents are never read.

Each side (**Before** and **After**) is chosen explicitly and shown with its file
name, capture time and direction. A side can be the current scan or one of two
opened files, so two saved exports can be compared without scanning again.
**Swap direction** reverses them. Replacing or closing a result, or changing a
side, discards the previous diff and the same-area confirmation; a diff made for
other results is never shown. Opening and comparing check a joint memory
allowance (held results, the second file, indexes and the diff) before large
allocations; on refusal the open results stay available. Nothing is stored
automatically.

## Is it the same area?

Each pair gets one verdict from recorded facts only.

- **Matching**: same storage kind and platform, identical exact root locator, and
  no contradicting root-object facts. This is the strongest verdict: a volume or
  device replaced under the same path cannot be excluded, because neither is
  recorded. The interface says so.
- **Insufficient**: schema-1 data (no identity recorded), a root folder whose
  inode or creation time changed, or iOS roots whose file-URL spelling differs.
  A person may confirm that the areas correspond; the result is then labelled
  "confirmed by you, not technically verified".
- **Incompatible**: different storage kinds, platforms or Android provider
  authorities; different root locators on the filesystem or Android; schema-1
  data whose locator syntax or text differs. Never compared, and confirmation
  cannot override it. A moved or renamed scope root is therefore a different area.

Display names are never identity. For schema 1 the locator syntax
(`unix-bytes:`, `windows-utf16:`, `content://`, `file://`) is used only to rule
combinations out.

Confirmation does not change completeness or measurement limits, which are
shown separately as limitations: a partial baseline or current scan,
different filesystem-boundary settings, missing allocation, or older formats.

## Folder exclusions

Comparisons use the area shared by both results. A rule on either side omits
the matching directory and its descendants. If one result skipped or recorded
that directory, the other result's entry at the same path is also outside the
shared area. When neither result records a directory or skip at that path,
observed files remain comparable under the usual listing and metadata rules.
The interface shows the rules on each side and indicates when the sets differ.
Schemas 1 through 3 did not support intentional folder exclusions.
Their absence claims still use the listing guarantees of the original schema.

Changes and their totals cover the shared area. The recorded side sizes reflect
each snapshot’s own scope. A matched directory can report the events inside
the shared area. Comparison stops if a whole-folder addition, removal or type
change would include recorded objects outside that area, or if the recorded
paths cannot be matched to the rules. Confirming that the roots correspond
does not override either check.

## Matching objects

Matching starts at the roots and goes down through matched directories only.
Children are paired by their **exact name bytes**: the bytes after the parent's
native locator for filesystem scans, the reported name for providers. No case
folding, Unicode normalization or lossy decoding is applied, so `File.txt` and
`file.txt`, precomposed and decomposed `é`, and two invalid UTF-8 names that both
display as `�` stay separate. If a name occurs more than once on either side
while also present on the other, nothing is paired and every such object is
"change unknown (ambiguous name)". There is no rename or move detection: a
rename is one missing and one added object.

## Statuses

| Status | Meaning |
| --- | --- |
| Added | Present now; not in the baseline although the baseline listed the parent completely. |
| Missing now | In the baseline; not in the current result although the current scan listed the parent completely. Not "deleted", not "freed". |
| Grew / Shrank | Present in both with the same type and both sizes fully known. |
| Same size | As above with equal sizes. |
| Type changed | Present in both with different types (file, folder, link, other). Old and new sizes count as a removal and an addition. |
| Change unknown | Not decidable; the reason is shown. |

Absence is evidence only when the other result **enumerated the parent
directory to the end**. The decision uses that directory's own listing state
(`listing_complete`), not one global "partial" flag, and an unmatched subtree
below an incompletely listed directory is unknown as a whole. An unreadable or
unlisted folder is never empty; objects below it that exist only in the other
result are "not observed", and its old size is not reported as freed. Unknown
sizes, overflow and links (whose size is never measured) make a change unknown
instead of zero.

## One accounting model

Every difference is attributed to exactly one **event**: an added object, a
missing object (a whole folder counts once), a type change, or a matched
non-folder whose size differs. Matched folders are containers: their row shows
the sum of events below them and is never added again. Totals:

- additions: sizes of added objects, plus the new side of type changes;
- removals: sizes of missing objects, plus the old side of type changes;
- existing objects: growth and shrinkage of matched files;
- net = additions + growth − removals − shrinkage.

All amounts use 128-bit arithmetic, so `u64::MAX` sizes cannot overflow.
When every compared object is fully measured and the roots contain only objects
in the shared area, net equals the difference of the two root sizes. When
some measurements are undetermined, the tile reads "confirmed net change" and
lists how many objects have an unknown change or only a lower-bound amount.
The difference of known sums is never presented as a full result.

Logical sizes work everywhere. Allocated sizes are compared only when both
results measured them, and per object only where both values are known.

## Exporting changes as CSV

When a desktop comparison is ready, choose **Export comparison to CSV**. The
report covers the whole comparison, regardless of filters or view, and counts
logical bytes. Open the UTF-8, comma-separated file in a spreadsheet or share
it on its own. Each row includes the UTC capture times in Before/After order.

The report uses the display names relative to the compared root, prefixed with
`./`. A change at the root itself uses `.`. Where a filesystem path contains
the replacement character `�`, `native_relative_path` gives its exact relative
bytes (`unix-bytes:`) or UTF-16 units (`windows-utf16:`) in hex. `missing_now`
records observed absence in After based on a complete listing of the parent.
Its delta measures the change between the two recorded observations.

Sum `confirmed_logical_delta_bytes` to get the comparison's confirmed net
change. A change with an uncertain part includes an `uncertainty_reason`.
Its delta cell is empty if it contributes no measurable bytes. An incompletely
listed matched folder has its own `listing_incomplete` row with an empty
delta. Changes to its observed descendants contribute their own deltas.

`before_partial` and `after_partial` flag partial captures independently.
With folder exclusions, `scope` is `shared_area` and rows cover the
intersection of the two scans. Otherwise `scope` is `recorded_area`.
For a comparison with no change events, one row carries only this context and
the capture times.

## Limits and budgets

Opening and comparing run on a background thread, one at a time. Up to two
opened files and the current scan can be held at once. Before each open and
each comparison the held memory (every distinct result, the browsing indexes of
the result on screen and a finished diff) is estimated and admitted together
with the new allocation:

- Where the platform reports available memory or the process footprint, those
  readings already include what is held, so the local allowance is used as is.
- Without such readings the allowance is fixed for the whole session and the
  estimate of held memory is deducted from it.

A comparison estimates both child indexes, the sibling-key workspace, the work
queue, the diff rows (96 bytes each, including buffer growth) and the row and
tree indexes the interface builds (20 bytes per row). For results with folder
exclusions it also accounts for native rule keys and per-node coverage. It refuses
with a memory message before allocating when the estimate exceeds the allowance.
A refused open or comparison leaves every opened result available. The `memory`
object in a file describes its source scan and is never used as a local limit.
The allowance includes the comparison and its snapshots during a CSV save,
even after the comparison is closed or replaced on screen.

Opening a file for one side, closing a file, choosing another source or
swapping the direction discards the diff and the same-area confirmation. A new
open cancels a comparison in progress. A scan replaces the current scan only;
a diff of two opened files stays.
