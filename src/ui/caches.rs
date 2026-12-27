use super::*;
use crate::{
    job::Job,
    scan::caches::{self, Matches},
};

pub(super) struct Search {
    pub job: Job<Option<Matches>>,
    pub matches: Option<Matches>,
    pub pages: [usize; 2],
}

impl ExplorerApp {
    pub(super) fn cache_search_button(&mut self, ui: &mut egui::Ui) {
        let Some(scan) = self.local_scan() else {
            return;
        };
        let enabled = self.caches.is_none() && self.copies.is_none() && self.open_job.is_none();
        let mut button = egui::Button::new(i18n::text(self.language, "find_caches")).wrap();
        if self.compact_layout {
            button = button.min_size(egui::vec2(ui.available_width(), 48.0));
        }
        if ui
            .add_enabled(enabled, button)
            .on_hover_text(i18n::text(self.language, "caches_help"))
            .clicked()
        {
            self.caches = Some(Search {
                job: caches::start(scan.clone()),
                matches: None,
                pages: [0; 2],
            });
            self.phone_overlay = None;
        }
    }

    pub(super) fn cache_search_window(&mut self, context: &egui::Context) {
        if self.caches.is_none() {
            return;
        }
        let Some(scan) = self.local_scan().cloned() else {
            self.caches = None;
            return;
        };
        let search = self.caches.as_mut().unwrap();
        if search.matches.is_none() {
            search.matches = search.job.take().flatten();
        }
        let language = self.language;
        let t = |key| i18n::text(language, key);
        let mut open = true;
        let mut close = false;
        let mut target = None;
        search_window(context, language, "find_caches", &mut open)
            .default_height(540.0)
            .show(context, |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.visuals_mut().hyperlink_color = theme::accent(ui.visuals().dark_mode);
                ui.label(t("caches_help"));
                let Some(found) = &search.matches else {
                    ui.horizontal_wrapped(|ui| {
                        ui.spinner();
                        close = ui.button(t("cancel")).clicked();
                    });
                    context.request_repaint_after(Duration::from_millis(100));
                    return;
                };
                let partial = scan.incomplete_reason().is_some()
                    || !found.unchecked.is_empty()
                    || !found.total.determined();
                let total = t(if partial {
                    "caches_partial"
                } else {
                    "caches_total"
                });
                ui.strong(format!("{total}: {}", measure(language, found.total)));
                if let Some(reason) = scan.incomplete_reason() {
                    ui.label(t(reason));
                }
                exclusions::show_rules(ui, language, &scan);
                if found.directories.is_empty() {
                    ui.label(t("caches_none"));
                }
                let range =
                    result_page(ui, language, found.directories.len(), &mut search.pages[0]);
                for dir in &found.directories[range] {
                    let node = &scan.nodes[dir.index];
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(measure(language, node.logical));
                        if dir.nested {
                            ui.label(t("caches_nested"));
                        }
                    });
                    if ui
                        .link(app::details_locator(node))
                        .on_hover_text(t("open_folder"))
                        .clicked()
                    {
                        target = Some(dir.index);
                    }
                }
                if !found.unchecked.is_empty() {
                    ui.separator();
                    let count = found.unchecked.len();
                    ui.strong(format!(
                        "{}: {}",
                        t("copies_unchecked"),
                        i18n::integer(language, count as u64)
                    ));
                    let range = result_page(ui, language, count, &mut search.pages[1]);
                    for &index in &found.unchecked[range] {
                        ui.label(app::details_locator(&scan.nodes[index]));
                    }
                }
                close = ui.button(t("close")).clicked();
            });
        if let Some(index) = target {
            self.navigate(index);
            self.phone_home = false;
            self.phone_view = PhoneView::List;
            close = true;
        }
        if !open || close {
            self.caches = None;
        }
    }
}
