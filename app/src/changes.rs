//! Changes: the staged files, building and installing a mod from them, the installed mods (order, uninstall), the
//! mod loader. As the old window's Changes panel (/api/staged, /api/unstage, /api/build, /api/mods, /api/order,
//! /api/uninstall, /api/loader), plus Check, Live and Redeploy all (/api/job, /api/jobs, /api/job-log, /api/job-stop).
//! Every call that can take a while runs on a worker thread and answers through a channel read each frame.

use crate::backend::{enc, Api, Backend};
use crate::Texts;
use eframe::egui;
use serde_json::Value;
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
    last_ui: Option<Instant>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl Default for ChangesView {
    fn default() -> Self {
        let (tx, rx) = channel();
        ChangesView { staged: Vec::new(), mods: ModsInfo::default(), loader: LoaderInfo::default(), name: "my-mod".into(), version: String::new(), author: String::new(), description: String::new(), note: None, job: None, busy: 0, removed: Vec::new(), last_ui: None, tx, rx }
    }
}

fn get(api: &Api, path: &str, tx: &Sender<Msg>, f: impl FnOnce(Value) -> Msg) {
    match api.json(path) {
        Ok(v) => drop(tx.send(f(v))),
        Err(e) => drop(tx.send(Msg::Note(e, false))),
    }
}

/// Reads the staged files, the installed mods and the loader again.
fn refresh(api: &Api, tx: &Sender<Msg>) {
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

    fn start_job(&mut self, ctx: &egui::Context, b: &Backend, kind: &'static str) {
        self.work(ctx, b, move |api, tx| match api.post(&format!("/api/job?kind={kind}"), &[]) {
            Ok(r) => {
                if let Some(id) = r["id"].as_u64() {
                    let _ = tx.send(Msg::Job(id as usize, kind.to_string()));
                }
                std::thread::sleep(Duration::from_millis(500));
                refresh(api, tx);
            }
            Err(e) => drop(tx.send(Msg::Note(e, false))),
        });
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
                    self.start_job(&ctx, b, "mod-check");
                }
                let build = ui.add_enabled(idle && !self.staged.is_empty(), egui::Button::new(if idle { t.t("Build and install") } else { t.t("Working…") }));
                if build.clicked() {
                    let q = format!("/api/build?name={}&version={}&author={}&description={}", enc(self.name.trim()), enc(self.version.trim()), enc(self.author.trim()), enc(self.description.trim()));
                    let loader_text = t.t("The game opens it only with the mod loader (vicerpf_mods.dll), which is not in that folder yet: copy it there; then start the game as usual.").to_string();
                    let ok_text = t.t("Installed").to_string();
                    self.work(&ctx, b, move |api, tx| {
                        match api.post(&q, &[]) {
                            Ok(r) => {
                                let warn = if r["warning"].is_null() { String::new() } else { format!(" {loader_text}") };
                                let _ = tx.send(Msg::Note(format!("{ok_text} {} - {}.{warn}", text(&r, "installed"), text(&r, "mods")), warn.is_empty()));
                            }
                            Err(e) => drop(tx.send(Msg::Note(e, false))),
                        }
                        refresh(api, tx);
                    });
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
                        self.start_job(&ctx, b, "live");
                    }
                }
            });

            ui.separator();
            ui.heading(t.t("Installed mods"));
            ui.weak(format!("{} {}", t.t("In"), self.mods.root));
            let n = self.mods.mods.len();
            let mut act: Option<(bool, String, usize)> = None; // (uninstall?, name, new place)
            for (i, m) in self.mods.mods.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.add_enabled(idle && i > 0, egui::Button::new("↑")).on_hover_text(t.t("Earlier in the load order (a later mod wins where two change the same thing)")).clicked() {
                        act = Some((false, m.name.clone(), i));
                    }
                    if ui.add_enabled(idle && i + 1 < n, egui::Button::new("↓")).on_hover_text(t.t("Later in the load order")).clicked() {
                        act = Some((false, m.name.clone(), i + 2));
                    }
                    let by = if m.author.is_empty() { String::new() } else { format!(" {} {}", t.t("by"), m.author) };
                    let files = if m.files == 1 { t.t("file") } else { t.t("files") };
                    let build = if m.build.is_empty() { "?" } else { &m.build };
                    ui.label(format!("{} {}{by} · {} {files} · {} {build}", m.name, m.version, m.files, t.t("game"))).on_hover_text(&m.description);
                    if ui.add_enabled(idle, egui::Button::new(t.t("Uninstall"))).on_hover_text(t.t("Remove this mod and rebuild the others")).clicked() {
                        act = Some((true, m.name.clone(), 0));
                    }
                });
            }
            if self.mods.mods.is_empty() {
                ui.weak(t.t("None installed."));
            }
            if let Some(l) = &self.mods.leftover {
                ui.colored_label(egui::Color32::from_rgb(230, 180, 70), l);
            }
            if let Some((uninstall, name, to)) = act {
                let (done, bad) = (if uninstall { t.t("Uninstalled") } else { t.t("is now") }.to_string(), t.t("Not done:").to_string());
                self.work(&ctx, b, move |api, tx| {
                    let q = if uninstall { format!("/api/uninstall?name={}", enc(&name)) } else { format!("/api/order?name={}&to={to}", enc(&name)) };
                    let note = match api.post(&q, &[]) {
                        Ok(v) => {
                            let (said, ok) = with_notes(if uninstall { format!("{done} {name}.") } else { format!("{name} {done} {to} / {n}.") }, &v);
                            Msg::Note(said, ok)
                        }
                        Err(e) => Msg::Note(format!("{bad} {e}"), false),
                    };
                    let _ = tx.send(note);
                    refresh(api, tx);
                });
            }
            ui.add_space(4.0);
            if ui.add_enabled(idle && (!self.mods.mods.is_empty() || self.mods.leftover.is_some()), egui::Button::new(t.t("Redeploy all"))).on_hover_text(t.t("Rebuild every installed mod's archives from the game as it is now (after a game update)")).clicked() {
                self.start_job(&ctx, b, "redeploy");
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

    /// The loader's warning, with the way to fix it.
    fn loader_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, b: &Backend, t: &Texts) {
        let Some(w) = self.loader.warning.clone() else { return };
        let beside = self.loader.beside;
        let msg = if beside { w } else { t.t("The mod loader (vicerpf_mods.dll) is not in {folder}: without it the game stops on a rebuilt archive. Download gets the release vicerpf names from github.com/0x000NULL/vicerpf-modloader and checks its SHA-256, or choose a loader file you have.").replace("{folder}", &self.loader.root) };
        ui.colored_label(egui::Color32::from_rgb(230, 180, 70), format!("{} {msg}", t.t("Warning:")));
        let idle = self.busy == 0;
        let failed = t.t("Copy failed:").to_string();
        let copied = t.t("Mod loader copied.").to_string();
        ui.horizontal(|ui| {
            let go = |this: &mut Self, body: Option<std::path::PathBuf>| {
                let (failed, copied) = (failed.clone(), copied.clone());
                this.work(ctx, b, move |api, tx| {
                    let bytes = match &body {
                        Some(p) => match std::fs::read(p) {
                            Ok(d) => d,
                            Err(e) => return drop(tx.send(Msg::Note(format!("{failed} {e}"), false))),
                        },
                        None => Vec::new(),
                    };
                    match api.post("/api/loader", &bytes) {
                        Ok(_) => drop(tx.send(Msg::Note(copied, true))),
                        Err(e) => drop(tx.send(Msg::Note(format!("{failed} {e}"), false))),
                    }
                    refresh(api, tx);
                });
            };
            if beside {
                if ui.add_enabled(idle, egui::Button::new(t.t("Copy the mod loader here"))).clicked() {
                    go(self, None);
                }
            } else {
                if ui.add_enabled(idle, egui::Button::new(t.t("Download the mod loader"))).clicked() {
                    go(self, None);
                }
                if ui.add_enabled(idle, egui::Button::new(t.t("Choose vicerpf_mods.dll…"))).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("dll", &["dll"]).pick_file() {
                        go(self, Some(p));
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
        fn texts_of(s: &egui::Shape, out: &mut Vec<String>) {
            match s {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts_of(s, out)),
                _ => {}
            }
        }
        let (mut v, texts, ctx) = (ChangesView::default(), Texts::default(), egui::Context::default());
        v.tx.send(Msg::Job(7, "redeploy".into())).unwrap();
        let mut drawn = Vec::new();
        for _ in 0..150 {
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1400.0))), ..Default::default() };
            let mut o = ctx.run_ui(raw, |ui| v.ui(ui, &b, &texts, &mut None));
            o.textures_delta.clear(); // nothing draws them here
            let mut now = Vec::new();
            o.shapes.iter().for_each(|s| texts_of(&s.shape, &mut now));
            for t in now.into_iter().filter(|t| t.starts_with("redeploy: ") || t == "it broke") {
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
