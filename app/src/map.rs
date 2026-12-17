//! The world map: the index `vicerpf map build` writes (map.bin), read through /api/map, in 2D and 3D.

use crate::backend::Backend;
use crate::Texts;
use eframe::egui;

#[derive(Default)]
pub struct MapView {}

impl MapView {
    pub fn ui(&mut self, ui: &mut egui::Ui, _b: &Backend, t: &Texts) {
        ui.label(t.t("Map"));
    }
}
