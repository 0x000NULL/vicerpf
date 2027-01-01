//! A .glb file of the user's own, played beside the game's clips on the Animations tab (clips.rs): its bones and its shapes (a face's
//! lips) move as its animations say. It is only looked at: nothing of it goes to vicerpf or into a mod.

use crate::clip::{about, seconds, Playing};
use crate::model::canvas;
use crate::scene::{frame, read, Eye, Scene};
use crate::Texts;
use eframe::egui;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

/// Why there is nothing of the file on the screen.
#[derive(Debug, PartialEq)]
enum Not {
    /// it is another kind of file
    Glb,
    Read(String),
}

struct On {
    scene: Arc<Scene>,
    /// the middle of what is seen, and how far around it
    about: ([f32; 3], f32),
}

pub struct FileView {
    path: PathBuf,
    rx: Option<Receiver<Result<On, Not>>>,
    on: Option<Result<On, Not>>,
    pub play: Playing,
    eye: Eye,
}

fn load(path: &Path) -> Result<On, Not> {
    let d = std::fs::read(path).map_err(|e| Not::Read(e.to_string()))?;
    if !d.starts_with(b"glTF") {
        return Err(Not::Glb);
    }
    let mut scene = read(d).map_err(Not::Read)?;
    scene.glb = Vec::new();
    let about = if scene.takes.is_empty() { frame(scene.lo, scene.hi) } else { about(&scene, 0) };
    Ok(On { scene: Arc::new(scene), about })
}

impl FileView {
    pub fn new(ctx: &egui::Context, path: PathBuf) -> FileView {
        // from the front, a little to its side: a glTF model looks along z
        let mut v = FileView { path, rx: None, on: None, play: Playing::default(), eye: Eye { yaw: 0.6, pitch: 0.15, zoom: 1.0 } };
        v.read(ctx);
        v
    }

    /// Reads the file. What is on the screen stays until it is there.
    fn read(&mut self, ctx: &egui::Context) {
        let (tx, rx) = channel();
        let (path, ctx) = (self.path.clone(), ctx.clone());
        std::thread::spawn(move || {
            // (where the glTF reader gives up on a damaged file, `tx` goes without a word)
            struct Then(egui::Context);
            impl Drop for Then {
                fn drop(&mut self) {
                    self.0.request_repaint();
                }
            }
            let _then = Then(ctx);
            let tx = tx;
            let _ = tx.send(load(&path));
        });
        self.rx = Some(rx);
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, t: &Texts) {
        let got = self.rx.as_ref().and_then(|rx| match rx.try_recv() {
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Not::Read("the file is damaged".into()))),
            Ok(r) => Some(r),
        });
        if let Some(r) = got {
            let was = std::mem::replace(&mut self.on, Some(r));
            self.rx = None;
            if let Some(Ok(on)) = &mut self.on {
                // read again, it stays at its animation (another one can be before it now) and its moment
                let name = was.and_then(Result::ok).and_then(|was| was.scene.takes.get(self.play.take).map(|t| t.name.clone()));
                let same = on.scene.takes.iter().position(|t| Some(&t.name) == name.as_ref());
                self.play.take = same.unwrap_or(self.play.take).min(on.scene.takes.len().saturating_sub(1));
                self.play.now = self.play.now.min(seconds(&on.scene, self.play.take));
                if self.play.take > 0 {
                    on.about = about(&on.scene, self.play.take);
                }
            }
        }
        ui.heading(self.path.file_name().unwrap_or_default().to_string_lossy());
        ui.label(self.path.display().to_string());
        let mut again = false;
        match &mut self.on {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t.t("Reading the model…"));
                });
            }
            Some(Err(why)) => {
                let why = match why {
                    Not::Glb => t.t("This is not a .glb file. In Blender, export as glTF 2.0 and pick the format glTF Binary (.glb).").to_string(),
                    Not::Read(why) => t.t("It could not be read: {why}").replace("{why}", why),
                };
                ui.colored_label(egui::Color32::LIGHT_RED, why);
                again = ui.add_enabled(self.rx.is_none(), egui::Button::new(t.t("Try again"))).clicked();
            }
            Some(Ok(on)) => {
                let scene = on.scene.clone();
                self.play.go(ui, &scene);
                ui.horizontal_wrapped(|ui| {
                    if !scene.takes.is_empty() && self.play.buttons(ui, t, &scene) {
                        on.about = about(&scene, self.play.take);
                    }
                    again = ui.add_enabled(self.rx.is_none(), egui::Button::new(t.t("Read again"))).on_hover_text(t.t("Press it after you save the file again.")).clicked();
                });
                if scene.takes.is_empty() {
                    ui.label(t.t("This file has no animation."));
                } else {
                    self.play.bar(ui, &scene);
                }
                if scene.images.iter().any(Option::is_none) {
                    ui.label(t.t("Some of its pictures are left out: only PNG pictures inside the file are shown."));
                }
                ui.label(t.t("Drag to turn, wheel to zoom."));
                canvas(ui, t, &mut self.eye, &scene, on.about, (self.play.take, self.play.now), &HashSet::new());
            }
        }
        if again {
            self.read(ui.ctx());
        }
    }
}
