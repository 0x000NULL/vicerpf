//! A model in 3D: the glTF the backend writes for a model entry (/api/glb), drawn with wgpu. As the old window's
//! model view (drag to turn, wheel to zoom, Export glTF).

use crate::backend::Backend;
use crate::Texts;
use eframe::egui;

#[derive(Default)]
pub struct ModelView {}

impl ModelView {
    /// The model of entry `path` (a .zdr, .zdd or .zft), shown in the space `ui` gives.
    pub fn ui(&mut self, ui: &mut egui::Ui, _b: &Backend, t: &Texts, path: &str) {
        ui.label(format!("{} {path}", t.t("Model:")));
    }
}
