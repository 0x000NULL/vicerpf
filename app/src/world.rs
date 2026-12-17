//! World data on a tile: collision, navmesh, lights, water and the height map, each drawn from the game's files.

use crate::backend::Backend;
use crate::Texts;
use eframe::egui;

#[derive(Default)]
pub struct WorldView {}

impl WorldView {
    pub fn ui(&mut self, ui: &mut egui::Ui, _b: &Backend, t: &Texts) {
        ui.label(t.t("World"));
    }
}
