//! Comparison of two observed results. It matches recorded size observations by
//! exact name under matched parents; it proves neither deletion, freed blocks nor
//! unchanged content. Anything not covered by both observations stays unknown.
//!
//! Accounting model: every difference is attributed to exactly one *event*.
//! An event is an added or removed object (its whole subtree counts once), a
//! type change, or a matched non-directory whose size differs. Matched
//! directories are containers; they report the sum of the events below them and
//! are never counted themselves, so directories and their descendants are not
//! added together.
use crate::{
    import::{Encoding, encoding},
    scan::{Kind, Measure, NativeExclusions, ScanResult, ScopeIdentity, SourceKind},
};
use std::{
    collections::VecDeque,
    io::{self, Write},
    mem::size_of,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Which end of a comparison a result stands at: the one changes are measured
/// from (Before) or the one they are measured to (After).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Baseline,
    Current,
}
impl Side {
    pub const fn other(self) -> Self {
        match self {
            Self::Baseline => Self::Current,
            Self::Current => Self::Baseline,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dimension {
    Logical = 0,
    Allocated = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Status {
    Added = 0,
    Removed = 1,
    Grew = 2,
    Shrank = 3,
    SameSize = 4,
    Unknown = 5,
    TypeChanged = 6,
}
impl Status {
    pub const ALL: [Status; 7] = [
        Self::Added,
        Self::Removed,
        Self::Grew,
        Self::Shrank,
        Self::SameSize,
        Self::Unknown,
        Self::TypeChanged,
    ];
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }
    /// Statuses shown before the user opts into "same size" rows.
    pub const CHANGED: u8 = 0b110_1111;
    pub const EVERYTHING: u8 = 0b111_1111;
    /// Translation key for the status label. The label never depends on color.
    pub const fn key(self) -> &'static str {
        match self {
            Self::Added => "cmp_added",
            Self::Removed => "cmp_removed",
            Self::Grew => "cmp_grew",
            Self::Shrank => "cmp_shrank",
            Self::SameSize => "cmp_same_size",
            Self::Unknown => "cmp_unknown",
            Self::TypeChanged => "cmp_type_changed",
        }
    }
    const fn csv_code(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Removed => "missing_now",
            Self::Grew => "grew",
            Self::Shrank => "shrank",
            Self::SameSize => "same_size",
            Self::Unknown => "change_unknown",
            Self::TypeChanged => "type_changed",
        }
    }
    /// Leading symbol that duplicates the status text for quick scanning.
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Added => "+",
            Self::Removed => "−",
            Self::Grew => "↑",
            Self::Shrank => "↓",
            Self::SameSize => "=",
            Self::Unknown => "?",
            Self::TypeChanged => "⇄",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    None,
    SizeUnknown,
    SizeOverflow,
    /// Present now; the baseline did not enumerate the parent completely.
    BaselineNotObserved,
    /// Present in the baseline; the current scan did not enumerate the parent completely.
    CurrentNotObserved,
    AmbiguousName,
    /// A directory whose listing was incomplete in at least one result.
    ListingIncomplete,
    /// A directory with a confirmed part and an undetermined part.
    PartialContent,
}
impl Reason {
    pub const fn key(self) -> Option<&'static str> {
        Some(match self {
            Self::None => return None,
            Self::SizeUnknown => "cmp_reason_size_unknown",
            Self::SizeOverflow => "cmp_reason_overflow",
            Self::BaselineNotObserved => "cmp_reason_baseline_not_observed",
            Self::CurrentNotObserved => "cmp_reason_current_not_observed",
            Self::AmbiguousName => "cmp_reason_ambiguous",
            Self::ListingIncomplete => "cmp_reason_listing_incomplete",
            Self::PartialContent => "cmp_reason_partial",
        })
    }
    const fn csv_code(self) -> &'static str {
        match self {
            Self::None => "",
            Self::SizeUnknown => "size_unknown",
            Self::SizeOverflow => "size_overflow",
            Self::BaselineNotObserved => "baseline_not_observed",
            Self::CurrentNotObserved => "current_not_observed",
            Self::AmbiguousName => "ambiguous_name",
            Self::ListingIncomplete => "listing_incomplete",
            Self::PartialContent => "partial_content",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeVerdict {
    /// Everything this format records about the area agrees.
    Matching,
    /// Not enough recorded to decide; a person may confirm the correspondence.
    Insufficient,
    /// Recorded facts contradict; never compared.
    Incompatible,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScopeNote {
    SameRecordedRoot,
    NoRecordedIdentity,
    DifferentSource,
    DifferentPlatform,
    DifferentProviderAuthority,
    DifferentRoot,
    ProviderRootSpelling,
    RootObjectChanged,
    VolumeNotVerified,
}
impl ScopeNote {
    pub const fn key(self) -> &'static str {
        match self {
            Self::SameRecordedRoot => "cmp_scope_same_root",
            Self::NoRecordedIdentity => "cmp_scope_no_identity",
            Self::DifferentSource => "cmp_scope_different_source",
            Self::DifferentPlatform => "cmp_scope_different_platform",
            Self::DifferentProviderAuthority => "cmp_scope_different_authority",
            Self::DifferentRoot => "cmp_scope_different_root",
            Self::ProviderRootSpelling => "cmp_scope_provider_spelling",
            Self::RootObjectChanged => "cmp_scope_object_changed",
            Self::VolumeNotVerified => "cmp_scope_volume_unverified",
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeAssessment {
    pub verdict: ScopeVerdict,
    pub notes: Vec<ScopeNote>,
}

struct Facts<'a> {
    source: SourceKind,
    family: &'a str,
    platform: Option<&'a str>,
    root: &'a str,
    recorded: Option<&'a ScopeIdentity>,
}
fn family_of(platform: &str) -> &str {
    match platform {
        "windows" => "windows",
        "android" => "android",
        "ios" => "ios",
        "macos" | "linux" | "freebsd" | "netbsd" | "openbsd" | "dragonfly" | "solaris"
        | "illumos" => "unix",
        other => other,
    }
}
fn facts(result: &ScanResult) -> Facts<'_> {
    let root = result.nodes[0].native_locator.as_str();
    if let Some(identity) = &result.scope_identity {
        return Facts {
            source: identity.source,
            family: family_of(&identity.platform),
            platform: Some(&identity.platform),
            root,
            recorded: Some(identity),
        };
    }
    // Schema 1 recorded no identity. The syntax of the stored locator only rules
    // combinations out; it never establishes that two scopes are the same.
    let (source, family) = match encoding(root) {
        Encoding::Unix => (SourceKind::Filesystem, "unix"),
        Encoding::Windows => (SourceKind::Filesystem, "windows"),
        Encoding::Opaque if root.starts_with("content://") => (SourceKind::AndroidSaf, "android"),
        Encoding::Opaque if root.starts_with("file://") => (SourceKind::IosFiles, "ios"),
        Encoding::Opaque => (SourceKind::Filesystem, "unknown"),
    };
    Facts {
        source,
        family,
        platform: None,
        root,
        recorded: None,
    }
}
fn authority(root: &str) -> Option<&str> {
    root.strip_prefix("content://")
        .map(|rest| rest.split('/').next().unwrap_or(rest))
}

/// Decide whether two results describe the same area, from recorded facts only.
/// Matching is the strongest verdict available: neither format can prove that a
/// volume or device was not replaced under an unchanged path.
pub fn assess_scope(baseline: &ScanResult, current: &ScanResult) -> ScopeAssessment {
    use ScopeNote::*;
    let (a, b) = (facts(baseline), facts(current));
    let verdict = |verdict, notes: Vec<ScopeNote>| ScopeAssessment { verdict, notes };
    if a.source != b.source {
        return verdict(ScopeVerdict::Incompatible, vec![DifferentSource]);
    }
    if a.family != b.family || a.platform.zip(b.platform).is_some_and(|(x, y)| x != y) {
        return verdict(ScopeVerdict::Incompatible, vec![DifferentPlatform]);
    }
    if a.root != b.root {
        return match a.source {
            SourceKind::IosFiles => verdict(ScopeVerdict::Insufficient, vec![ProviderRootSpelling]),
            SourceKind::AndroidSaf if authority(a.root) != authority(b.root) => {
                verdict(ScopeVerdict::Incompatible, vec![DifferentProviderAuthority])
            }
            _ => verdict(ScopeVerdict::Incompatible, vec![DifferentRoot]),
        };
    }
    let (Some(x), Some(y)) = (a.recorded, b.recorded) else {
        return verdict(ScopeVerdict::Insufficient, vec![NoRecordedIdentity]);
    };
    if differs(x.root_inode, y.root_inode)
        || differs(x.root_created_unix_nanos, y.root_created_unix_nanos)
    {
        return verdict(ScopeVerdict::Insufficient, vec![RootObjectChanged]);
    }
    verdict(
        ScopeVerdict::Matching,
        vec![SameRecordedRoot, VolumeNotVerified],
    )
}
fn differs(a: Option<u64>, b: Option<u64>) -> bool {
    a.zip(b).is_some_and(|(x, y)| x != y)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limitation {
    BaselinePartial,
    CurrentPartial,
    CrossFilesystemsDiffer,
    AllocatedUnavailable,
    OlderSchema,
    ScopeConfirmedByUser,
    VolumeNotVerified,
    SharedExclusions,
    DifferentExclusions,
}
impl Limitation {
    pub const fn key(self) -> &'static str {
        match self {
            Self::BaselinePartial => "cmp_limit_baseline_partial",
            Self::CurrentPartial => "cmp_limit_current_partial",
            Self::CrossFilesystemsDiffer => "cmp_limit_crossing",
            Self::AllocatedUnavailable => "cmp_limit_allocated",
            Self::OlderSchema => "cmp_limit_older_schema",
            Self::ScopeConfirmedByUser => "cmp_limit_user_confirmed",
            Self::VolumeNotVerified => "cmp_scope_volume_unverified",
            Self::SharedExclusions => "cmp_shared_exclusions",
            Self::DifferentExclusions => "cmp_different_exclusions",
        }
    }
}

pub fn exclusion_limitation(baseline: &ScanResult, current: &ScanResult) -> Option<Limitation> {
    let old = baseline.exclusions.iter().map(|rule| &rule.path);
    let new = current.exclusions.iter().map(|rule| &rule.path);
    if old.ne(new) {
        Some(Limitation::DifferentExclusions)
    } else if !baseline.exclusions.is_empty() {
        Some(Limitation::SharedExclusions)
    } else {
        None
    }
}

pub fn is_partial(result: &ScanResult) -> bool {
    result.cancelled || result.limited || !result.nodes[0].complete
}
pub fn allocated_measured(result: &ScanResult) -> bool {
    let total = result.nodes[0].allocated;
    // A partial total of zero can include confirmed zero-byte files.
    total.known > 0
        || total.unknown == 0
        || result
            .nodes
            .iter()
            .any(|node| node.kind == Kind::File && node.allocated.determined())
}
/// Listing completeness of one directory. Schema 1 never recorded it; there only
/// a fully complete subtree proves a complete listing.
fn listing_complete(result: &ScanResult, index: usize) -> bool {
    let node = &result.nodes[index];
    node.listing_complete.unwrap_or(node.complete)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Container,
    Pair,
    TypeChanged,
    OldOnly,
    NewOnly,
    Ambiguous,
}

#[derive(Clone, Copy, Debug)]
pub struct DiffNode {
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub parent: Option<u32>,
    pub first_child: u32,
    pub child_count: u32,
    form: Form,
    coverage: Reason,
    own_unknown: bool,
    status: [Status; 2],
    reason: [Reason; 2],
    confirmed: [i128; 2],
    unknown: [u32; 2],
    mask: [u8; 2],
}
impl DiffNode {
    pub fn status(&self, dimension: Dimension) -> Status {
        self.status[dimension as usize]
    }
    pub fn reason(&self, dimension: Dimension) -> Reason {
        self.reason[dimension as usize]
    }
    /// Net confirmed byte change of the events at or below this row. Directories
    /// show the sum of their events, never a difference of aggregated sizes.
    pub fn confirmed(&self, dimension: Dimension) -> i128 {
        self.confirmed[dimension as usize]
    }
    /// Events at or below this row whose size or change is not fully determined.
    pub fn unknown(&self, dimension: Dimension) -> u32 {
        self.unknown[dimension as usize]
    }
    /// Union of the status bits of all events at or below this row.
    pub fn mask(&self, dimension: Dimension) -> u8 {
        self.mask[dimension as usize]
    }
    pub fn is_container(&self) -> bool {
        self.form == Form::Container
    }
    /// A row that is itself an event, rather than only summing events below it.
    pub fn is_event(&self) -> bool {
        self.form != Form::Container || self.own_unknown
    }
    pub fn children(&self) -> std::ops::Range<usize> {
        self.first_child as usize..(self.first_child + self.child_count) as usize
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    /// Bytes of added objects (plus the new side of type changes).
    pub added: u128,
    /// Bytes of removed objects (plus the old side of type changes).
    pub removed: u128,
    /// Growth of objects present in both results.
    pub grown: u128,
    /// Shrinkage of objects present in both results.
    pub shrunk: u128,
    pub added_count: u64,
    pub removed_count: u64,
    pub grew_count: u64,
    pub shrank_count: u64,
    pub same_count: u64,
    pub type_changed_count: u64,
    /// Events whose change could not be determined.
    pub unknown_count: u64,
    /// Added, removed or type-changed events whose byte amount is only a lower bound.
    pub lower_bound_count: u64,
}
impl Totals {
    /// Confirmed net change. It is a complete total only when `is_complete`.
    pub fn net(&self) -> i128 {
        self.added as i128 + self.grown as i128 - self.removed as i128 - self.shrunk as i128
    }
    pub fn is_complete(&self) -> bool {
        self.unknown_count == 0 && self.lower_bound_count == 0
    }
}

#[derive(Clone, Debug)]
pub struct Comparison {
    pub baseline: Arc<ScanResult>,
    pub current: Arc<ScanResult>,
    pub scope: ScopeAssessment,
    pub scope_confirmed_by_user: bool,
    pub limitations: Vec<Limitation>,
    pub allocated_available: bool,
    pub nodes: Vec<DiffNode>,
    totals: [Totals; 2],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompareError {
    Cancelled,
    NeedsConfirmation(ScopeAssessment),
    Incompatible(ScopeAssessment),
    TooLarge,
    /// The estimated indexes and diff exceed the memory allowance given to the call.
    MemoryLimit,
    /// The recorded paths cannot be mapped to normalized folder exclusions.
    ExclusionsCannotAlign,
    /// An indivisible folder event would include a subtree outside the common area.
    ExclusionsOverlapChange,
}

/// Children of each node as contiguous ranges; avoids a `Vec` per directory.
struct Children {
    start: Vec<u32>,
    list: Vec<u32>,
    /// Largest number of direct children of one node, and the directory count.
    widest: usize,
    directories: usize,
}
impl Children {
    /// Bytes of the two index vectors for a result with `count` nodes.
    fn bytes(count: usize) -> usize {
        count
            .saturating_mul(2 * size_of::<u32>())
            .saturating_add(size_of::<u32>())
    }
    fn new(result: &ScanResult) -> Option<Self> {
        fn zeroed(len: usize) -> Option<Vec<u32>> {
            let mut vector = Vec::new();
            vector.try_reserve_exact(len).ok()?;
            vector.resize(len, 0);
            Some(vector)
        }
        let count = result.nodes.len();
        let mut start = zeroed(count + 1)?;
        let mut directories = 0;
        for node in &result.nodes {
            directories += usize::from(node.kind == Kind::Directory);
            if let Some(parent) = node.parent {
                start[parent + 1] += 1;
            }
        }
        for index in 0..count {
            start[index + 1] += start[index];
        }
        let widest = start
            .windows(2)
            .map(|pair| (pair[1] - pair[0]) as usize)
            .max()
            .unwrap_or(0);
        // Place children using `start` as the fill cursor, then shift it back.
        let mut list = zeroed(start[count] as usize)?;
        for (index, node) in result.nodes.iter().enumerate() {
            if let Some(parent) = node.parent {
                list[start[parent] as usize] = index as u32;
                start[parent] += 1;
            }
        }
        start.copy_within(0..count, 1);
        start[0] = 0;
        Some(Self {
            start,
            list,
            widest,
            directories,
        })
    }
    fn of(&self, index: usize) -> &[u32] {
        &self.list[self.start[index] as usize..self.start[index + 1] as usize]
    }
}

/// The exact-name key of a child. Native hex locators compare bytes, so names that
/// differ in case, normalization or invalid UTF-8 never merge; provider locators
/// are opaque, so their reported name is the only available key.
fn child_key(result: &ScanResult, mode: Encoding, parent: usize, child: usize) -> &str {
    let node = &result.nodes[child];
    native_tail(
        mode,
        &result.nodes[parent].native_locator,
        &node.native_locator,
    )
    .unwrap_or(&node.name)
}

fn native_tail<'a>(mode: Encoding, base: &str, locator: &'a str) -> Option<&'a str> {
    match mode {
        Encoding::Unix => {
            let tail = locator.strip_prefix(base)?;
            Some(tail.strip_prefix("2f").unwrap_or(tail))
        }
        Encoding::Windows => {
            let tail = locator.strip_prefix(base)?;
            Some(
                tail.strip_prefix("005c")
                    .or_else(|| tail.strip_prefix("002f"))
                    .unwrap_or(tail),
            )
        }
        Encoding::Opaque => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Coverage {
    Included,
    Excluded,
    ContainsExcluded,
}

fn exclusion_coverage(
    result: &ScanResult,
    paths: &NativeExclusions,
    cancel: &AtomicBool,
) -> Result<Vec<Coverage>, CompareError> {
    let mut coverage = Vec::new();
    coverage
        .try_reserve_exact(result.nodes.len())
        .map_err(|_| CompareError::MemoryLimit)?;
    coverage.resize(result.nodes.len(), Coverage::Included);
    let root = &result.nodes[0].native_locator;
    for (index, node) in result.nodes.iter().enumerate().skip(1) {
        if index.is_multiple_of(CHECK_INTERVAL) && cancel.load(Ordering::Relaxed) {
            return Err(CompareError::Cancelled);
        }
        let parent = node.parent.expect("child parent");
        if coverage[parent] == Coverage::Excluded {
            coverage[index] = Coverage::Excluded;
        } else {
            if !paths.is_direct_child(&result.nodes[parent].native_locator, &node.native_locator) {
                return Err(CompareError::ExclusionsCannotAlign);
            }
            if paths
                .matching_rule(root, &node.native_locator)
                .is_some_and(|skipped| {
                    skipped || node.kind == Kind::Directory || node.error.is_some()
                })
            {
                coverage[index] = Coverage::Excluded;
            }
        }
    }
    // Mark aggregates that include any bytes from an excluded path. A matched
    // directory can sum events below it, but an indivisible event uses its aggregate.
    for index in (1..coverage.len()).rev() {
        if index.is_multiple_of(CHECK_INTERVAL) && cancel.load(Ordering::Relaxed) {
            return Err(CompareError::Cancelled);
        }
        if coverage[index] != Coverage::Included {
            let parent = result.nodes[index].parent.expect("child parent");
            if coverage[parent] == Coverage::Included {
                coverage[parent] = Coverage::ContainsExcluded;
            }
        }
    }
    Ok(coverage)
}

const CHECK_INTERVAL: usize = 1024;

/// Per diff row, the interface's row list (`u32`) and a possible folder-tree
/// entry (`u32` and depth), built after the comparison from its events.
pub const INTERFACE_BYTES_PER_ROW: usize = size_of::<u32>() + size_of::<(u32, usize)>();

/// Compare two results without a memory limit beyond what the allocator grants.
/// `confirm_scope` is a person's statement that the areas correspond; it can
/// only upgrade an insufficient verdict, never an incompatible one, and it does
/// not alter any completeness or measurement limitation.
pub fn compare(
    baseline: Arc<ScanResult>,
    current: Arc<ScanResult>,
    confirm_scope: bool,
    cancel: &AtomicBool,
) -> Result<Comparison, CompareError> {
    compare_within(baseline, current, confirm_scope, cancel, usize::MAX)
}

/// Grow the diff vector for at least `needed` rows. The call is refused before
/// allocating when the fixed workspace, the old buffer (which can coexist with the
/// new one during reallocation) and the new buffer would exceed `limit`.
fn reserve_rows(
    nodes: &mut Vec<DiffNode>,
    needed: usize,
    upper: usize,
    fixed: usize,
    limit: usize,
) -> Result<(), CompareError> {
    if needed <= nodes.capacity() {
        return Ok(());
    }
    let capacity = nodes
        .capacity()
        .saturating_mul(2)
        .max(needed)
        .max(1024)
        .min(upper)
        .max(needed);
    let transition = nodes
        .capacity()
        .saturating_add(capacity)
        .saturating_mul(size_of::<DiffNode>());
    if fixed.saturating_add(transition) > limit {
        return Err(CompareError::MemoryLimit);
    }
    nodes
        .try_reserve_exact(capacity - nodes.len())
        .map_err(|_| CompareError::MemoryLimit)
}

/// Compare two results, refusing with `MemoryLimit` before any significant
/// allocation when the estimated additional memory exceeds `limit` bytes. The
/// estimate covers both child indexes, the sibling-key workspace, the work queue,
/// the diff rows (including growth) and the interface's row indexes. Memory that
/// callers already hold, such as the two results, is their business to deduct.
pub fn compare_within(
    baseline: Arc<ScanResult>,
    current: Arc<ScanResult>,
    confirm_scope: bool,
    cancel: &AtomicBool,
    limit: usize,
) -> Result<Comparison, CompareError> {
    let scope = assess_scope(&baseline, &current);
    match scope.verdict {
        ScopeVerdict::Incompatible => return Err(CompareError::Incompatible(scope)),
        ScopeVerdict::Insufficient if !confirm_scope => {
            return Err(CompareError::NeedsConfirmation(scope));
        }
        _ => {}
    }
    if baseline.nodes.len() >= u32::MAX as usize / 2 || current.nodes.len() >= u32::MAX as usize / 2
    {
        return Err(CompareError::TooLarge);
    }
    let (old, new) = (&*baseline, &*current);
    let mode = {
        let (a, b) = (
            encoding(&old.nodes[0].native_locator),
            encoding(&new.nodes[0].native_locator),
        );
        if a == b { a } else { Encoding::Opaque }
    };
    let upper_rows = old.nodes.len() + new.nodes.len();
    let (old_coverage, new_coverage) = if exclusion_limitation(old, new).is_some() {
        if mode == Encoding::Opaque {
            return Err(CompareError::ExclusionsCannotAlign);
        }
        let rules = || old.exclusions.iter().chain(&new.exclusions);
        let bytes = NativeExclusions::estimated_bytes(rules())
            .saturating_add(upper_rows.saturating_mul(size_of::<Coverage>()));
        if bytes > limit {
            return Err(CompareError::MemoryLimit);
        }
        let paths = NativeExclusions::new(mode == Encoding::Windows, rules());
        (
            exclusion_coverage(old, &paths, cancel)?,
            exclusion_coverage(new, &paths, cancel)?,
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let overlaps_exclusions = |old: Option<u32>, new: Option<u32>| {
        old.and_then(|i| old_coverage.get(i as usize)) == Some(&Coverage::ContainsExcluded)
            || new.and_then(|i| new_coverage.get(i as usize)) == Some(&Coverage::ContainsExcluded)
    };
    let has_exclusions = !old_coverage.is_empty();
    let root_form = pair_form(old.nodes[0].kind, new.nodes[0].kind);
    if root_form == Form::TypeChanged && overlaps_exclusions(Some(0), Some(0)) {
        return Err(CompareError::ExclusionsOverlapChange);
    }
    let index = Children::bytes(old.nodes.len())
        .saturating_add(Children::bytes(new.nodes.len()))
        .saturating_add(
            size_of::<Coverage>() * (old_coverage.capacity() + new_coverage.capacity()),
        );
    if index > limit {
        return Err(CompareError::MemoryLimit);
    }
    let (Some(old_children), Some(new_children)) = (Children::new(old), Children::new(new)) else {
        return Err(CompareError::MemoryLimit);
    };
    // Every row stands for at least one object of either result.
    let keys = old_children
        .widest
        .saturating_add(new_children.widest)
        .saturating_mul(size_of::<(&str, u32)>());
    let queue_bytes = old_children
        .directories
        .min(new_children.directories)
        .max(1)
        .saturating_mul(2 * size_of::<u32>());
    let fixed = index.saturating_add(keys).saturating_add(queue_bytes);
    if fixed > limit {
        return Err(CompareError::MemoryLimit);
    }
    let mut nodes: Vec<DiffNode> = Vec::new();
    reserve_rows(&mut nodes, 1, upper_rows, fixed, limit)?;
    nodes.push(DiffNode {
        old: Some(0),
        new: Some(0),
        parent: None,
        first_child: 0,
        child_count: 0,
        form: root_form,
        coverage: Reason::None,
        own_unknown: false,
        status: [Status::SameSize; 2],
        reason: [Reason::None; 2],
        confirmed: [0; 2],
        unknown: [0; 2],
        mask: [0; 2],
    });
    let mut queue = VecDeque::new();
    if root_form == Form::Container {
        queue.push_back(0_u32);
    }
    let mut processed = 0_usize;
    while let Some(diff) = queue.pop_front() {
        processed += 1;
        if processed.is_multiple_of(CHECK_INTERVAL) && cancel.load(Ordering::Relaxed) {
            return Err(CompareError::Cancelled);
        }
        let (o, n) = (
            nodes[diff as usize].old.expect("container old") as usize,
            nodes[diff as usize].new.expect("container new") as usize,
        );
        let (old_listed, new_listed) = (listing_complete(old, o), listing_complete(new, n));
        let mut old_keys: Vec<(&str, u32)> = old_children
            .of(o)
            .iter()
            .map(|&c| (child_key(old, mode, o, c as usize), c))
            .collect();
        let mut new_keys: Vec<(&str, u32)> = new_children
            .of(n)
            .iter()
            .map(|&c| (child_key(new, mode, n, c as usize), c))
            .collect();
        old_keys.sort_unstable();
        new_keys.sort_unstable();
        if !has_exclusions {
            let needed = nodes.len() + old_keys.len() + new_keys.len();
            reserve_rows(&mut nodes, needed, upper_rows, fixed, limit)?;
        }
        let first = nodes.len() as u32;
        let push = |nodes: &mut Vec<DiffNode>,
                    old: Option<u32>,
                    new: Option<u32>,
                    form: Form,
                    coverage: Reason|
         -> Result<u32, CompareError> {
            if matches!(form, Form::OldOnly | Form::NewOnly | Form::TypeChanged)
                && coverage == Reason::None
                && overlaps_exclusions(old, new)
            {
                return Err(CompareError::ExclusionsOverlapChange);
            }
            nodes.push(DiffNode {
                old,
                new,
                parent: Some(diff),
                first_child: 0,
                child_count: 0,
                form,
                coverage,
                own_unknown: false,
                status: [Status::SameSize; 2],
                reason: [Reason::None; 2],
                confirmed: [0; 2],
                unknown: [0; 2],
                mask: [0; 2],
            });
            Ok(nodes.len() as u32 - 1)
        };
        let (mut i, mut j) = (0, 0);
        while i < old_keys.len() || j < new_keys.len() {
            let ordering = match (old_keys.get(i), new_keys.get(j)) {
                (Some(a), Some(b)) => a.0.cmp(b.0),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, _) => std::cmp::Ordering::Greater,
            };
            let key = match ordering {
                std::cmp::Ordering::Greater => new_keys[j].0,
                _ => old_keys[i].0,
            };
            let a_end = i + old_keys[i..].iter().take_while(|k| k.0 == key).count();
            let b_end = j + new_keys[j..].iter().take_while(|k| k.0 == key).count();
            let (a_count, b_count) = (a_end - i, b_end - j);
            if has_exclusions {
                // A directory outside the shared scope can have the same name
                // as a file on the other side. Omit the entire name group.
                if old_keys[i..a_end]
                    .iter()
                    .any(|&(_, c)| old_coverage[c as usize] == Coverage::Excluded)
                    || new_keys[j..b_end]
                        .iter()
                        .any(|&(_, c)| new_coverage[c as usize] == Coverage::Excluded)
                {
                    i = a_end;
                    j = b_end;
                    continue;
                }
                let needed = nodes.len() + a_count + b_count;
                reserve_rows(&mut nodes, needed, upper_rows, fixed, limit)?;
            }
            if a_count == 1 && b_count == 1 {
                let (oc, nc) = (old_keys[i].1, new_keys[j].1);
                let form = pair_form(old.nodes[oc as usize].kind, new.nodes[nc as usize].kind);
                let child = push(&mut nodes, Some(oc), Some(nc), form, Reason::None)?;
                if form == Form::Container {
                    queue.push_back(child);
                }
            } else if a_count > 0 && b_count > 0 {
                // Several objects share one name on a side: any pairing would be a guess.
                for &(_, oc) in &old_keys[i..a_end] {
                    push(
                        &mut nodes,
                        Some(oc),
                        None,
                        Form::Ambiguous,
                        Reason::AmbiguousName,
                    )?;
                }
                for &(_, nc) in &new_keys[j..b_end] {
                    push(
                        &mut nodes,
                        None,
                        Some(nc),
                        Form::Ambiguous,
                        Reason::AmbiguousName,
                    )?;
                }
            } else if a_count > 0 {
                let coverage = if new_listed {
                    Reason::None
                } else {
                    Reason::CurrentNotObserved
                };
                for &(_, oc) in &old_keys[i..a_end] {
                    push(&mut nodes, Some(oc), None, Form::OldOnly, coverage)?;
                }
            } else {
                let coverage = if old_listed {
                    Reason::None
                } else {
                    Reason::BaselineNotObserved
                };
                for &(_, nc) in &new_keys[j..b_end] {
                    push(&mut nodes, None, Some(nc), Form::NewOnly, coverage)?;
                }
            }
            i = a_end;
            j = b_end;
        }
        let count = nodes.len() as u32 - first;
        let entry = &mut nodes[diff as usize];
        entry.first_child = first;
        entry.child_count = count;
        entry.own_unknown = !old_listed || !new_listed;
    }
    drop((
        old_children,
        new_children,
        queue,
        old_coverage,
        new_coverage,
    ));
    // The row list and folder tree that browse the diff are built from it later.
    let kept = nodes
        .capacity()
        .saturating_mul(size_of::<DiffNode>())
        .saturating_add(nodes.len().saturating_mul(INTERFACE_BYTES_PER_ROW));
    if kept > limit {
        return Err(CompareError::MemoryLimit);
    }
    if nodes.capacity() - nodes.len() > nodes.len() / 4 {
        nodes.shrink_to_fit();
    }
    let allocated_available = allocated_measured(old) && allocated_measured(new);
    for dimension in [Dimension::Logical, Dimension::Allocated] {
        evaluate(&mut nodes, old, new, dimension, cancel)?;
    }
    let totals = [
        totals(&nodes, old, new, Dimension::Logical),
        totals(&nodes, old, new, Dimension::Allocated),
    ];
    let mut limitations = Vec::new();
    limitations.extend(exclusion_limitation(old, new));
    if is_partial(old) {
        limitations.push(Limitation::BaselinePartial);
    }
    if is_partial(new) {
        limitations.push(Limitation::CurrentPartial);
    }
    if old.nodes[0].kind == Kind::Directory
        && matches!(
            old.scope_identity.as_ref().map(|i| i.source),
            None | Some(SourceKind::Filesystem)
        )
        && old.cross_filesystems != new.cross_filesystems
    {
        limitations.push(Limitation::CrossFilesystemsDiffer);
    }
    if !allocated_available {
        limitations.push(Limitation::AllocatedUnavailable);
    }
    if old.schema_version < 2 || new.schema_version < 2 {
        limitations.push(Limitation::OlderSchema);
    }
    if scope.verdict == ScopeVerdict::Insufficient {
        limitations.push(Limitation::ScopeConfirmedByUser);
    }
    if scope.notes.contains(&ScopeNote::VolumeNotVerified) {
        limitations.push(Limitation::VolumeNotVerified);
    }
    Ok(Comparison {
        baseline,
        current,
        scope,
        scope_confirmed_by_user: confirm_scope,
        limitations,
        allocated_available,
        nodes,
        totals,
    })
}

fn pair_form(old: Kind, new: Kind) -> Form {
    match (old, new) {
        (Kind::Directory, Kind::Directory) => Form::Container,
        (a, b) if a == b => Form::Pair,
        _ => Form::TypeChanged,
    }
}

fn measure(result: &ScanResult, index: Option<u32>, dimension: Dimension) -> Option<Measure> {
    index.map(|i| {
        let node = &result.nodes[i as usize];
        match dimension {
            Dimension::Logical => node.logical,
            Dimension::Allocated => node.allocated,
        }
    })
}

/// Fill status, confirmed amount, unknown count and status mask for one dimension.
/// Parents precede children, so a reverse pass aggregates containers.
fn evaluate(
    nodes: &mut [DiffNode],
    old: &ScanResult,
    new: &ScanResult,
    dimension: Dimension,
    cancel: &AtomicBool,
) -> Result<(), CompareError> {
    let d = dimension as usize;
    for index in (0..nodes.len()).rev() {
        if index.is_multiple_of(CHECK_INTERVAL) && cancel.load(Ordering::Relaxed) {
            return Err(CompareError::Cancelled);
        }
        let (o, n) = (
            measure(old, nodes[index].old, dimension),
            measure(new, nodes[index].new, dimension),
        );
        let node = &nodes[index];
        let (status, reason, confirmed, unknown) = match node.form {
            Form::Container => {
                let (mut confirmed, mut unknown, mut mask) = (0_i128, 0_u32, 0_u8);
                for child in node.children() {
                    confirmed += nodes[child].confirmed[d];
                    unknown = unknown.saturating_add(nodes[child].unknown[d]);
                    mask |= nodes[child].mask[d];
                }
                if node.own_unknown {
                    unknown = unknown.saturating_add(1);
                    mask |= Status::Unknown.bit();
                }
                let (status, reason) = match (confirmed, unknown) {
                    (c, 0) if c > 0 => (Status::Grew, Reason::None),
                    (c, 0) if c < 0 => (Status::Shrank, Reason::None),
                    (_, 0) => (Status::SameSize, Reason::None),
                    (c, _) => {
                        let reason = if node.own_unknown {
                            Reason::ListingIncomplete
                        } else {
                            Reason::PartialContent
                        };
                        (
                            if c > 0 {
                                Status::Grew
                            } else if c < 0 {
                                Status::Shrank
                            } else {
                                Status::Unknown
                            },
                            reason,
                        )
                    }
                };
                nodes[index].mask[d] = mask;
                (status, reason, confirmed, unknown)
            }
            Form::Pair => {
                let (o, n) = (o.expect("old"), n.expect("new"));
                if o.determined() && n.determined() {
                    let delta = i128::from(n.known) - i128::from(o.known);
                    let status = match delta {
                        d if d > 0 => Status::Grew,
                        d if d < 0 => Status::Shrank,
                        _ => Status::SameSize,
                    };
                    (status, Reason::None, delta, 0)
                } else {
                    let reason = if o.overflow || n.overflow {
                        Reason::SizeOverflow
                    } else {
                        Reason::SizeUnknown
                    };
                    (Status::Unknown, reason, 0, 1)
                }
            }
            Form::TypeChanged => {
                let (o, n) = (o.expect("old"), n.expect("new"));
                let partial = !(o.determined() && n.determined());
                (
                    Status::TypeChanged,
                    if partial {
                        Reason::SizeUnknown
                    } else {
                        Reason::None
                    },
                    i128::from(n.known) - i128::from(o.known),
                    u32::from(partial),
                )
            }
            Form::OldOnly => {
                let o = o.expect("old");
                if node.coverage == Reason::None {
                    (
                        Status::Removed,
                        if o.determined() {
                            Reason::None
                        } else {
                            Reason::SizeUnknown
                        },
                        -i128::from(o.known),
                        u32::from(!o.determined()),
                    )
                } else {
                    (Status::Unknown, node.coverage, 0, 1)
                }
            }
            Form::NewOnly => {
                let n = n.expect("new");
                if node.coverage == Reason::None {
                    (
                        Status::Added,
                        if n.determined() {
                            Reason::None
                        } else {
                            Reason::SizeUnknown
                        },
                        i128::from(n.known),
                        u32::from(!n.determined()),
                    )
                } else {
                    (Status::Unknown, node.coverage, 0, 1)
                }
            }
            Form::Ambiguous => (Status::Unknown, Reason::AmbiguousName, 0, 1),
        };
        let node = &mut nodes[index];
        node.status[d] = status;
        node.reason[d] = reason;
        node.confirmed[d] = confirmed;
        node.unknown[d] = unknown;
        if node.form != Form::Container {
            node.mask[d] = status.bit();
        }
    }
    Ok(())
}

fn totals(nodes: &[DiffNode], old: &ScanResult, new: &ScanResult, dimension: Dimension) -> Totals {
    let mut totals = Totals::default();
    for node in nodes {
        add_event(&mut totals, node, old, new, dimension);
    }
    totals
}

fn add_event(
    totals: &mut Totals,
    node: &DiffNode,
    old: &ScanResult,
    new: &ScanResult,
    dimension: Dimension,
) {
    if node.form == Form::Container {
        if node.own_unknown {
            totals.unknown_count += 1;
        }
        return;
    }
    let status = node.status(dimension);
    let (o, n) = (
        measure(old, node.old, dimension),
        measure(new, node.new, dimension),
    );
    let delta = node.confirmed(dimension);
    match status {
        Status::Added => {
            totals.added += delta as u128;
            totals.added_count += 1;
        }
        Status::Removed => {
            totals.removed += delta.unsigned_abs();
            totals.removed_count += 1;
        }
        Status::Grew => {
            totals.grown += delta as u128;
            totals.grew_count += 1;
        }
        Status::Shrank => {
            totals.shrunk += delta.unsigned_abs();
            totals.shrank_count += 1;
        }
        Status::SameSize => totals.same_count += 1,
        Status::Unknown => totals.unknown_count += 1,
        Status::TypeChanged => {
            totals.removed += u128::from(o.map_or(0, |m| m.known));
            totals.added += u128::from(n.map_or(0, |m| m.known));
            totals.type_changed_count += 1;
        }
    }
    if matches!(
        status,
        Status::Added | Status::Removed | Status::TypeChanged
    ) && node.unknown(dimension) > 0
    {
        totals.lower_bound_count += 1;
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeSort {
    Growth,
    Decrease,
    Name,
}

impl Comparison {
    /// Estimated memory kept by the diff itself and the interface's indexes over
    /// it. The two compared results are separate and shared.
    pub fn retained_bytes(&self) -> usize {
        self.nodes
            .capacity()
            .saturating_mul(size_of::<DiffNode>())
            .saturating_add(self.nodes.len().saturating_mul(INTERFACE_BYTES_PER_ROW))
    }
    pub fn totals(&self, dimension: Dimension) -> Totals {
        self.totals[dimension as usize]
    }
    pub fn root(&self) -> &DiffNode {
        &self.nodes[0]
    }
    pub fn old_node(&self, index: usize) -> Option<&crate::scan::Node> {
        self.nodes[index]
            .old
            .map(|i| &self.baseline.nodes[i as usize])
    }
    pub fn new_node(&self, index: usize) -> Option<&crate::scan::Node> {
        self.nodes[index]
            .new
            .map(|i| &self.current.nodes[i as usize])
    }
    /// Name as shown: from the current result when present, else from the baseline.
    pub fn name(&self, index: usize) -> &str {
        self.new_node(index)
            .or_else(|| self.old_node(index))
            .map_or("", |node| node.name.as_str())
    }
    /// Kinds before and after, when present.
    pub fn kinds(&self, index: usize) -> (Option<Kind>, Option<Kind>) {
        (
            self.old_node(index).map(|n| n.kind),
            self.new_node(index).map(|n| n.kind),
        )
    }
    pub fn sizes(&self, index: usize, dimension: Dimension) -> (Option<Measure>, Option<Measure>) {
        (
            measure(&self.baseline, self.nodes[index].old, dimension),
            measure(&self.current, self.nodes[index].new, dimension),
        )
    }
    /// Names from the compared root to this row, for display only.
    pub fn path(&self, index: usize) -> String {
        let mut names = Vec::new();
        let mut at = Some(index as u32);
        while let Some(i) = at {
            let node = &self.nodes[i as usize];
            if node.parent.is_some() {
                names.push(self.name(i as usize));
            }
            at = node.parent;
        }
        names.reverse();
        names.join("/")
    }
    fn native_relative_path(&self, index: usize) -> Option<String> {
        let diff = &self.nodes[index];
        let (result, node) = if let Some(new) = diff.new {
            (&self.current, new)
        } else {
            (&self.baseline, diff.old?)
        };
        let root = &result.nodes[0].native_locator;
        let path = &result.nodes[node as usize].native_locator;
        let tail = native_tail(encoding(root), root, path)?;
        let (prefix, _) = root.split_once(':')?;
        Some(format!("{prefix}:{tail}"))
    }
    /// The status shown for an event row: a directory that is only an event
    /// because a listing was incomplete reports Unknown, not its subtree status.
    pub fn event_status(&self, index: usize, dimension: Dimension) -> Status {
        let node = &self.nodes[index];
        if node.form == Form::Container {
            Status::Unknown
        } else {
            node.status(dimension)
        }
    }
    /// Stream a CSV report of logical size changes across the compared area.
    pub fn write_csv(&self, mut writer: impl Write) -> io::Result<()> {
        writer.write_all(
            concat!(
                "before_utc,after_utc,relative_path,status,confirmed_logical_delta_bytes,",
                "uncertainty_reason,before_partial,after_partial,scope,native_relative_path\r\n"
            )
            .as_bytes(),
        )?;
        let before = crate::i18n::timestamp_for_export(self.baseline.started_unix_seconds);
        let after = crate::i18n::timestamp_for_export(self.current.started_unix_seconds);
        let before_partial = self.limitations.contains(&Limitation::BaselinePartial);
        let after_partial = self.limitations.contains(&Limitation::CurrentPartial);
        let scope = if self.limitations.iter().any(|limitation| {
            matches!(
                limitation,
                Limitation::SharedExclusions | Limitation::DifferentExclusions
            )
        }) {
            "shared_area"
        } else {
            "recorded_area"
        };
        let mut write_row = |path: &str, status: &str, delta: &str, reason: &str, native: &str| {
            write!(
                writer,
                "{before},{after},\"{path}\",{status},{delta},{reason},{before_partial},{after_partial},{scope},{native}\r\n"
            )
        };
        let dimension = Dimension::Logical;
        let mut has_changes = false;
        for (index, node) in self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| node.is_event())
        {
            let status = self.event_status(index, dimension);
            if status == Status::SameSize {
                continue;
            }
            let reason = node.reason(dimension);
            let confirmed = node.confirmed(dimension);
            // An incomplete container is an unknown listing event. Its confirmed
            // amount belongs to the children, which are written separately.
            let delta = if status == Status::Unknown || (confirmed == 0 && reason != Reason::None) {
                String::new()
            } else {
                confirmed.to_string()
            };
            // The dot prefix makes even a formula-like name a literal relative path.
            let path = if index == 0 {
                ".".to_owned()
            } else {
                format!("./{}", self.path(index).replace('"', "\"\""))
            };
            // The lossless suffix distinguishes lossy names from each other and
            // from a filename containing a literal replacement character.
            let native = if path.contains('\u{fffd}') {
                self.native_relative_path(index).unwrap_or_default()
            } else {
                String::new()
            };
            write_row(&path, status.csv_code(), &delta, reason.csv_code(), &native)?;
            has_changes = true;
        }
        if !has_changes {
            write_row("", "", "", "", "")?;
        }
        Ok(())
    }
    /// Event rows matching a status filter and a case-insensitive name query.
    pub fn events(
        &self,
        dimension: Dimension,
        statuses: u8,
        query: &str,
        sort: ChangeSort,
    ) -> Vec<u32> {
        let query = query.to_lowercase();
        let mut rows: Vec<u32> = (0..self.nodes.len() as u32)
            .filter(|&i| {
                let node = &self.nodes[i as usize];
                node.is_event()
                    && self.event_status(i as usize, dimension).bit() & statuses != 0
                    && (query.is_empty() || self.name(i as usize).to_lowercase().contains(&query))
            })
            .collect();
        let amount = |i: &u32| {
            if self.nodes[*i as usize].form == Form::Container {
                0
            } else {
                self.nodes[*i as usize].confirmed(dimension)
            }
        };
        match sort {
            ChangeSort::Growth => rows.sort_by(|a, b| amount(b).cmp(&amount(a)).then(a.cmp(b))),
            ChangeSort::Decrease => rows.sort_by(|a, b| amount(a).cmp(&amount(b)).then(a.cmp(b))),
            ChangeSort::Name => rows.sort_by(|a, b| {
                self.name(*a as usize)
                    .to_lowercase()
                    .cmp(&self.name(*b as usize).to_lowercase())
                    .then(a.cmp(b))
            }),
        }
        rows
    }
    /// Direct children of a row that should be listed for a status filter, sorted
    /// like `events`. Containers appear when any event below them matches.
    pub fn tree_children(
        &self,
        index: usize,
        dimension: Dimension,
        statuses: u8,
        query: &str,
        sort: ChangeSort,
    ) -> Vec<u32> {
        let query = query.to_lowercase();
        let mut rows: Vec<u32> = self.nodes[index]
            .children()
            .map(|i| i as u32)
            .filter(|&i| {
                let node = &self.nodes[i as usize];
                node.mask(dimension) & statuses != 0
                    && (query.is_empty()
                        || self.name(i as usize).to_lowercase().contains(&query)
                        || node.is_container())
            })
            .collect();
        let amount = |i: &u32| self.nodes[*i as usize].confirmed(dimension);
        match sort {
            ChangeSort::Growth => rows.sort_by(|a, b| amount(b).cmp(&amount(a)).then(a.cmp(b))),
            ChangeSort::Decrease => rows.sort_by(|a, b| amount(a).cmp(&amount(b)).then(a.cmp(b))),
            ChangeSort::Name => rows.sort_by(|a, b| {
                self.name(*a as usize)
                    .to_lowercase()
                    .cmp(&self.name(*b as usize).to_lowercase())
                    .then(a.cmp(b))
            }),
        }
        rows
    }
    /// Event counts and amounts inside one row's subtree, computed on demand.
    pub fn subtree_totals(&self, index: usize, dimension: Dimension) -> Totals {
        let mut stack = vec![index];
        let mut totals = Totals::default();
        while let Some(i) = stack.pop() {
            let node = &self.nodes[i];
            add_event(&mut totals, node, &self.baseline, &self.current, dimension);
            if node.form == Form::Container {
                stack.extend(node.children());
            }
        }
        totals
    }
}
