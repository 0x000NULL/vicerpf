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
    ModsInfo { root: text(v, "root"), mods, live: v["live"].as_bool().unwrap_or(false) }
}

/// /api/loader: why the loader is missing (None when it is there).
fn parse_loader(v: &Value) -> LoaderInfo {
    LoaderInfo { warning: v["warning"].as_str().map(String::from), beside: v["beside"].as_bool().unwrap_or(false), root: text(v, "root") }
}

/// /api/jobs: how job `id` ended ("done", "failed (exit 1)", "stopped"; gui.rs `running`). /api/job-log only says
/// that it did.
fn parse_ended(v: &Value, id: usize) -> String {
    v.as_array().into_iter().flatten().find(|j| j["id"].as_u64() == Some(id as u64)).map(|j| text(j, "ended")).unwrap_or_default()
}

/// The English text for a job's state, and whether it failed. `ended`: none while it runs.
fn job_state(ended: Option<&str>) -> (&'static str, bool) {
    match ended {
        None => ("running", false),
        Some(e) if e.starts_with("failed") => ("failed", true),
        Some(e) if e.starts_with("stopped") => ("stopped", false),
        // "done", or nothing known but that it ended
        Some(_) => ("finished", false),
    }
}

/// The entry a staged file belongs to, as Browse names it: a text edit is `entry.xml`, a texture `entry/name.png`.
fn entry_of(staged: &str) -> String {
    let f = staged.trim_start_matches('/');
    let e = [".xml", ".json"].iter().find_map(|x| f.strip_suffix(x)).or_else(|| [".png", ".dds"].iter().find_map(|x| f.strip_suffix(x)).and_then(|s| s.rsplit_once('/').map(|p| p.0))).unwrap_or(f);
    format!("/{e}")
}

enum Msg {
    Staged(Vec<String>),
    Mods(ModsInfo),
    Loader(LoaderInfo),
    /// a line for the status row, and whether it is good news
    Note(String, bool),
    /// a job was started
    Job(usize, String),
    /// job `id`'s new lines
    JobLog { id: usize, lines: Vec<String>, next: usize, ended: Option<String> },
    /// asking for job `id`'s state failed (why): it is asked again
    NoLog(usize, String),
    /// a worker thread ended
    Done,
}

struct Job {
    id: usize,
    kind: String,
    log: Vec<String>,
    next: usize,
    /// how it ended (none: it runs)
    ended: Option<String>,
    polling: bool,
    last_poll: Instant,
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
    /// Why the running job's last poll failed; a later poll that works clears it.
    poll_note: Option<String>,
    job: Option<Job>,
    busy: usize,
    last_ui: Option<Instant>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl Default for ChangesView {
    fn default() -> Self {
        let (tx, rx) = channel();
        ChangesView { staged: Vec::new(), mods: ModsInfo::default(), loader: LoaderInfo::default(), name: "my-mod".into(), version: String::new(), author: String::new(), description: String::new(), note: None, poll_note: None, job: None, busy: 0, last_ui: None, tx, rx }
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

/// Asks for the lines of job `id` from `next` on, and how it ended once it has. Whether it has.
fn poll(json: impl Fn(&str) -> Result<Value, String>, id: usize, next: usize, tx: &Sender<Msg>) -> bool {
    let r = match json(&format!("/api/job-log?id={id}&from={next}")) {
        Ok(r) => r,
        Err(e) => {
            let _ = tx.send(Msg::NoLog(id, e));
            return false;
        }
    };
    let ended = if r["running"].as_bool().unwrap_or(false) { Ok(None) } else { json("/api/jobs").map(|j| Some(parse_ended(&j, id))) };
    let (ended, why) = match ended {
        Ok(e) => (e, None),
        Err(e) => (None, Some(e)),
    };
    let done = ended.is_some();
    // the lines are kept when only how it ended could not be read
    let _ = tx.send(Msg::JobLog { id, lines: parse_staged(&r["lines"]), next: r["next"].as_u64().unwrap_or(next as u64) as usize, ended });
    if let Some(e) = why {
        let _ = tx.send(Msg::NoLog(id, e));
    }
    done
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
                Msg::Mods(m) => self.mods = m,
                Msg::Loader(l) => self.loader = l,
                Msg::Note(n, ok) => self.note = Some((n, ok)),
                Msg::Job(id, kind) => {
                    self.job = Some(Job { id, kind, log: Vec::new(), next: 0, ended: None, polling: false, last_poll: Instant::now() - Duration::from_secs(5) });
                    self.poll_note = None;
                }
                // an answer about an earlier job can come after the next one was started
                Msg::JobLog { id, lines, next, ended } => {
                    if let Some(j) = self.job.as_mut().filter(|j| j.id == id) {
                        j.log.extend(lines);
                        j.next = next;
                        j.polling = false;
                        j.ended = ended;
                        self.poll_note = None;
                        if j.log.len() > 2000 {
                            j.log.drain(..j.log.len() - 2000);
                        }
                    }
                }
                Msg::NoLog(id, why) => {
                    if let Some(j) = self.job.as_mut().filter(|j| j.id == id) {
                        j.polling = false;
                        self.poll_note = Some(why);
                    }
                }
                Msg::Done => self.busy = self.busy.saturating_sub(1),
            }
        }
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
        let ask = self.job.as_mut().filter(|j| j.ended.is_none() && !j.polling && j.last_poll.elapsed() >= Duration::from_secs(1)).map(|j| {
            j.polling = true;
            j.last_poll = Instant::now();
            (j.id, j.next)
        });
        if let (Some((id, next)), Ok(api)) = (ask, b.api()) {
            let (tx, c) = (self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                if poll(|p| api.json(p), id, next, &tx) {
                    refresh(&api, &tx);
                }
                c.request_repaint();
            });
        }
        if self.job.as_ref().is_some_and(|j| j.ended.is_none()) || self.busy > 0 {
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
            if let Some(n) = &self.poll_note {
                ui.colored_label(egui::Color32::from_rgb(230, 100, 90), n);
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
                    Ok(v) => drop(tx.send(Msg::Staged(parse_staged(&v)))),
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
            if let Some((uninstall, name, to)) = act {
                let (done, bad) = (if uninstall { t.t("Uninstalled") } else { t.t("is now") }.to_string(), t.t("Not done:").to_string());
                self.work(&ctx, b, move |api, tx| {
                    let q = if uninstall { format!("/api/uninstall?name={}", enc(&name)) } else { format!("/api/order?name={}&to={to}", enc(&name)) };
                    let note = match api.post(&q, &[]) {
                        Ok(_) if uninstall => Msg::Note(format!("{done} {name}."), true),
                        Ok(_) => Msg::Note(format!("{name} {done} {to} / {n}."), true),
                        Err(e) => Msg::Note(format!("{bad} {e}"), false),
                    };
                    let _ = tx.send(note);
                    refresh(api, tx);
                });
            }
            ui.add_space(4.0);
            if ui.add_enabled(idle && !self.mods.mods.is_empty(), egui::Button::new(t.t("Redeploy all"))).on_hover_text(t.t("Rebuild every installed mod's archives from the game as it is now (after a game update)")).clicked() {
                self.start_job(&ctx, b, "redeploy");
            }

            if let Some(j) = &self.job {
                ui.separator();
                let (state, failed) = job_state(j.ended.as_deref());
                let line = format!("{}: {}", j.kind, t.t(state));
                if failed {
                    ui.colored_label(ui.visuals().error_fg_color, line);
                } else {
                    ui.label(line);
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
        assert_eq!(m, ModsInfo { root: "R".into(), live: true, mods: vec![ModInfo { name: "a".into(), version: "1.0".into(), author: "".into(), description: "d".into(), build: "1.0.2.1".into(), files: 3 }] });
        assert_eq!(parse_staged(&json!(["x/y.xml", "z"])), ["x/y.xml", "z"]);
        assert!(parse_staged(&json!(null)).is_empty());
        let l = parse_loader(&json!({ "warning": "missing", "beside": false, "root": "R" }));
        assert_eq!((l.warning.as_deref(), l.beside), (Some("missing"), false));
        assert_eq!(parse_loader(&json!({ "warning": null, "beside": true, "root": "R" })).warning, None);
    }

    #[test]
    fn a_staged_file_names_the_entry_to_show() {
        assert_eq!(entry_of("a.rpf/b/c.xml"), "/a.rpf/b/c");
        assert_eq!(entry_of("a.rpf/tex.ytd/0.png"), "/a.rpf/tex.ytd");
        assert_eq!(entry_of("a.rpf/b.bin"), "/a.rpf/b.bin");
    }

    /// A job that failed says so, not "finished", in every language the window has.
    #[test]
    fn a_failed_job_says_that_it_failed() {
        let jobs = json!([{ "id": 0, "ended": "done" }, { "id": 1, "ended": "failed (exit 1)" }, { "id": 2, "ended": "stopped" }, { "id": 3, "ended": "stopped (cleanly)" }]);
        let state = |id| job_state(Some(&parse_ended(&jobs, id)));
        assert_eq!(job_state(None), ("running", false));
        assert_eq!([0, 1, 2, 3].map(state), [("finished", false), ("failed", true), ("stopped", false), ("stopped", false)]);
        // a job that is not listed, or a state this app does not know
        assert_eq!([state(9), job_state(Some("")), job_state(Some("over"))], [("finished", false); 3]);
        for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../src/lang")).unwrap() {
            let f = std::fs::read_to_string(f.unwrap().path()).unwrap();
            assert!(["running", "finished", "failed", "stopped"].iter().all(|k| f.contains(&format!("\"{k}\": \""))));
        }
    }

    fn job(v: &ChangesView) -> (usize, &[String], Option<&str>, bool) {
        let j = v.job.as_ref().unwrap();
        (j.id, &j.log, j.ended.as_deref(), j.polling)
    }

    /// The answer about a job that comes after the next one was started changes nothing of the new one.
    #[test]
    fn an_old_jobs_answer_does_not_land_on_the_new_job() {
        let mut v = ChangesView::default();
        for m in [
            Msg::Job(1, "check".into()),
            Msg::Job(2, "redeploy".into()),
            Msg::JobLog { id: 1, lines: vec!["old".into()], next: 7, ended: Some("failed (exit 1)".into()) },
            Msg::NoLog(1, "no answer".into()),
        ] {
            v.tx.send(m).unwrap();
        }
        v.drain();
        assert_eq!((job(&v), v.job.as_ref().unwrap().next), ((2, &[][..], None, false), 0));
        assert_eq!((&v.note, &v.poll_note), (&None, &None));
        v.tx.send(Msg::JobLog { id: 2, lines: vec!["new".into()], next: 1, ended: Some("done".into()) }).unwrap();
        v.drain();
        assert_eq!(job(&v), (2, &["new".to_string()][..], Some("done"), false));
    }

    /// A poll that fails says why and leaves the job to be asked about again; the lines that were read are
    /// kept when only the list of jobs could not be.
    #[test]
    fn a_job_is_asked_about_again_after_a_failed_poll() {
        let mut v = ChangesView::default();
        v.tx.send(Msg::Job(1, "live".into())).unwrap();
        v.drain();
        v.job.as_mut().unwrap().polling = true;
        assert!(!poll(|_| Err("no answer".into()), 1, 0, &v.tx));
        v.drain();
        assert_eq!((job(&v), v.poll_note.as_deref()), ((1, &[][..], None, false), Some("no answer")));
        v.job.as_mut().unwrap().polling = true;
        let log = |p: &str| if p == "/api/jobs" { Err("no list".to_string()) } else { Ok(json!({ "lines": ["a", "b"], "next": 2, "running": false })) };
        assert!(!poll(log, 1, 0, &v.tx));
        v.drain();
        assert_eq!((job(&v), v.poll_note.as_deref()), ((1, &["a".to_string(), "b".to_string()][..], None, false), Some("no list")));
        assert_eq!(v.job.as_ref().unwrap().next, 2);
    }

    /// The note about a failed poll goes when a later poll works or another job starts; a note about
    /// anything else stays.
    #[test]
    fn a_failed_polls_note_goes_when_a_later_poll_works() {
        let mut v = ChangesView::default();
        v.tx.send(Msg::Job(1, "live".into())).unwrap();
        v.tx.send(Msg::Note("no such mod".into(), false)).unwrap();
        let mut polled = |works: bool| {
            let answer = |_: &str| if works { Ok(json!({ "lines": [], "next": 0, "running": true })) } else { Err("no answer".to_string()) };
            assert!(!poll(answer, 1, 0, &v.tx));
            v.drain();
            assert_eq!(v.note, Some(("no such mod".into(), false)));
            v.poll_note.clone()
        };
        assert_eq!([polled(false), polled(true), polled(false)], [Some("no answer".to_string()), None, Some("no answer".into())]);
        v.tx.send(Msg::Job(2, "redeploy".into())).unwrap();
        v.drain();
        assert_eq!(v.poll_note, None);
    }

    /// The whole way from the backend's answers to the tab, drawn with no window: a job shows as running,
    /// one answer is missed, and then it shows as failed.
    #[test]
    fn a_failed_job_shows_as_failed_in_the_tab() {
        use std::io::{BufRead, BufReader, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let b = Backend::at(&format!("http://{}", server.local_addr().unwrap()));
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
                    json!({ "lines": ["it broke"], "next": 1, "running": false })
                } else if path.contains("/api/jobs?") {
                    json!([{ "id": 7, "ended": "failed (exit 1)" }])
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
        assert_eq!(drawn, ["redeploy: running", "redeploy: failed", "it broke"]);
    }
}
