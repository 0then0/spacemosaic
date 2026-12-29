use super::*;
use crate::{
    job::Job,
    scan::copies::{self, Matches, Outcome},
};

pub(super) struct Search {
    pub source: usize,
    pub job: Job<Outcome>,
    pub outcome: Option<Outcome>,
    pub pages: [usize; 3],
}

impl ExplorerApp {
    fn copy_scope(&self) -> Option<&Arc<ScanResult>> {
        self.local_scan()
            .filter(|_| self.navigation.page == Page::Largest)
    }

    pub(super) fn copy_search_button(&mut self, ui: &mut egui::Ui) {
        let Some(scan) = self.copy_scope() else {
            return;
        };
        let selected = self
            .navigation
            .selected
            .filter(|&index| copies::available(scan, index));
        let enabled = selected.is_some()
            && self.copies.is_none()
            && self.caches.is_none()
            && self.open_job.is_none();
        if ui
            .add_enabled(
                enabled,
                egui::Button::new(i18n::text(self.language, "find_copies")).wrap(),
            )
            .on_hover_text(i18n::text(self.language, "copies_help"))
            .clicked()
            && let Some(source) = selected
        {
            self.copies = Some(Search {
                source,
                job: copies::start(scan.clone(), source),
                outcome: None,
                pages: [0; 3],
            });
        }
    }

    pub(super) fn copy_search_window(&mut self, context: &egui::Context) {
        if self.copies.is_none() {
            return;
        }
        let Some(scan) = self.copy_scope().cloned() else {
            self.copies = None;
            return;
        };
        let search = self.copies.as_mut().unwrap();
        if self.navigation.selected != Some(search.source) {
            self.copies = None;
            return;
        }
        if search.outcome.is_none() {
            search.outcome = search.job.take();
        }
        let language = self.language;
        let t = |key| i18n::text(language, key);
        let mut open = true;
        let mut close = false;
        search_window(context, language, "find_copies", &mut open).show(context, |ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
            ui.strong(t("compare_source"));
            ui.label(app::details_locator(&scan.nodes[search.source]));
            ui.separator();
            match &search.outcome {
                None => {
                    let bytes = search
                        .job
                        .progress
                        .load(std::sync::atomic::Ordering::Relaxed);
                    ui.horizontal_wrapped(|ui| {
                        ui.spinner();
                        ui.label(format!(
                            "{}: {}",
                            t("copies_progress"),
                            i18n::bytes(language, bytes)
                        ));
                        close = ui.button(t("cancel")).clicked();
                    });
                    context.request_repaint_after(Duration::from_millis(100));
                    return;
                }
                Some(Err(error)) => {
                    show_search_error(ui, language, error);
                }
                Some(Ok(found)) => {
                    show_matches(ui, language, &scan, found, &mut search.pages);
                }
            }
            close = ui.button(t("close")).clicked();
        });
        if !open || close {
            // Dropping the job also disconnects any reply already in flight.
            self.copies = None;
        }
    }
}

fn show_matches(
    ui: &mut egui::Ui,
    language: usize,
    scan: &ScanResult,
    found: &Matches,
    pages: &mut [usize; 3],
) {
    let t = |key| i18n::text(language, key);
    let number = |n: usize| i18n::integer(language, n as u64);
    if let Some(reason) = scan.incomplete_reason() {
        ui.strong(t("partial"));
        ui.label(t(reason));
    }
    exclusions::show_rules(ui, language, scan);
    if found.count == 0 && found.unchecked.is_empty() {
        ui.strong(t("copies_none"));
    } else {
        ui.strong(format!("{}: {}", t("copies_found"), number(found.count)));
    }
    if !found.unchecked.is_empty() {
        ui.label(t("copies_incomplete"));
    }
    let range = result_page(ui, language, found.copies.len(), &mut pages[0]);
    let mut previous = None;
    for &(group, id) in &found.copies[range] {
        if previous != Some(group) {
            ui.strong(format!("{} {}", t("copies_group"), number(group)));
            previous = Some(group);
        }
        ui.label(app::details_locator(&scan.nodes[id]));
    }
    if !found.links.is_empty() {
        ui.separator();
        ui.strong(format!(
            "{}: {}",
            t("copies_links"),
            number(found.links.len())
        ));
        let range = result_page(ui, language, found.links.len(), &mut pages[1]);
        for &id in &found.links[range] {
            ui.label(app::details_locator(&scan.nodes[id]));
        }
    }
    show_unchecked(ui, language, scan, &found.unchecked, &mut pages[2]);
}
