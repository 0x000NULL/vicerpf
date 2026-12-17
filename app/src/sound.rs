//! Sound packs: a pack's streams, each one's waveform and spectrogram, played alone or as layers together.

use crate::backend::Backend;
use crate::Texts;
use eframe::egui;

#[derive(Default)]
pub struct SoundView {}

impl SoundView {
    pub fn ui(&mut self, ui: &mut egui::Ui, _b: &Backend, t: &Texts) {
        ui.label(t.t("Sound"));
    }
}
