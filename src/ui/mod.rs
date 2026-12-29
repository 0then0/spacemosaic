//! Storage exploration UI. The list and treemap share a single selection and directory.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::preferences::WindowState;
use crate::{
    bridge::{self, Listing},
    i18n,
    preferences::{self, Preferences},
    scan::{self, Kind, ScanResult, Sort},
    theme::{self, Appearance},
};
mod app;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod caches;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod copies;
mod exclusions;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod local_date;
mod navigation;
mod phone;
mod saved;
mod search;
mod tree;
mod treemap;
#[cfg(test)]
use crate::compare::Dimension;
use eframe::egui::{self, RichText};
use phone::{PhoneOverlay, PhoneView};
use saved::{Changes, OpenTarget, SavedResult, View};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::path::Path;
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Directory,
    Largest,
    Extensions,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Default)]
struct ModificationFilter {
    input: String,
    before: Option<std::time::SystemTime>,
    skipped: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExtensionColumn {
    Name,
    Size,
    Files,
}
impl ExtensionColumn {
    fn key(self) -> &'static str {
        match self {
            Self::Name => "extension",
            Self::Size => "size",
            Self::Files => "file_count",
        }
    }
}

pub struct ExplorerApp {
    compact_layout: bool,
    phone_home: bool,
    phone_view: PhoneView,
    phone_overlay: Option<PhoneOverlay>,
    language: usize,
    preferences: Preferences,
    preferences_path: Option<PathBuf>,
    saved_preferences: Preferences,
    last_preferences_write: Instant,
    preferences_write_failed: bool,
    settings_open: bool,
    tree: tree::TreeState,
    appearance: Appearance,
    service: scan::Service,
    job: Option<scan::Job>,
    /// The result on screen: the latest scan or the opened saved result.
    result: Option<Arc<ScanResult>>,
    /// Result of the latest scan started in this session.
    live: Option<Arc<ScanResult>>,
    view: View,
    saved: Option<SavedResult>,
    /// A second opened file, so two snapshots can be compared without a scan.
    second: Option<SavedResult>,
    open_job: Option<crate::job::OpenJob>,
    open_name: String,
    open_target: OpenTarget,
    /// Further files to read after the current one, when several were given at once.
    open_queue: std::collections::VecDeque<PathBuf>,
    open_error: Option<crate::import::ImportError>,
    changes: Changes,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    copies: Option<copies::Search>,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    caches: Option<caches::Search>,
    /// Id of the resizable map panel, which depends on its parent ui in egui 0.37.
    #[cfg(test)]
    map_panel_id: Option<egui::Id>,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    native_open: Option<mpsc::Receiver<crate::mobile::OpenOutcome>>,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    native_open_target: OpenTarget,
    /// Test hook: total bytes saved-result work may use where no memory reading exists.
    #[cfg(test)]
    memory_budget: Option<usize>,
    scope: Option<PathBuf>,
    provider_scope: Option<(u64, String)>,
    navigation: navigation::NavigationState,
    search: search::SearchState,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    modification_filter: ModificationFilter,
    sort: Sort,
    allocated: bool,
    cross_filesystems: bool,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    exclusions: exclusions::Editor,
    rows: Vec<usize>,
    extensions: Vec<(String, u64, scan::Measure)>,
    extension_sort: (ExtensionColumn, bool), // Column and descending order.
    dirty: bool,
    preview: Option<Listing>,
    mobile_busy: bool,
    notice: Option<&'static str>,
    export: Option<mpsc::Receiver<crate::mobile::ExportOutcome>>,
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    export_comparison: std::sync::Weak<crate::compare::Comparison>,
    map: treemap::MapState,
    #[cfg(any(target_os = "android", target_os = "ios"))]
    native_settings: Option<(Appearance, usize)>,
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
impl ExplorerApp {
    fn local_scan(&self) -> Option<&Arc<ScanResult>> {
        let scan = self.live.as_ref()?;
        (self.view == View::Live
            && Arc::ptr_eq(scan, self.result.as_ref()?)
            && scan.hard_link_groups.is_some())
        .then_some(scan)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn search_window<'a>(
    context: &egui::Context,
    language: usize,
    title: &'static str,
    open: &'a mut bool,
) -> egui::Window<'a> {
    let bounds = context.content_rect().shrink(12.0);
    egui::Window::new(i18n::text(language, title))
        .id(egui::Id::unique(title))
        .open(open)
        .collapsible(false)
        .constrain_to(bounds)
        .default_width(540.0)
        .max_width(bounds.width() - 24.0)
        .max_height(bounds.height() - 48.0)
        .vscroll(true)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn show_search_error(ui: &mut egui::Ui, language: usize, error: &scan::live_file::Error) {
    use scan::live_file::Error;
    let t = |key| i18n::text(language, key);
    match error {
        Error::Cancelled => {}
        Error::Source(issue) => {
            if cfg!(target_os = "macos") {
                ui.label(t(issue.key()));
                ui.label(t(if issue.not_local() {
                    "copies_source_download"
                } else {
                    "copies_source_retry"
                }));
            } else {
                ui.label(t("copies_source_changed"));
            }
        }
        #[cfg(target_os = "macos")]
        Error::Protection(e) => {
            ui.label(format!("{} ({e})", t("check_protection")));
        }
        #[cfg(target_os = "macos")]
        Error::Restore(e) => {
            ui.label(format!("{} ({e})", t("check_restore")));
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn show_unchecked(
    ui: &mut egui::Ui,
    language: usize,
    scan: &ScanResult,
    paths: &[(usize, scan::live_file::Issue)],
    page: &mut usize,
) {
    if paths.is_empty() {
        return;
    }
    ui.separator();
    ui.strong(format!(
        "{}: {}",
        i18n::text(language, "copies_unchecked"),
        i18n::integer(language, paths.len() as u64)
    ));
    let range = result_page(ui, language, paths.len(), page);
    for (index, issue) in &paths[range] {
        ui.label(app::details_locator(&scan.nodes[*index]));
        if cfg!(target_os = "macos") {
            ui.small(i18n::text(language, issue.key()));
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn result_page(
    ui: &mut egui::Ui,
    language: usize,
    paths: usize,
    page: &mut usize,
) -> std::ops::Range<usize> {
    const PAGE: usize = 12;
    let t = |key| i18n::text(language, key);
    let number = |n: usize| i18n::integer(language, n as u64);
    let last = paths.saturating_sub(1) / PAGE;
    if last > 0 {
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(*page > 0, egui::Button::new(t("previous_page")))
                .clicked()
            {
                *page -= 1;
            }
            ui.label(format!("{} / {}", number(*page + 1), number(last + 1)));
            if ui
                .add_enabled(*page < last, egui::Button::new(t("next_page")))
                .clicked()
            {
                *page += 1;
            }
        });
    }
    let start = *page * PAGE;
    start..paths.min(start + PAGE)
}

// Presentation only: native actions and exports retain the original locator.
fn readable_locator(locator: &str) -> String {
    let mut decoded = Vec::with_capacity(locator.len());
    let mut bytes = locator.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let (Some(a), Some(b)) = (bytes.next(), bytes.next()) else {
                return locator.into();
            };
            let (Some(a), Some(b)) = ((a as char).to_digit(16), (b as char).to_digit(16)) else {
                return locator.into();
            };
            decoded.push((a * 16 + b) as u8);
        } else {
            decoded.push(byte);
        }
    }
    String::from_utf8(decoded).unwrap_or_else(|_| locator.into())
}
// Stable colors keep the same folder or file type recognizable across navigation.
fn tile_color(node: Option<&scan::Node>) -> egui::Color32 {
    let palette = [
        0x285b87, 0x7850a1, 0x267065, 0x95602b, 0x93465e, 0x495fa1, 0x556c2c, 0x8b4d31,
    ];
    let Some(node) = node else {
        return egui::Color32::from_gray(72);
    };
    let key = if node.kind == Kind::Directory {
        node.locator.clone()
    } else {
        PathBuf::from(&node.name)
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let hash = key.bytes().fold(2166136261_u32, |h, b| {
        (h ^ u32::from(b)).wrapping_mul(16777619)
    });
    let color = palette[hash as usize % palette.len()];
    egui::Color32::from_rgb((color >> 16) as u8, (color >> 8) as u8, color as u8)
}
fn kind_key(kind: Kind) -> &'static str {
    match kind {
        Kind::Directory => "directory",
        Kind::File => "file",
        Kind::Link => "link",
        Kind::Other => "other",
    }
}
fn measure(language: usize, size: scan::Measure) -> String {
    i18n::measure(language, size)
}
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn reveal(path: &Path) -> bool {
    let parent = if path.is_dir() {
        path
    } else {
        path.parent().unwrap_or(path)
    };
    #[cfg(target_os = "macos")]
    let command = std::process::Command::new("open")
        .arg("-R")
        .arg(path)
        .spawn();
    #[cfg(target_os = "windows")]
    let command = std::process::Command::new("explorer.exe")
        .arg(parent)
        .spawn();
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let command = std::process::Command::new("xdg-open").arg(parent).spawn();
    let _ = parent;
    command.is_ok()
}

#[cfg(test)]
mod tests;
