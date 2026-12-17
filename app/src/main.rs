//! vicerpf's native app (plan.md 4c), on egui. Its backend is `vicerpf gui <game> --serve` (backend.rs): the
//! window draws, vicerpf reads the package.
//!
//!     vicerpf-app [<game folder>]
//!     vicerpf-app --week-one <list.jsonl> [<pictures folder>] [--auto <report.txt>]
//!
//! The game folder is the argument, else VICERPF_GAME_DIR, else the one chosen last time (app.json in the vicerpf
//! data folder), else asked for in the window, with a folder picker. For checks,
//! VICERPF_APP_TAB (browse, sound, map, changes, tools) picks the first tab, VICERPF_APP_SOUND opens a sound pack, VICERPF_APP_OPEN an
//! entry in Browse, and VICERPF_APP_MODS gives the backend another mods folder (a scratch one). Its texts come in
//! the languages vicerpf has (src/lang, and a user's own file in <data folder>\lang), by their English text.

// no console window: the app is started by a double click (its backend is started without one too)
#![cfg_attr(windows, windows_subsystem = "windows")]

mod backend;
mod browse;
mod changes;
mod map;
mod model;
mod sound;
mod tools;
mod weekone;
mod world;

use backend::{Backend, State};
use eframe::egui;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Browse,
    Sound,
    Map,
    Changes,
    Tools,
    World,
}

/// The window's texts in the language chosen, by their English text (English: none).
#[derive(Default)]
pub struct Texts(HashMap<String, String>);

impl Texts {
    pub fn t<'a>(&'a self, english: &'a str) -> &'a str {
        self.0.get(english).map_or(english, String::as_str)
    }
}

struct App {
    game: String,
    backend: Option<Backend>,
    tab: Tab,
    texts: Texts,
    /// the languages (code, name, machine-made), once the backend is ready
    langs: Vec<(String, String, bool)>,
    lang: String,
    browse: browse::BrowseView,
    sound: sound::SoundView,
    map: map::MapView,
    changes: changes::ChangesView,
    tools: tools::ToolsView,
    world: world::WorldView,
    /// an entry another tab asked Browse to show
    goto: Option<String>,
    /// the game folder was kept for the next start
    saved: bool,
    /// the name list's size, once asked (0: none yet); a build was started from the first-run banner
    names: Option<u64>,
    names_started: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext, game: Option<PathBuf>) -> App {
        weekone::chinese_font(&cc.egui_ctx);
        if let Some(r) = &cc.wgpu_render_state {
            let _ = map::WINDOW_FORMAT.set(r.target_format);
        }
        let mut app = App { game: game.as_ref().map(|g| g.display().to_string()).unwrap_or_default(), backend: None, tab: match std::env::var("VICERPF_APP_TAB").as_deref() {
                Ok("sound") => Tab::Sound,
                Ok("map") => Tab::Map,
                Ok("changes") => Tab::Changes,
                Ok("tools") => Tab::Tools,
                Ok("world") => Tab::World,
                _ => Tab::Browse,
            }, texts: Texts::default(), langs: Vec::new(), lang: "en".into(), browse: Default::default(), sound: Default::default(), map: Default::default(), changes: Default::default(), tools: Default::default(), world: Default::default(), goto: std::env::var("VICERPF_APP_OPEN").ok(), saved: false, names: None, names_started: false };
        if let Some(g) = game {
            app.backend = Some(Backend::start(&g));
        }
        app
    }

    fn set_lang(&mut self, code: &str) {
        let Some(b) = &self.backend else { return };
        self.lang = code.to_string();
        self.texts = Texts(match b.json(&format!("/api/lang?l={}", backend::enc(code))) {
            Ok(serde_json::Value::Object(m)) => m.into_iter().filter_map(|(k, v)| Some((k, v.as_str()?.to_string()))).collect(),
            _ => HashMap::new(),
        });
    }

    /// Asks for the game folder until the backend starts.
    fn choose_game(&mut self, ui: &mut egui::Ui) {
        ui.heading(self.texts.t("Choose the game folder"));
        ui.label(self.texts.t("The folder that holds the game's archives (common.rpf, data.rpf and the rest)."));
        ui.horizontal(|ui| {
            ui.text_edit_singleline(&mut self.game);
            if ui.button(self.texts.t("Browse…")).clicked() {
                if let Some(d) = rfd::FileDialog::new().set_title(self.texts.t("Choose the game folder")).pick_folder() {
                    self.game = d.display().to_string();
                }
            }
            if ui.button(self.texts.t("Open")).clicked() && !self.game.trim().is_empty() {
                self.backend = Some(Backend::start(std::path::Path::new(self.game.trim())));
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let state = self.backend.as_ref().map(Backend::state);
        match state {
            None => {
                egui::CentralPanel::default().show(ui, |ui| self.choose_game(ui));
                return;
            }
            Some(State::Starting(line)) => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.spinner();
                    ui.label(format!("{} {}", self.texts.t("Reading the archives:"), line));
                });
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                return;
            }
            Some(State::Failed(why)) => {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.colored_label(egui::Color32::LIGHT_RED, why);
                    self.choose_game(ui);
                });
                return;
            }
            Some(State::Ready) => {
                if !std::mem::replace(&mut self.saved, true) {
                    remember(self.game.trim());
                }
            }
        }
        if self.langs.is_empty() {
            if let Some(Ok(serde_json::Value::Array(l))) = self.backend.as_ref().map(|b| b.json("/api/langs")) {
                self.langs = l.iter().filter_map(|v| Some((v["code"].as_str()?.to_string(), v["name"].as_str()?.to_string(), v["machine"].as_bool().unwrap_or(false)))).collect();
                self.langs.sort_by_key(|l| l.0 != "en");
            }
        }
        let mut lang = None;
        egui::Panel::top("tabs").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Browse, self.texts.t("Browse"));
                ui.selectable_value(&mut self.tab, Tab::Sound, self.texts.t("Sound"));
                ui.selectable_value(&mut self.tab, Tab::Map, self.texts.t("Map"));
                ui.selectable_value(&mut self.tab, Tab::World, self.texts.t("World"));
                ui.selectable_value(&mut self.tab, Tab::Changes, self.texts.t("Changes"));
                ui.selectable_value(&mut self.tab, Tab::Tools, self.texts.t("Tools"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let shown = self.langs.iter().find(|l| l.0 == self.lang).map_or(self.lang.clone(), |l| l.1.clone());
                    egui::ComboBox::from_id_salt("lang").selected_text(shown).show_ui(ui, |ui| {
                        for (code, name, machine) in &self.langs {
                            let label = if *machine { format!("{name} ({})", self.texts.t("machine-made")) } else { name.clone() };
                            if ui.selectable_label(*code == self.lang, label).clicked() {
                                lang = Some(code.clone());
                            }
                        }
                    });
                    ui.label(self.texts.t("Language"));
                });
            });
        });
        if let Some(code) = lang {
            self.set_lang(&code);
        }
        let b = self.backend.as_ref().unwrap();
        if self.names.is_none() {
            self.names = Some(b.json("/api/names").ok().and_then(|v| v["n"].as_u64()).unwrap_or(1));
        }
        // the first run: no name list yet. It is built in the background, and the download only when asked for
        if self.names == Some(0) {
            egui::Panel::top("names").show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if self.names_started {
                        ui.label(self.texts.t("The name list is being built (see Tools). Start the app again when it is done."));
                        return;
                    }
                    ui.label(self.texts.t("No name list yet, so entries show as hashes. Build it now (about 8 minutes, in the background)?"));
                    for (kind, label, tip) in [
                        ("names-build-offline", "Build it from the game's files", "Names found in the game's own files. Nothing is downloaded."),
                        ("names-build", "Build it and add ViceViewerVI's list", "Also downloads ViceViewerVI's public name list from GitHub, for more names."),
                    ] {
                        if ui.button(self.texts.t(label)).on_hover_text(self.texts.t(tip)).clicked() {
                            match b.post(&format!("/api/job?kind={kind}")) {
                                Ok(_) => self.names_started = true,
                                Err(e) => {
                                    ui.colored_label(egui::Color32::LIGHT_RED, e);
                                }
                            }
                        }
                    }
                });
            });
        }
        if let Some(p) = self.goto.take() {
            self.browse.select(b, p);
            self.tab = Tab::Browse;
        }
        egui::CentralPanel::default().show(ui, |ui| match self.tab {
            Tab::Browse => self.browse.ui(ui, b, &self.texts),
            Tab::Sound => self.sound.ui(ui, b, &self.texts),
            Tab::Map => self.map.ui(ui, b, &self.texts),
            Tab::Changes => self.changes.ui(ui, b, &self.texts, &mut self.goto),
            Tab::Tools => self.tools.ui(ui, b, &self.texts, &mut self.goto),
            Tab::World => self.world.ui(ui, b, &self.texts),
        });
    }
}

/// The app's settings file: app.json in the vicerpf data folder (%LOCALAPPDATA%\vicerpf, ~/.local/share/vicerpf).
fn settings() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("vicerpf").join("app.json"))
}

/// The game folder chosen last time, when it is still there.
fn remembered() -> Option<PathBuf> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(settings()?).ok()?).ok()?;
    Some(PathBuf::from(v["game"].as_str()?)).filter(|p| p.is_dir())
}

/// Keeps the game folder for the next start (a failure to write it only loses that).
fn remember(game: &str) {
    if let Some(p) = settings() {
        let _ = std::fs::create_dir_all(p.parent().unwrap());
        let _ = std::fs::write(p, serde_json::json!({ "game": game }).to_string());
    }
}

/// The window's icon, drawn: a pink V on a dark rounded square, 64 x 64.
fn icon() -> egui::IconData {
    const N: usize = 64;
    let mut rgba = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // the rounded square: inside unless in a corner beyond a radius of 12
            let (cx, cy) = (fx.clamp(12.0, 52.0), fy.clamp(12.0, 52.0));
            if (fx - cx).hypot(fy - cy) > 12.0 {
                continue;
            }
            // the V: two strokes from the top corners to the bottom middle, 7 px wide
            let stroke = |x0: f32, x1: f32| {
                let (ax, ay, bx, by) = (x0, 14.0, x1, 50.0);
                let t = (((fx - ax) * (bx - ax) + (fy - ay) * (by - ay)) / ((bx - ax).powi(2) + (by - ay).powi(2))).clamp(0.0, 1.0);
                (fx - (ax + t * (bx - ax))).hypot(fy - (ay + t * (by - ay))) < 3.5
            };
            let c = if stroke(16.0, 32.0) || stroke(48.0, 32.0) { [0xF0, 0x6E, 0xAA, 255] } else { [0x1E, 0x1E, 0x24, 255] };
            rgba[(y * N + x) * 4..(y * N + x) * 4 + 4].copy_from_slice(&c);
        }
    }
    egui::IconData { rgba, width: N as u32, height: N as u32 }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--week-one") {
        return weekone::run(args[1..].to_vec());
    }
    let game = args.first().map(PathBuf::from).or_else(|| std::env::var_os("VICERPF_GAME_DIR").map(PathBuf::from)).or_else(remembered);
    let mut opts = eframe::NativeOptions::default();
    opts.viewport = egui::ViewportBuilder::default().with_inner_size([1400.0, 900.0]).with_title("vicerpf").with_icon(icon());
    eframe::run_native("vicerpf-app", opts, Box::new(move |cc| Ok(Box::new(App::new(cc, game)))))
}
