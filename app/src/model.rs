//! A model in 3D: the glTF the backend writes for a model entry (/api/glb). Drag to turn, wheel to zoom, framed to fit on open, and
//! Export glTF. scene.rs reads it on a worker thread and gpu.rs draws it.

use crate::backend::{enc, Backend};
use crate::scene::{frame, read, Eye, Scene};
use crate::{gpu, Texts};
use eframe::egui;
use eframe::egui_wgpu;
use std::collections::HashSet;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

pub struct ModelView {
    /// the entry shown (or being read)
    path: String,
    rx: Option<Receiver<Result<Scene, String>>>,
    model: Option<Result<Arc<Scene>, String>>,
    eye: Eye,
    /// why Export glTF failed
    note: Option<String>,
}

impl Default for ModelView {
    fn default() -> Self {
        ModelView { path: String::new(), rx: None, model: None, eye: Eye { yaw: 0.7, pitch: 0.35, zoom: 1.0 }, note: None }
    }
}

impl ModelView {
    /// The model of entry `path` (a .zdr, .zdd or .zft), shown in the space `ui` gives.
    pub fn ui(&mut self, ui: &mut egui::Ui, b: &Backend, t: &Texts, path: &str) {
        if path != self.path {
            *self = ModelView { path: path.to_string(), ..Default::default() };
            match b.api() {
                Ok(api) => {
                    let (tx, rx) = channel();
                    let (ctx, q) = (ui.ctx().clone(), format!("/api/glb?p={}", enc(path)));
                    std::thread::spawn(move || {
                        let _ = tx.send(api.get(&q).and_then(read));
                        ctx.request_repaint();
                    });
                    self.rx = Some(rx);
                }
                Err(e) => self.model = Some(Err(e)),
            }
        }
        if let Some(r) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.model = Some(r.map(Arc::new));
            self.rx = None;
        }
        let m = match &self.model {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t.t("Reading the model…"));
                });
                return;
            }
            Some(Err(e)) => {
                ui.colored_label(egui::Color32::LIGHT_RED, e.as_str());
                if ui.button(t.t("Try again")).clicked() {
                    self.path.clear();
                }
                return;
            }
            Some(Ok(m)) => m.clone(),
        };
        ui.horizontal(|ui| {
            ui.label(t.t("Drag to turn, wheel to zoom."));
            if ui.button(t.t("Export glTF")).clicked() {
                let name = format!("{}.glb", path.rsplit('/').next().unwrap_or("model"));
                if let Some(to) = rfd::FileDialog::new().set_file_name(name).add_filter("glTF", &["glb"]).save_file() {
                    self.note = crate::put(&to, &m.glb).err().map(|e| format!("{} {e}", t.t("Could not save it:")));
                }
            }
            if let Some(n) = &self.note {
                ui.colored_label(egui::Color32::LIGHT_RED, n.as_str());
            }
        });
        // (one with animations of its own stands as at the start of the first)
        canvas(ui, t, &mut self.eye, &m, frame(m.lo, m.hi), (0, 0.0), &HashSet::new());
    }
}

/// `scene` in the space `ui` has left, turned by dragging and zoomed by the wheel. `about` is what is in view at `zoom` 1: a middle and how
/// far around it. `now` is the animation and its second. `off` is what of a ped is left out.
pub(crate) fn canvas(ui: &mut egui::Ui, t: &Texts, eye: &mut Eye, scene: &Arc<Scene>, about: ([f32; 3], f32), now: (usize, f32), off: &HashSet<&str>) {
    if scene.slow.load(Relaxed) {
        ui.colored_label(egui::Color32::LIGHT_RED, t.t("This model takes the graphics card too long to draw. Close other programs that use it, or try one with fewer triangles."));
        if ui.button(t.t("Try again")).clicked() {
            // (from near it there is more to draw)
            eye.zoom = eye.zoom.max(1.0);
            scene.slow.store(false, Relaxed);
        }
        return;
    }
    let (rect, resp) = ui.allocate_exact_size(ui.available_size().max(egui::vec2(1.0, 1.0)), egui::Sense::drag());
    let d = resp.drag_delta();
    eye.yaw -= d.x * 0.01;
    eye.pitch = (eye.pitch + d.y * 0.01).clamp(-1.5, 1.5);
    if resp.hovered() {
        let wheel = ui.input(|i| i.smooth_scroll_delta.y);
        eye.zoom = (eye.zoom * (-wheel * 0.002).exp()).clamp(0.08, 8.0);
    }
    let ppp = ui.ctx().pixels_per_point();
    let px = [(rect.width() * ppp).round().max(1.0) as u32, (rect.height() * ppp).round().max(1.0) as u32];
    let [r, g, b, _] = ui.visuals().extreme_bg_color.to_array().map(|c| c as f64 / 255.0);
    let window = Some(ui.ctx().clone());
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(rect, gpu::Draw { window, ..picture(scene, eye, about, now, off, px, [r, g, b]) }));
}

/// What `canvas` shows, `px` large.
pub(crate) fn picture(scene: &Arc<Scene>, eye: &Eye, about: ([f32; 3], f32), now: (usize, f32), off: &HashSet<&str>, px: [u32; 2], bg: [f64; 3]) -> gpu::Draw {
    let view = eye.view(about.0, about.1, px);
    let (bones, shaped) = (scene.pose(now.0, now.1), scene.shaped(now.0, now.1));
    let shown = scene.shown(off, &bones, &view.vp, view.pixel);
    gpu::Draw { scene: scene.clone(), shown, bones, shaped, view, px, bg, window: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In place of a picture that takes too long there is a line that says so, until it is asked for again.
    #[test]
    fn a_picture_that_takes_too_long_is_not_drawn_again() {
        let s = Arc::new(read(crate::scene::tests::still()).unwrap());
        let eye = Eye { yaw: 0.0, pitch: 0.0, zoom: 0.1 };
        let mut p = crate::clip::tests::Page::new((s.clone(), eye), |(s, eye), ui| canvas(ui, &Texts::default(), eye, s, frame(s.lo, s.hi), (0, 0.0), &HashSet::new()));
        assert!(p.frame(vec![]).is_empty());
        s.slow.store(true, Relaxed);
        assert!(p.frame(vec![])[0].0.starts_with("This model takes the graphics card too long to draw."));
        p.click("Try again");
        assert!(p.frame(vec![]).is_empty() && !s.slow.load(Relaxed) && p.v.1.zoom == 1.0);
    }

    /// The time from asking for a model to its first frame: VICERPF_GAME_DIR and VICERPF_BIN set, the entry in
    /// VICERPF_APP_MODEL (else the picador), `cargo test --release -- --ignored a_model_opens --nocapture`. Opens a
    /// window; VICERPF_APP_MODELHOLD=<s> keeps it turning that long after (for a picture).
    #[test]
    #[ignore = "opens a window on a model of the game"]
    fn a_model_opens() {
        use std::time::{Duration, Instant};
        struct T(Backend, ModelView, Texts, String, Option<Instant>, Option<Instant>, Duration);
        impl eframe::App for T {
            fn ui(&mut self, ui: &mut egui::Ui, _f: &mut eframe::Frame) {
                egui::CentralPanel::default().show(ui, |ui| match self.0.state() {
                    crate::backend::State::Ready => {
                        let asked = *self.4.get_or_insert_with(Instant::now);
                        // the model came in a frame ago, so that frame drew it
                        if let (Some(Ok(m)), None) = (&self.1.model, self.5) {
                            self.5 = Some(Instant::now());
                            eprintln!("first frame {:.2} s after asking: {} triangles, {} parts, {} images, glb {} KB", asked.elapsed().as_secs_f32(), m.idx.len() / 3, m.parts.len(), m.images.iter().flatten().count(), m.glb.len() >> 10);
                            let t = Instant::now();
                            let g = self.0.get(&format!("/api/glb?p={}", enc(&self.3))).unwrap();
                            let t2 = Instant::now();
                            read(g).unwrap();
                            eprintln!("again: fetch {:.2} s, read {:.2} s", (t2 - t).as_secs_f32(), t2.elapsed().as_secs_f32());
                        }
                        if let Some(Err(e)) = &self.1.model {
                            panic!("{e}");
                        }
                        if let Some(d) = self.5 {
                            self.1.eye.yaw += 0.01;
                            if d.elapsed() > self.6 {
                                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                            }
                        }
                        let p = self.3.clone();
                        self.1.ui(ui, &self.0, &self.2, &p);
                        ui.ctx().request_repaint();
                    }
                    crate::backend::State::Failed(w) | crate::backend::State::Unfit(w) => panic!("{w}"),
                    crate::backend::State::Starting(_) => ui.ctx().request_repaint_after(Duration::from_millis(100)),
                });
            }
        }
        let game = std::path::PathBuf::from(std::env::var_os("VICERPF_GAME_DIR").expect("VICERPF_GAME_DIR"));
        let entry = std::env::var("VICERPF_APP_MODEL").unwrap_or("/levels.rpf/levels/americas/vehicles/vehicles_cars_pickup.rpf/picador_hi.zft".into());
        let hold = Duration::from_secs_f32(std::env::var("VICERPF_APP_MODELHOLD").ok().and_then(|s| s.parse().ok()).unwrap_or(0.0));
        let mut opts = eframe::NativeOptions::default();
        opts.wgpu_options.surface.present_mode = egui_wgpu::wgpu::PresentMode::AutoNoVsync;
        opts.viewport = egui::ViewportBuilder::default().with_inner_size([1280.0, 720.0]).with_title("vicerpf model test");
        #[cfg(windows)]
        {
            // the test runs off the main thread
            opts.event_loop_builder = Some(Box::new(|b| {
                use winit::platform::windows::EventLoopBuilderExtWindows;
                b.with_any_thread(true);
            }));
        }
        eframe::run_native("vicerpf-model-test", opts, Box::new(move |_| Ok(Box::new(T(Backend::start(&game), ModelView::default(), Texts::default(), entry, None, None, hold))))).unwrap();
    }
}
