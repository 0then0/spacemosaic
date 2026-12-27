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
                Some(Err(_)) => {
                    ui.label(t("copies_source_changed"));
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
    for (section, paths) in [found.copies.len(), found.links.len(), found.unchecked.len()]
        .into_iter()
        .enumerate()
    {
        if paths == 0 {
            continue;
        }
        if section != 0 {
            ui.separator();
            let key = if section == 1 {
                "copies_links"
            } else {
                "copies_unchecked"
            };
            ui.strong(format!("{}: {}", t(key), number(paths)));
        }
        let range = result_page(ui, language, paths, &mut pages[section]);
        let start = range.start;
        for i in range {
            let id = match section {
                0 => {
                    let (group, id) = found.copies[i];
                    if i == start || found.copies[i - 1].0 != group {
                        ui.strong(format!("{} {}", t("copies_group"), number(group)));
                    }
                    id
                }
                1 => found.links[i],
                _ => found.unchecked[i],
            };
            ui.label(app::details_locator(&scan.nodes[id]));
        }
    }
}
