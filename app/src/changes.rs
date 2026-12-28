//! Changes: the staged files, building and installing a mod from them, the installed mods (order, uninstall), the
//! mod loader, and the launcher whose mods folder they go to. As the old window's Changes panel (/api/staged, /api/unstage,
//! /api/build, /api/mods, /api/order, /api/uninstall, /api/loader, /api/launcher), plus Check, Live and Redeploy all (/api/job,
//! /api/jobs, /api/job-log, /api/job-stop). A change names the mods folder shown here (`root`), so the server refuses it when
//! the launcher was changed since.
//! Every call that can take a while runs on a worker thread and answers through a channel read each frame.

use crate::backend::{enc, Api, Backend};
use crate::Texts;
use eframe::egui;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

#[derive(Debug, PartialEq)]
struct ModInfo {
    name: String,
    version: String,
    author: String,
    description: String,
    build: String,
    files: usize,
}

#[derive(Debug, Default, PartialEq)]
struct ModsInfo {
    root: String,
    mods: Vec<ModInfo>,
    live: bool,
    /// an archive no installed mod uses is still there: the server's words for it and how to clear it
    leftover: Option<String>,
}

#[derive(Debug, Default, PartialEq)]
struct LoaderInfo {
    warning: Option<String>,
    beside: bool,
    root: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Choice {
    id: String,
    name: String,
    /// its mods folder; None where it is not known (VODKA before its folder was given)
    root: Option<String>,
    found: bool,
}

/// The launcher the mods go to. `root` is the folder shown even when nothing is chosen.
#[derive(Clone, Debug, Default, PartialEq)]
struct LauncherInfo {
    id: String,
    name: String,
    root: String,
    chosen: bool,
    /// set when vicerpf was started: not changed here
    fixed: bool,
    choices: Vec<Choice>,
}

/// A change of a mods folder: nothing of it is sent before a launcher is chosen.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    /// the build's address, without the folder
    Build(String),
    Live,
    /// the loader: downloaded or copied, or this file
    Loader(Option<PathBuf>),
    // these are about the mods in the list that was shown
    Redeploy,
    Uninstall(String),
    /// the mod, its new place, and how many there are
    Order(String, usize, usize),
}

impl Act {
    /// Whether it is about the mods in the list, so it is only meant for the folder that list is of.
    fn of_the_list(&self) -> bool {
        matches!(self, Act::Redeploy | Act::Uninstall(_) | Act::Order(..))
    }
}

/// A change that was clicked with no launcher chosen.
struct Waiting {
    act: Act,
    /// the folder the list was of
    listed: String,
    /// the folder that was picked for it
    picked: Option<String>,
}

fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// /api/staged: the staged files' names.
fn parse_staged(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(|f| f.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// /api/mods: the folder, the installed mods in load order, and whether `mod live` runs.
fn parse_mods(v: &Value) -> ModsInfo {
    let mods = v["mods"].as_array().map(|a| a.iter().map(|m| ModInfo { name: text(m, "name"), version: text(m, "version"), author: text(m, "author"), description: text(m, "description"), build: text(m, "build"), files: m["files"].as_u64().unwrap_or(0) as usize }).collect()).unwrap_or_default();
    ModsInfo { root: text(v, "root"), mods, live: v["live"].as_bool().unwrap_or(false), leftover: v["leftover"].as_str().map(String::from) }
}

/// What a change was told of (`notes` of its reply), each on a line of its own after `said`; whether there was nothing. A note on
/// one of the reply's `leftovers` is left out: the list of installed mods names that archive, and only while it is there.
fn with_notes(said: String, v: &Value) -> (String, bool) {
    let strings = |k: &str| v[k].as_array().into_iter().flatten().filter_map(Value::as_str);
    let listed = |n: &str| strings("leftovers").any(|p| n.strip_prefix(p).is_some_and(|r| r.starts_with(' ')));
    let notes: Vec<&str> = strings("notes").filter(|n| !listed(n)).collect();
    (std::iter::once(said.as_str()).chain(notes.iter().copied()).collect::<Vec<_>>().join("\n"), notes.is_empty())
}

/// /api/loader: why the loader is missing (None when it is there).
fn parse_loader(v: &Value) -> LoaderInfo {
    LoaderInfo { warning: v["warning"].as_str().map(String::from), beside: v["beside"].as_bool().unwrap_or(false), root: text(v, "root") }
}

/// /api/launcher: the launcher, and the ones to pick from.
fn parse_launcher(v: &Value) -> LauncherInfo {
    let choices = v["choices"].as_array().into_iter().flatten().map(|c| Choice { id: text(c, "id"), name: text(c, "name"), root: c["root"].as_str().map(String::from), found: c["found"].as_bool().unwrap_or(false) }).collect();
    LauncherInfo { id: text(v, "id"), name: text(v, "name"), root: text(v, "root"), chosen: v["chosen"].as_bool().unwrap_or(false), fixed: v["fixed"].as_bool().unwrap_or(false), choices }
}

/// The entry a staged file belongs to, as Browse names it: a text edit is `entry.xml`, a texture `entry/name.png`.
fn entry_of(staged: &str) -> String {
    let f = staged.trim_start_matches('/');
    let e = [".xml", ".json"].iter().find_map(|x| f.strip_suffix(x)).or_else(|| [".png", ".dds"].iter().find_map(|x| f.strip_suffix(x)).and_then(|s| s.rsplit_once('/').map(|p| p.0))).unwrap_or(f);
    format!("/{e}")
}

enum Msg {
    Staged(Vec<String>),
    /// this staged file was removed, and these are left
    Removed(String, Vec<String>),
    Mods(ModsInfo),
    Loader(LoaderInfo),
    Launcher(LauncherInfo),
    /// a launcher was picked here
    Picked(LauncherInfo),
    /// a line for the status row, and whether it is good news
    Note(String, bool),
    /// a job was started
    Job(usize, String),
    JobLog { id: usize, lines: Vec<String>, next: usize, running: bool, ended: Option<String> },
    /// the log of job `.0` could not be read: why
    NoLog(usize, String),
    /// a worker thread ended
    Done,
}

struct Job {
    id: usize,
    kind: String,
    log: Vec<String>,
    next: usize,
    running: bool,
    /// how it ended, in the server's words: "done", "stopped", "failed (exit 1)"
    ended: Option<String>,
    /// why the log could not be read the last time
    lost: Option<String>,
    polling: bool,
    last_poll: Instant,
}

/// The state shown for a job, and whether it failed.
fn job_state(j: &Job, t: &Texts) -> (String, bool) {
    if j.running {
        return (t.t("running").to_string(), false);
    }
    match j.ended.as_deref() {
        Some(e) if e.starts_with("failed") => {
            let code: String = e.chars().filter(|c| c.is_ascii_digit() || *c == '-').collect();
            (t.t("failed (exit {n})").replace("{n}", &code), true)
        }
        Some(e) if e.starts_with("stopped") => (t.t("stopped").to_string(), false),
        _ => (t.t("finished").to_string(), false),
    }
}

/// Asks for the log of job `id` from line `next` on.
fn job_log(api: &Api, id: usize, next: usize) -> Msg {
    match api.json(&format!("/api/job-log?id={id}&from={next}")) {
        Ok(r) => Msg::JobLog { id, lines: parse_staged(&r["lines"]), next: r["next"].as_u64().unwrap_or(next as u64) as usize, running: r["running"].as_bool().unwrap_or(false), ended: r["ended"].as_str().map(String::from) },
        Err(e) => Msg::NoLog(id, e),
    }
}

pub struct ChangesView {
    staged: Vec<String>,
    mods: ModsInfo,
    loader: LoaderInfo,
    name: String,
    version: String,
    author: String,
    description: String,
    note: Option<(String, bool)>,
    job: Option<Job>,
    busy: usize,
    /// the staged files removed here that Browse has not heard of
    removed: Vec<String>,
    /// None until it was read
    launcher: Option<LauncherInfo>,
    /// Change was clicked: the question shows although a launcher is chosen
    asking: bool,
    waiting: Option<Waiting>,
    /// the question has just come up: brought into view once
    show_question: bool,
    /// asks for a folder, with this title: the system's dialog, or a test's answer
    pick_folder: Box<dyn FnMut(&str) -> Option<PathBuf>>,
    last_ui: Option<Instant>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl Default for ChangesView {
    fn default() -> Self {
        let (tx, rx) = channel();
        ChangesView { staged: Vec::new(), mods: ModsInfo::default(), loader: LoaderInfo::default(), name: "my-mod".into(), version: String::new(), author: String::new(), description: String::new(), note: None, job: None, busy: 0, removed: Vec::new(), launcher: None, asking: false, waiting: None, show_question: false, pick_folder: Box::new(|title| rfd::FileDialog::new().set_title(title).pick_folder()), last_ui: None, tx, rx }
    }
}

fn get(api: &Api, path: &str, tx: &Sender<Msg>, f: impl FnOnce(Value) -> Msg) {
    match api.json(path) {
        Ok(v) => drop(tx.send(f(v))),
        Err(e) => drop(tx.send(Msg::Note(e, false))),
    }
}

/// Reads the staged files, the launcher, the installed mods and the loader again.
fn refresh(api: &Api, tx: &Sender<Msg>) {
    get(api, "/api/launcher", tx, |v| Msg::Launcher(parse_launcher(&v)));
    get(api, "/api/staged", tx, |v| Msg::Staged(parse_staged(&v)));
    get(api, "/api/mods", tx, |v| Msg::Mods(parse_mods(&v)));
    get(api, "/api/loader", tx, |v| Msg::Loader(parse_loader(&v)));
}

impl ChangesView {
    /// Runs `f` on a worker thread; the buttons stay off until every one has ended.
    fn work(&mut self, ctx: &egui::Context, b: &Backend, f: impl FnOnce(&Api, &Sender<Msg>) + Send + 'static) {
        let api = match b.api() {
            Ok(a) => a,
            Err(e) => {
                self.note = Some((e, false));
                return;
            }
        };
        self.busy += 1;
        let (tx, ctx) = (self.tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            f(&api, &tx);
            let _ = tx.send(Msg::Done);
            ctx.request_repaint();
        });
    }

    /// `root`: the mods folder shown, for a job that changes it.
    fn start_job(&mut self, ctx: &egui::Context, b: &Backend, kind: &'static str, root: Option<&str>) {
        let q = format!("/api/job?kind={kind}{}", root.map(|r| format!("&root={}", enc(r))).unwrap_or_default());
        self.work(ctx, b, move |api, tx| match api.post(&q, &[]) {
            Ok(r) => {
                if let Some(id) = r["id"].as_u64() {
                    let _ = tx.send(Msg::Job(id as usize, kind.to_string()));
                }
                std::thread::sleep(Duration::from_millis(500));
                refresh(api, tx);
            }
            Err(e) => {
                let _ = tx.send(Msg::Note(e, false));
                // the launcher may have been changed somewhere else
                refresh(api, tx);
            }
        });
    }

    /// Does `act` in the mods folder shown, or asks for the launcher first and goes on after the pick.
    fn go(&mut self, ctx: &egui::Context, b: &Backend, t: &Texts, act: Act) {
        match &self.launcher {
            None => {
                self.note = Some((t.t("The launcher could not be read, so nothing was done.").to_string(), false));
                self.work(ctx, b, refresh);
            }
            Some(l) if !l.chosen => {
                self.waiting = Some(Waiting { act, listed: self.mods.root.clone(), picked: None });
                self.show_question = true;
            }
            Some(l) => {
                let root = match &act {
                    Act::Loader(_) => &self.loader.root,
                    a if a.of_the_list() => &self.mods.root,
                    _ => &l.root,
                };
                let root = root.clone();
                self.run(ctx, b, t, act, &root);
            }
        }
    }

    /// Sends `act` for the mods folder `root`.
    fn run(&mut self, ctx: &egui::Context, b: &Backend, t: &Texts, act: Act, root: &str) {
        let at = format!("root={}", enc(root));
        match act {
            Act::Live => self.start_job(ctx, b, "live", Some(root)),
            Act::Redeploy => self.start_job(ctx, b, "redeploy", Some(root)),
            Act::Build(q) => {
                let loader_text = t.t("The game opens it only with the mod loader (vicerpf_mods.dll), which is not in that folder yet: copy it there; then start the game as usual.").to_string();
                let ok_text = t.t("Installed").to_string();
                self.work(ctx, b, move |api, tx| {
                    match api.post(&format!("{q}&{at}"), &[]) {
                        Ok(r) => {
                            let warn = if r["warning"].is_null() { String::new() } else { format!(" {loader_text}") };
                            let _ = tx.send(Msg::Note(format!("{ok_text} {} - {}.{warn}", text(&r, "installed"), text(&r, "mods")), warn.is_empty()));
                        }
                        Err(e) => drop(tx.send(Msg::Note(e, false))),
                    }
                    refresh(api, tx);
                });
            }
            Act::Uninstall(_) | Act::Order(..) => {
                let (done, bad) = (if matches!(act, Act::Uninstall(_)) { t.t("Uninstalled") } else { t.t("is now") }.to_string(), t.t("Not done:").to_string());
                self.work(ctx, b, move |api, tx| {
                    let (q, said) = match &act {
                        Act::Order(name, to, n) => (format!("/api/order?name={}&to={to}&{at}", enc(name)), format!("{name} {done} {to} / {n}.")),
                        Act::Uninstall(name) => (format!("/api/uninstall?name={}&{at}", enc(name)), format!("{done} {name}.")),
                        _ => return,
                    };
                    let note = match api.post(&q, &[]) {
                        Ok(v) => {
                            let (said, ok) = with_notes(said, &v);
                            Msg::Note(said, ok)
                        }
                        Err(e) => Msg::Note(format!("{bad} {e}"), false),
                    };
                    let _ = tx.send(note);
                    refresh(api, tx);
                });
            }
            Act::Loader(file) => {
                let (failed, copied) = (t.t("Copy failed:").to_string(), t.t("Mod loader copied.").to_string());
                self.work(ctx, b, move |api, tx| {
                    let bytes = match &file {
                        Some(p) => match std::fs::read(p) {
                            Ok(d) => d,
                            Err(e) => return drop(tx.send(Msg::Note(format!("{failed} {e}"), false))),
                        },
                        None => Vec::new(),
                    };
                    match api.post(&format!("/api/loader?{at}"), &bytes) {
                        Ok(_) => drop(tx.send(Msg::Note(copied, true))),
                        Err(e) => drop(tx.send(Msg::Note(format!("{failed} {e}"), false))),
                    }
                    refresh(api, tx);
                });
            }
        }
    }

    /// Picks the launcher `c`. VODKA is wherever it was unpacked: its folder is asked for, and again when it is picked again.
    fn pick(&mut self, ctx: &egui::Context, b: &Backend, t: &Texts, c: &Choice) {
        let mut q = format!("/api/launcher?id={}", enc(&c.id));
        if c.id == "vodka" && (c.root.is_none() || self.launcher.as_ref().is_some_and(|l| l.id == "vodka")) {
            let folder = (self.pick_folder)(t.t("Choose the folder VODKA is in (the one with vodka.exe)"));
            let Some(folder) = folder else { return };
            q += &format!("&folder={}", enc(&folder.to_string_lossy()));
        }
        let (into, unsaved, bad) = (t.t("Mods go into {folder}.").to_string(), t.t("It could not be saved, so vicerpf asks again next time: {why}").to_string(), t.t("Not changed:").to_string());
        self.work(ctx, b, move |api, tx| {
            match api.post(&q, &[]) {
                Ok(v) => {
                    let l = parse_launcher(&v);
                    let why = v["unsaved"].as_str().map(|w| format!(" {}", unsaved.replace("{why}", w)));
                    let _ = tx.send(Msg::Note(format!("{}{}", into.replace("{folder}", &l.root), why.as_deref().unwrap_or("")), why.is_none()));
                    let _ = tx.send(Msg::Picked(l));
                }
                Err(e) => drop(tx.send(Msg::Note(format!("{bad} {e}"), false))),
            }
            refresh(api, tx);
        });
    }

    /// Another tab is shown: the question is over, and what waited for it is not done later.
    pub fn left(&mut self) {
        (self.asking, self.waiting) = (false, None);
    }

    fn drain(&mut self) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Staged(s) => self.staged = s,
                Msg::Removed(f, left) => {
                    self.staged = left;
                    self.removed.push(f);
                }
                Msg::Mods(m) => self.mods = m,
                Msg::Loader(l) => self.loader = l,
                Msg::Launcher(l) => self.launcher = Some(l),
                Msg::Picked(l) => {
                    // a mod of the list that was shown is not looked for in another folder
                    self.waiting = self.waiting.take().filter(|w| !w.act.of_the_list() || w.listed == l.root).map(|w| Waiting { picked: Some(l.root.clone()), ..w });
                    self.asking = false;
                    self.launcher = Some(l);
                }
                Msg::Note(n, ok) => self.note = Some((n, ok)),
                Msg::Job(id, kind) => self.job = Some(Job { id, kind, log: Vec::new(), next: 0, running: true, ended: None, lost: None, polling: false, last_poll: Instant::now() - Duration::from_secs(5) }),
                Msg::NoLog(id, why) => {
                    // asked again a second later: the job goes on without us
                    if let Some(j) = self.job.as_mut().filter(|j| j.id == id) {
                        j.polling = false;
                        j.lost = Some(why);
                    }
                }
                Msg::JobLog { id, lines, next, running, ended } => {
                    if let Some(j) = self.job.as_mut().filter(|j| j.id == id) {
                        j.log.extend(lines);
                        j.next = next;
                        j.polling = false;
                        j.running = running;
                        j.ended = ended;
                        j.lost = None;
                        if j.log.len() > 2000 {
                            j.log.drain(..j.log.len() - 2000);
                        }
                    }
                }
                Msg::Done => self.busy = self.busy.saturating_sub(1),
            }
        }
    }

    /// The staged files removed since the last call, and what is staged now: Browse may have one of their entries open.
    pub fn removed(&mut self) -> (Vec<String>, &[String]) {
        self.drain();
        (std::mem::take(&mut self.removed), &self.staged)
    }

    /// `goto`: set it to an entry's path to show that entry in Browse.
    pub fn ui(&mut self, ui: &mut egui::Ui, b: &Backend, t: &Texts, goto: &mut Option<String>) {
        let ctx = ui.ctx().clone();
        self.drain();
        // shown again after another tab: what was staged there is read again
        let away = self.last_ui.is_none_or(|l| l.elapsed() > Duration::from_millis(700));
        self.last_ui = Some(Instant::now());
        if away {
            self.work(&ctx, b, refresh);
        }
        // picked, and everything here read again: on with what waited for it
        if self.busy == 0 {
            if let Some(Waiting { act, picked: Some(root), .. }) = self.waiting.take_if(|w| w.picked.is_some()) {
                self.run(&ctx, b, t, act, &root);
            }
        }
        // the running job's log, once a second
        let poll = self.job.as_mut().filter(|j| j.running && !j.polling && j.last_poll.elapsed() >= Duration::from_secs(1)).map(|j| {
            j.polling = true;
            j.last_poll = Instant::now();
            (j.id, j.next)
        });
        if let Some((id, next)) = poll {
            let (tx, c) = (self.tx.clone(), ctx.clone());
            match b.api() {
                Ok(api) => drop(std::thread::spawn(move || {
                    let m = job_log(&api, id, next);
                    let ended = matches!(m, Msg::JobLog { running: false, .. });
                    let _ = tx.send(m);
                    if ended {
                        refresh(&api, &tx);
                    }
                    c.request_repaint();
                })),
                Err(e) => drop(tx.send(Msg::NoLog(id, e))),
            }
        }
        if self.job.as_ref().is_some_and(|j| j.running) || self.busy > 0 {
            ctx.request_repaint_after(Duration::from_millis(500));
        }

        let idle = self.busy == 0;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.heading(t.t("Staged changes"));
            ui.label(t.t("They become a mod, installed for the mod loader in your mods folder."));
            if let Some((n, ok)) = &self.note {
                let c = if *ok { egui::Color32::from_rgb(90, 190, 110) } else { egui::Color32::from_rgb(230, 100, 90) };
                ui.colored_label(c, n);
            }
            self.launcher_ui(ui, &ctx, b, t);
            self.loader_ui(ui, &ctx, b, t);
            ui.separator();

            let mut unstage = None;
            for f in &self.staged {
                ui.horizontal(|ui| {
                    if ui.add_enabled(idle, egui::Button::new("✕")).on_hover_text(t.t("Remove")).clicked() {
                        unstage = Some(f.clone());
                    }
                    if ui.link(f).on_hover_text(t.t("Show this entry in Browse")).clicked() {
                        *goto = Some(entry_of(f));
                    }
                });
            }
            if self.staged.is_empty() {
                ui.weak(t.t("None yet: drop files on entries, textures or sounds, or edit a text table."));
            }
            if let Some(f) = unstage {
                self.work(&ctx, b, move |api, tx| match api.post(&format!("/api/unstage?f={}", enc(&f)), &[]) {
                    Ok(v) => drop(tx.send(Msg::Removed(f, parse_staged(&v)))),
                    Err(e) => drop(tx.send(Msg::Note(e, false))),
                });
            }

            ui.add_space(6.0);
            egui::Grid::new("fields").num_columns(2).show(ui, |ui| {
                for (label, hint, val) in [("Mod name", "A plain folder name", &mut self.name), ("Version", "1.0", &mut self.version), ("Author", "", &mut self.author), ("Description", "", &mut self.description)] {
                    ui.label(t.t(label));
                    ui.add(egui::TextEdit::singleline(val).hint_text(t.t(hint)).desired_width(320.0));
                    ui.end_row();
                }
            });
            ui.horizontal(|ui| {
                if ui.add_enabled(idle, egui::Button::new(t.t("Check"))).on_hover_text(t.t("Read every staged file as mod check does, without building")).clicked() {
                    self.start_job(&ctx, b, "mod-check", None);
                }
                let build = ui.add_enabled(idle && !self.staged.is_empty(), egui::Button::new(if idle { t.t("Build and install") } else { t.t("Working…") }));
                if build.clicked() {
                    let q = format!("/api/build?name={}&version={}&author={}&description={}", enc(self.name.trim()), enc(self.version.trim()), enc(self.author.trim()), enc(self.description.trim()));
                    self.go(&ctx, b, t, Act::Build(q));
                }
                let live_label = if self.mods.live { t.t("Live: on") } else { t.t("Live: off") };
                if ui.add_enabled(idle, egui::Button::new(live_label)).on_hover_text(t.t("Keep the staged files in step with the running game: an edit that keeps an entry's size is written into the rebuilt archives at once (mod live)")).clicked() {
                    if self.mods.live {
                        self.note = Some((t.t("Live stopping: the installed mods get their own archives back.").to_string(), true));
                        self.work(&ctx, b, |api, tx| {
                            if let Ok(jobs) = api.json("/api/jobs") {
                                if let Some(id) = jobs.as_array().and_then(|a| a.iter().find(|j| j["kind"] == "live" && j["running"] == true)).and_then(|j| j["id"].as_u64()) {
                                    if let Err(e) = api.post(&format!("/api/job-stop?id={id}"), &[]) {
                                        let _ = tx.send(Msg::Note(e, false));
                                    }
                                }
                            }
                            std::thread::sleep(Duration::from_millis(1500));
                            refresh(api, tx);
                        });
                    } else {
                        self.go(&ctx, b, t, Act::Live);
                    }
                }
            });

            ui.separator();
            ui.heading(t.t("Installed mods"));
            // no folder is the player's before the pick: only named when mods are in it already
            if !self.mods.mods.is_empty() || self.launcher.as_ref().is_some_and(|l| l.chosen) {
                ui.weak(format!("{} {}", t.t("In"), self.mods.root));
            }
            let n = self.mods.mods.len();
            let mut act = None;
            for (i, m) in self.mods.mods.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.add_enabled(idle && i > 0, egui::Button::new("↑")).on_hover_text(t.t("Earlier in the load order (a later mod wins where two change the same thing)")).clicked() {
                        act = Some(Act::Order(m.name.clone(), i, n));
                    }
                    if ui.add_enabled(idle && i + 1 < n, egui::Button::new("↓")).on_hover_text(t.t("Later in the load order")).clicked() {
                        act = Some(Act::Order(m.name.clone(), i + 2, n));
                    }
                    let by = if m.author.is_empty() { String::new() } else { format!(" {} {}", t.t("by"), m.author) };
                    let files = if m.files == 1 { t.t("file") } else { t.t("files") };
                    let build = if m.build.is_empty() { "?" } else { &m.build };
                    ui.label(format!("{} {}{by} · {} {files} · {} {build}", m.name, m.version, m.files, t.t("game"))).on_hover_text(&m.description);
                    if ui.add_enabled(idle, egui::Button::new(t.t("Uninstall"))).on_hover_text(t.t("Remove this mod and rebuild the others")).clicked() {
                        act = Some(Act::Uninstall(m.name.clone()));
                    }
                });
            }
            if self.mods.mods.is_empty() {
                ui.weak(t.t("None installed."));
            }
            if let Some(l) = &self.mods.leftover {
                ui.colored_label(egui::Color32::from_rgb(230, 180, 70), l);
            }
            if let Some(act) = act {
                self.go(&ctx, b, t, act);
            }
            ui.add_space(4.0);
            if ui.add_enabled(idle && (!self.mods.mods.is_empty() || self.mods.leftover.is_some()), egui::Button::new(t.t("Redeploy all"))).on_hover_text(t.t("Rebuild every installed mod's archives from the game as it is now (after a game update)")).clicked() {
                self.go(&ctx, b, t, Act::Redeploy);
            }

            if let Some(j) = &self.job {
                ui.separator();
                let red = egui::Color32::from_rgb(230, 100, 90);
                let (state, failed) = job_state(j, t);
                let line = egui::RichText::new(format!("{}: {state}", j.kind));
                ui.label(if failed { line.color(red) } else { line });
                if let Some(why) = &j.lost {
                    ui.colored_label(red, why);
                }
                egui::ScrollArea::vertical().id_salt("joblog").max_height(240.0).stick_to_bottom(true).show(ui, |ui| {
                    ui.add(egui::Label::new(egui::RichText::new(j.log.join("\n")).monospace()).wrap());
                });
            }
        });
    }

    /// The launcher the mods go to with a way to change it, or the question which one it is.
    fn launcher_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, b: &Backend, t: &Texts) {
        let Some(l) = self.launcher.clone() else { return };
        let idle = self.busy == 0;
        if l.chosen && !self.asking && self.waiting.is_none() {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} {}", t.t("Launcher:"), l.name).trim_end());
                ui.weak(&l.root);
                if !l.fixed && ui.add_enabled(idle, egui::Button::new(t.t("Change"))).on_hover_text(t.t("Pick another launcher")).clicked() {
                    self.asking = true;
                }
            });
            return;
        }
        let mut picked = None;
        let r = ui.group(|ui| {
            ui.strong(t.t("Which launcher do you play with?"));
            ui.weak(t.t("Your mods go into its mods folder. You can change it here later."));
            ui.horizontal_wrapped(|ui| {
                for c in &l.choices {
                    let hint = match &c.root {
                        Some(r) if c.found => r.clone(),
                        _ if c.id == "vodka" => t.t("It asks for the folder with vodka.exe").to_string(),
                        Some(r) => t.t("Not found in {folder}").replace("{folder}", r.strip_suffix("mods").unwrap_or(r).trim_end_matches(['/', '\\'])),
                        None => t.t("Not found").to_string(),
                    };
                    let name = if c.found { format!("{} {}", c.name, t.t("(found)")) } else { c.name.clone() };
                    if ui.add_enabled(idle, egui::Button::new(name)).on_hover_text(hint).clicked() {
                        picked = Some(c.clone());
                    }
                }
                if (l.chosen || self.waiting.is_some()) && ui.add_enabled(idle, egui::Button::new(t.t("Cancel"))).clicked() {
                    self.left();
                }
            });
        });
        if std::mem::take(&mut self.show_question) {
            r.response.scroll_to_me(Some(egui::Align::Center));
        }
        if let Some(c) = picked {
            self.pick(ctx, b, t, &c);
        }
    }

    /// The loader's warning, with the way to fix it.
    fn loader_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, b: &Backend, t: &Texts) {
        // with no launcher chosen it would name a folder the person may not play from
        if !self.launcher.as_ref().is_some_and(|l| l.chosen) {
            return;
        }
        let Some(w) = self.loader.warning.clone() else { return };
        let beside = self.loader.beside;
        let msg = if beside { w } else { t.t("The mod loader (vicerpf_mods.dll) is not in {folder}: without it the game does not use your mods. Download gets the release vicerpf names from github.com/0x000NULL/vicerpf-modloader and checks its SHA-256, or choose a loader file you have.").replace("{folder}", &self.loader.root) };
        ui.colored_label(egui::Color32::from_rgb(230, 180, 70), format!("{} {msg}", t.t("Warning:")));
        let idle = self.busy == 0;
        ui.horizontal(|ui| {
            if beside {
                if ui.add_enabled(idle, egui::Button::new(t.t("Copy the mod loader here"))).clicked() {
                    self.go(ctx, b, t, Act::Loader(None));
                }
            } else {
                if ui.add_enabled(idle, egui::Button::new(t.t("Download the mod loader"))).clicked() {
                    self.go(ctx, b, t, Act::Loader(None));
                }
                if ui.add_enabled(idle, egui::Button::new(t.t("Choose vicerpf_mods.dll…"))).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("dll", &["dll"]).pick_file() {
                        self.go(ctx, b, t, Act::Loader(Some(p)));
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_mods_and_staged_replies_are_read() {
        let m = parse_mods(&json!({ "root": "R", "live": true, "mods": [{ "name": "a", "version": "1.0", "author": null, "description": "d", "build": "1.0.2.1", "files": 3 }] }));
        assert_eq!(m, ModsInfo { root: "R".into(), live: true, leftover: None, mods: vec![ModInfo { name: "a".into(), version: "1.0".into(), author: "".into(), description: "d".into(), build: "1.0.2.1".into(), files: 3 }] });
        assert_eq!(parse_mods(&json!({ "mods": [], "leftover": "a.rpf is left" })).leftover.as_deref(), Some("a.rpf is left"));
        assert_eq!(with_notes("Uninstalled a.".into(), &json!({ "notes": [] })), ("Uninstalled a.".into(), true));
        assert_eq!(with_notes("Uninstalled a.".into(), &json!({ "notes": ["one", "two"] })), ("Uninstalled a.\none\ntwo".into(), false));
        let open = json!({ "notes": ["R/a.rpf could not be removed", "R/c.rpf was left alone"], "leftovers": ["R/a.rpf"] });
        assert_eq!(with_notes("Uninstalled a.".into(), &open), ("Uninstalled a.\nR/c.rpf was left alone".into(), false));
        assert_eq!(parse_staged(&json!(["x/y.xml", "z"])), ["x/y.xml", "z"]);
        assert!(parse_staged(&json!(null)).is_empty());
        let l = parse_loader(&json!({ "warning": "missing", "beside": false, "root": "R" }));
        assert_eq!((l.warning.as_deref(), l.beside), (Some("missing"), false));
        assert_eq!(parse_loader(&json!({ "warning": null, "beside": true, "root": "R" })).warning, None);
    }

    /// A failed job says so, and one failed request for its log is not the end: it is asked for again.
    #[test]
    fn a_job_shows_how_it_ended() {
        let (mut v, t) = (ChangesView::default(), Texts::default());
        let log = |id, running, ended: Option<&str>| Msg::JobLog { id, lines: vec!["a line".into()], next: 1, running, ended: ended.map(String::from) };
        v.tx.send(Msg::Job(3, "redeploy".into())).unwrap();
        v.drain();
        v.job.as_mut().unwrap().polling = true;
        v.tx.send(Msg::NoLog(3, "no answer".into())).unwrap();
        v.drain();
        let j = v.job.as_ref().unwrap();
        assert_eq!((j.running, j.polling, j.lost.as_deref()), (true, false, Some("no answer")));
        // the log of an older job is not this one's
        v.tx.send(log(2, false, Some("done"))).unwrap();
        v.drain();
        assert!(v.job.as_ref().unwrap().running && v.job.as_ref().unwrap().log.is_empty());
        for (ended, want) in [(Some("failed (exit 1)"), ("failed (exit 1)", true)), (Some("failed (exit -1073741510)"), ("failed (exit -1073741510)", true)), (Some("stopped (cleanly)"), ("stopped", false)), (Some("stopped"), ("stopped", false)), (Some("done"), ("finished", false)), (None, ("finished", false))] {
            v.tx.send(log(3, false, ended)).unwrap();
            v.drain();
            let j = v.job.as_ref().unwrap();
            assert_eq!((job_state(j, &t), &j.lost), ((want.0.to_string(), want.1), &None));
        }
    }

    /// The texts drawn, and where.
    fn texts_of(s: &egui::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match s {
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.visual_bounding_rect())),
            egui::Shape::Vec(v) => v.iter().for_each(|s| texts_of(s, out)),
            _ => {}
        }
    }

    const VICTORY: &str = "C:/a \u{fc}/victory/mods";
    const LARP: &str = "C:/a \u{fc}/larp/mods";
    const ASKS: &str = "Which launcher do you play with?";

    /// What the test's server answers with.
    struct Fake {
        launcher: Value,
        /// why a change is refused, and the launcher from then on
        refuse: Option<(&'static str, Value)>,
        beside: bool,
        /// every POST, without the token
        posts: Vec<String>,
    }

    /// /api/launcher's answer for the launcher `id` with the mods folder `root`; no `id`: nothing chosen.
    fn launcher(id: Option<&str>, root: &str) -> Value {
        json!({ "id": id, "name": id, "root": root, "chosen": id.is_some(), "fixed": false, "choices": [
            { "id": "victory", "name": "victory", "root": VICTORY, "found": true }, { "id": "larp", "name": "larp", "root": LARP, "found": true },
            { "id": "darner", "name": "darner", "root": "C:/darner/mods", "found": false }, { "id": "vodka", "name": "vodka", "root": null, "found": false }] })
    }

    /// The tab with a server behind it, drawn with no window and clicked with egui's own events.
    struct Tab {
        view: ChangesView,
        texts: Texts,
        ctx: egui::Context,
        backend: Backend,
        fake: std::sync::Arc<std::sync::Mutex<Fake>>,
    }

    impl Tab {
        fn new(launcher_now: Value) -> Tab {
            use std::io::{BufRead, BufReader, Write};
            let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let backend = Backend::at(format!("http://{}", server.local_addr().unwrap()));
            let fake = std::sync::Arc::new(std::sync::Mutex::new(Fake { launcher: launcher_now, refuse: None, beside: true, posts: Vec::new() }));
            let state = fake.clone();
            std::thread::spawn(move || {
                for s in server.incoming() {
                    let mut s = s.unwrap();
                    let mut head = BufReader::new(&s).lines().map_while(Result::ok).take_while(|l| !l.is_empty());
                    let first = head.next().unwrap_or_default();
                    head.for_each(drop);
                    let mut f = state.lock().unwrap();
                    let path = first.split(' ').nth(1).unwrap_or_default().replace("&t=0", "").replace("?t=0", "");
                    let root = f.launcher["root"].clone();
                    let (mut code, mut body) = ("200 OK", json!({ "notes": [], "installed": "m", "mods": root }).to_string());
                    if first.starts_with("POST ") {
                        f.posts.push(path.clone());
                        if let Some((why, then)) = f.refuse.take() {
                            (code, body, f.launcher) = ("400 Bad Request", why.to_string(), then);
                        } else if let Some(q) = path.strip_prefix("/api/launcher?id=") {
                            f.launcher = match q {
                                "victory" => launcher(Some(q), VICTORY),
                                "larp" => launcher(Some(q), LARP),
                                _ => launcher(Some("vodka"), "C:/v/mods"),
                            };
                            body = f.launcher.to_string();
                        }
                    } else {
                        body = match path.as_str() {
                            "/api/launcher" => f.launcher.clone(),
                            "/api/staged" => json!(["a.rpf/b.bin"]),
                            "/api/mods" => json!({ "root": root, "live": false, "mods": [{ "name": "one", "files": 1 }, { "name": "two", "files": 1 }] }),
                            "/api/loader" => json!({ "warning": "no loader", "beside": f.beside, "root": root }),
                            _ => json!({}),
                        }
                        .to_string();
                    }
                    drop(f);
                    let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                }
            });
            let mut view = ChangesView::default();
            view.pick_folder = Box::new(|_| panic!("a folder was asked for"));
            let mut tab = Tab { view, texts: Texts::default(), ctx: egui::Context::default(), backend, fake };
            tab.settle();
            tab
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1400.0))), events, ..Default::default() };
            let mut o = self.ctx.run_ui(raw, |ui| self.view.ui(ui, &self.backend, &self.texts, &mut None));
            o.textures_delta.clear(); // nothing draws them here
            let mut now = Vec::new();
            o.shapes.iter().for_each(|s| texts_of(&s.shape, &mut now));
            now
        }

        /// Draws until every answer has come: what is shown then.
        fn settle(&mut self) -> Vec<String> {
            for _ in 0..1500 {
                self.frame(vec![]);
                if self.view.busy == 0 && self.view.launcher.is_some() {
                    self.frame(vec![]);
                    if self.view.busy == 0 {
                        return self.frame(vec![]).into_iter().map(|(t, _)| t).collect();
                    }
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!("the answers did not come");
        }

        /// Clicks the first `label` there is: what is shown when it is done.
        fn click(&mut self, label: &str) -> Vec<String> {
            self.settle();
            let shown = self.frame(vec![]);
            let at = shown.iter().find(|(t, _)| t == label).unwrap_or_else(|| panic!("{label:?} is not shown: {shown:?}")).1.center();
            let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            self.frame(vec![egui::Event::PointerMoved(at)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
            self.frame(vec![egui::Event::PointerGone]);
            self.settle()
        }

        fn posts(&self) -> Vec<String> {
            std::mem::take(&mut self.fake.lock().unwrap().posts)
        }
    }

    /// With no launcher chosen the tab asks, names no folder for the loader and sends no change. After the pick it goes on.
    #[test]
    fn a_change_waits_for_the_launcher() {
        let has = |shown: &[String], what: &str| shown.iter().any(|t| t.contains(what));
        // a good pick: which one and its folder, no question
        let mut tab = Tab::new(launcher(Some("larp"), LARP));
        let shown = tab.settle();
        assert!(has(&shown, "Launcher: larp") && shown.contains(&LARP.to_string()) && has(&shown, "no loader") && !has(&shown, ASKS), "{shown:?}");
        // none, or one whose folder is gone, which the server gives in the same words
        let mut tab = Tab::new(launcher(None, VICTORY));
        let shown = tab.settle();
        assert!(has(&shown, ASKS) && has(&shown, "larp (found)") && shown.contains(&"darner".to_string()), "{shown:?}");
        assert!(!has(&shown, "Launcher:") && !has(&shown, "no loader") && !shown.contains(&"Cancel".to_string()), "{shown:?}");
        for what in ["Build and install", "Live: off", "Redeploy all", "Uninstall", "\u{2193}"] {
            let shown = tab.click(what);
            assert!(has(&shown, ASKS) && shown.contains(&"Cancel".to_string()), "{what}: {shown:?}");
            assert_eq!(tab.posts(), [""; 0], "{what}");
        }
        // cancelled, or another tab shown: the pick that comes later does not do it
        tab.click("Cancel");
        tab.click("Build and install");
        tab.view.left();
        tab.click("larp (found)");
        assert_eq!(tab.posts(), ["/api/launcher?id=larp"]);
        let shown = tab.settle();
        assert!(has(&shown, "Launcher: larp") && has(&shown, &format!("Mods go into {LARP}.")) && !has(&shown, ASKS), "{shown:?}");
        // picked while it waits: it goes on, into the folder of that pick
        let mut tab = Tab::new(launcher(None, VICTORY));
        tab.click("Build and install");
        tab.click("larp (found)");
        assert_eq!(tab.posts(), ["/api/launcher?id=larp".to_string(), format!("/api/build?name=my-mod&version=&author=&description=&root={}", enc(LARP))]);
        // a mod of the list shown is only touched when the folder picked is the list's
        for (pick, folder, goes_on) in [("larp (found)", "larp", false), ("victory (found)", "victory", true)] {
            let mut tab = Tab::new(launcher(None, VICTORY));
            tab.click("Uninstall");
            tab.click(pick);
            let mut want = vec![format!("/api/launcher?id={folder}")];
            if goes_on {
                want.push(format!("/api/uninstall?name=one&root={}", enc(VICTORY)));
            }
            assert_eq!(tab.posts(), want);
        }
    }

    /// Each change names the folder that is shown, so the server can refuse it when the launcher was changed. Then the tab says so
    /// and shows what is there now: another folder, or the question when the picked one is gone.
    #[test]
    fn every_change_names_the_folder_shown() {
        let mut tab = Tab::new(launcher(Some("larp"), LARP));
        let root = format!("root={}", enc(LARP));
        for (what, sent) in [
            ("Build and install", "/api/build?name=my-mod&version=&author=&description=&"),
            ("Live: off", "/api/job?kind=live&"),
            ("Redeploy all", "/api/job?kind=redeploy&"),
            ("Uninstall", "/api/uninstall?name=one&"),
            ("\u{2193}", "/api/order?name=one&to=2&"),
            ("Copy the mod loader here", "/api/loader?"),
        ] {
            tab.click(what);
            assert_eq!(tab.posts(), [format!("{sent}{root}")], "{what}");
        }
        tab.fake.lock().unwrap().beside = false;
        tab.view.launcher = None;
        tab.view.last_ui = None;
        tab.click("Download the mod loader");
        assert_eq!(tab.posts(), [format!("/api/loader?{root}")]);
        const CHANGED: &str = "The launcher was changed, so nothing was done. Look at the list again.";
        for what in ["Build and install", "Live: off", "Uninstall", "Download the mod loader"] {
            for (then, shows) in [(launcher(Some("victory"), VICTORY), "Launcher: victory"), (launcher(None, VICTORY), ASKS)] {
                let mut tab = Tab::new(launcher(Some("larp"), LARP));
                tab.fake.lock().unwrap().beside = false;
                tab.view.last_ui = None;
                tab.settle();
                tab.fake.lock().unwrap().refuse = Some((CHANGED, then));
                let shown = tab.click(what);
                assert_eq!(tab.posts().len(), 1, "{what}");
                assert!(shown.iter().any(|t| t.contains(CHANGED)) && shown.iter().any(|t| t == shows), "{what}: {shown:?}");
            }
        }
    }

    /// VODKA's folder is asked for here. With none chosen nothing is sent, and what waits goes on waiting.
    #[test]
    fn vodka_with_no_folder_chosen_sends_nothing() {
        let mut tab = Tab::new(launcher(None, VICTORY));
        tab.click("Build and install");
        tab.view.pick_folder = Box::new(|_| None);
        let shown = tab.click("vodka");
        assert_eq!(tab.posts(), [""; 0]);
        assert!(shown.iter().any(|t| t == ASKS));
        tab.view.pick_folder = Box::new(|_| Some("C:/v \u{fc}".into()));
        tab.click("vodka");
        assert_eq!(tab.posts(), [format!("/api/launcher?id=vodka&folder={}", enc("C:/v \u{fc}")), format!("/api/build?name=my-mod&version=&author=&description=&root={}", enc("C:/v/mods"))]);
    }

    #[test]
    fn a_staged_file_names_the_entry_to_show() {
        assert_eq!(entry_of("a.rpf/b/c.xml"), "/a.rpf/b/c");
        assert_eq!(entry_of("a.rpf/tex.ytd/0.png"), "/a.rpf/tex.ytd");
        assert_eq!(entry_of("a.rpf/b.bin"), "/a.rpf/b.bin");
    }

    /// The whole way from the backend's answers to the tab, drawn with no window: a job shows as running,
    /// one answer is missed, and then it shows as failed.
    #[test]
    fn a_failed_job_shows_as_failed_in_the_tab() {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let b = Backend::at(format!("http://{}", server.local_addr().unwrap()));
        std::thread::spawn(move || {
            let mut asked = 0;
            for s in server.incoming() {
                let mut s = s.unwrap();
                let mut head = BufReader::new(&s).lines().map_while(Result::ok).take_while(|l| !l.is_empty());
                let path = head.next().unwrap_or_default();
                head.for_each(drop);
                let body = if path.contains("/api/job-log?id=7&") {
                    asked += 1;
                    if asked == 1 {
                        continue; // hangs up without an answer
                    }
                    json!({ "lines": ["it broke"], "next": 1, "running": false, "ended": "failed (exit 1)" })
                } else {
                    json!({})
                }
                .to_string();
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let (mut v, texts, ctx) = (ChangesView::default(), Texts::default(), egui::Context::default());
        v.tx.send(Msg::Job(7, "redeploy".into())).unwrap();
        let mut drawn = Vec::new();
        for _ in 0..150 {
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1400.0))), ..Default::default() };
            let mut o = ctx.run_ui(raw, |ui| v.ui(ui, &b, &texts, &mut None));
            o.textures_delta.clear(); // nothing draws them here
            let mut now = Vec::new();
            o.shapes.iter().for_each(|s| texts_of(&s.shape, &mut now));
            for t in now.into_iter().map(|(t, _)| t).filter(|t| t.starts_with("redeploy: ") || t == "it broke") {
                if !drawn.contains(&t) {
                    drawn.push(t);
                }
            }
            if drawn.len() == 3 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(drawn, ["redeploy: running", "redeploy: failed (exit 1)", "it broke"]);
    }
}
