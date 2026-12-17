//! Changes: the staged files, building and installing a mod from them, the installed mods (order, uninstall), the
//! mod loader. As the old window's Changes panel (/api/staged, /api/unstage, /api/build, /api/mods, /api/order,
//! /api/uninstall, /api/loader).

use crate::backend::Backend;
use crate::Texts;
use eframe::egui;

#[derive(Default)]
pub struct ChangesView {}

impl ChangesView {
    /// `goto`: set it to an entry's path to show that entry in Browse.
    pub fn ui(&mut self, ui: &mut egui::Ui, _b: &Backend, t: &Texts, _goto: &mut Option<String>) {
        ui.label(t.t("Changes"));
    }
}
