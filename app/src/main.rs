//! vicerpf's native app (plan.md 4c), on egui. Its backend is `vicerpf gui <game> --serve` (backend.rs): the
//! window draws, vicerpf reads the package.
//!
//!     vicerpf-app [<game folder>]
//!     vicerpf-app --week-one <list.jsonl> [<pictures folder>] [--auto <report.txt>]
//!
//! The game folder is the argument, else VICERPF_GAME_DIR, else asked for in the window. For checks,
//! VICERPF_APP_TAB (browse, sound, map) picks the first tab and VICERPF_APP_SOUND opens a sound pack. Its texts come in
//! the languages vicerpf has (src/lang, and a user's own file in <data folder>\lang), by their English text.

mod backend;
mod browse;
mod changes;
mod map;
mod model;
mod sound;
mod tools;
mod weekone;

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
    /// an entry another tab asked Browse to show
    goto: Option<String>,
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
                _ => Tab::Browse,
            }, texts: Texts::default(), langs: Vec::new(), lang: "en".into(), browse: Default::default(), sound: Default::default(), map: Default::default(), changes: Default::default(), tools: Default::default(), goto: None };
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
            Some(State::Ready) => {}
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
        });
    }
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--week-one") {
        return weekone::run(args[1..].to_vec());
    }
    let game = args.first().map(PathBuf::from).or_else(|| std::env::var_os("VICERPF_GAME_DIR").map(PathBuf::from));
    let mut opts = eframe::NativeOptions::default();
    opts.viewport = egui::ViewportBuilder::default().with_inner_size([1400.0, 900.0]).with_title("vicerpf");
    eframe::run_native("vicerpf-app", opts, Box::new(move |cc| Ok(Box::new(App::new(cc, game)))))
}
