//! Search and Tools: finding entries by name or by the text inside them, and the background jobs (name list,
//! indexes, verify, compare with another build) with their logs. As the old window's search box and Tools menu
//! (/api/find, /api/search, /api/job, /api/jobs, /api/job-log, /api/job-stop).

use crate::backend::Backend;
use crate::Texts;
use eframe::egui;

#[derive(Default)]
pub struct ToolsView {}

impl ToolsView {
    /// `goto`: set it to an entry's path to show that entry in Browse.
    pub fn ui(&mut self, ui: &mut egui::Ui, _b: &Backend, t: &Texts, _goto: &mut Option<String>) {
        ui.label(t.t("Tools"));
    }
}
