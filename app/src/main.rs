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
mod fonts;
mod map;
mod model;
mod sound;
mod tools;
mod weekone;
mod world;

use backend::{Backend, State};
use eframe::egui;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};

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
        fonts::set(&cc.egui_ctx, "en");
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

    fn set_lang(&mut self, ctx: &egui::Context, code: &str) {
        let Some(b) = &self.backend else { return };
        self.lang = code.to_string();
        fonts::set(ctx, code);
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
                drop(self.backend.take()); // the old server ends first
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
            self.set_lang(ui.ctx(), &code);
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
                    ui.label(self.texts.t("No name list yet, so entries show as hashes. Build it now (in the background)?"));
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
        // a zip is a mod wherever it is dropped, also on an entry: no other tab gets to see that drop
        if let Some(files) = dropped_zips(ui.ctx()) {
            self.changes.dropped(files);
            self.tab = Tab::Changes;
        }
        self.changes.install_next(ui.ctx(), b, &self.texts);
        if self.tab != Tab::Changes {
            self.changes.left();
        }
        let (gone, left) = self.changes.removed();
        for f in gone {
            self.browse.removed(b, &self.texts, &f, left);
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

/// The files dropped on the window when one of them is a zip: taken out of what the tabs are given.
fn dropped_zips(ctx: &egui::Context) -> Option<Vec<PathBuf>> {
    ctx.input_mut(|i| {
        let files: Vec<PathBuf> = i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect();
        // a folder can be called x.zip
        files.iter().any(|p| changes::is_zip(p) && !p.is_dir()).then(|| {
            i.raw.dropped_files.clear();
            files
        })
    })
}

/// The app's settings file: app.json in the vicerpf data folder (%LOCALAPPDATA%\vicerpf, ~/.local/share/vicerpf).
fn settings() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("vicerpf").join("app.json"))
}

/// Writes `bytes` as the file `p`: beside it first, then in its place. When that fails, a file that was at `p` is as it was.
pub(crate) fn put(p: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // a link stays one: the file it names is replaced
    let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if std::fs::metadata(&p).is_ok_and(|m| m.permissions().readonly()) {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    let mut tmp = p.as_os_str().to_owned();
    tmp.push(format!(".{}.partial", std::process::id()));
    let mut f = std::fs::File::create_new(&tmp)?;
    let done = f.write_all(bytes);
    drop(f);
    let done = done.and_then(|()| std::fs::rename(&tmp, &p));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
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

/// The window and taskbar icon, assets/icon-256.png (assets/src/icon.py makes it).
fn icon() -> egui::IconData {
    eframe::icon_data::from_png_bytes(include_bytes!("../../assets/icon-256.png")).expect("assets/icon-256.png is a PNG")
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

#[cfg(test)]
mod tests {
    #[test]
    fn a_saved_file_is_replaced_whole_and_a_read_only_one_stays() {
        let dir = std::env::temp_dir().join(format!("vicerpf-app-put-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.glb");
        super::put(&p, b"one").unwrap();
        super::put(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        let was = std::fs::metadata(&p).unwrap().permissions();
        let mut ro = was.clone();
        ro.set_readonly(true);
        std::fs::set_permissions(&p, ro).unwrap();
        assert!(super::put(&p, b"three").is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        std::fs::set_permissions(&p, was).unwrap();
        // nothing else is left beside it
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[derive(Debug)]
    struct File(std::path::PathBuf);

    impl eframe::egui::DroppedFile for File {
        fn path(&self) -> &std::path::Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            unreachable!()
        }
    }

    /// A drop with a zip in it goes to the installs and no tab sees it. Any other drop stays the tabs' own.
    #[test]
    fn a_dropped_zip_is_a_mod() {
        use eframe::egui;
        for (names, zip) in [(&["a.bin", "b.ZIP"][..], true), (&["a.bin", "zip"], false), (&[], false)] {
            let raw = egui::RawInput { dropped_files: names.iter().map(|n| std::sync::Arc::new(File(n.into())) as _).collect(), ..Default::default() };
            let mut got = None;
            let mut o = egui::Context::default().run_ui(raw, |ui| got = Some((super::dropped_zips(ui.ctx()), ui.input(|i| i.raw.dropped_files.len()))));
            o.textures_delta.clear(); // nothing draws them here
            let all: Vec<std::path::PathBuf> = names.iter().map(Into::into).collect();
            assert_eq!(got, Some(if zip { (Some(all), 0) } else { (None, names.len()) }));
        }
    }
}
