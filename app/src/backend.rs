//! The app's backend: `vicerpf gui <game> --serve`, started as a child process, and its local API (the one the
//! old WebView window calls). The child prints its address, then `token <t>`, which every /api/ call carries. It ends by
//! itself when its stdin closes, after the change it is making to the mods.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the app waits for a server it is done with, without the window's X (another game folder is opened). A longer change goes on
/// after that.
const CLOSE_WAIT: Duration = Duration::from_secs(3);

/// Where the backend is: starting (its last line of output), ready, or failed (why).
#[derive(Clone)]
pub enum State {
    Starting(String),
    Ready,
    Failed(String),
}

pub struct Backend {
    child: Option<Child>,
    wait: Duration,
    shared: Arc<Mutex<(State, Option<(String, String)>)>>,
}

/// vicerpf's program: VICERPF_BIN, else beside this app, else on the PATH.
fn program() -> PathBuf {
    if let Some(p) = std::env::var_os("VICERPF_BIN") {
        return PathBuf::from(p);
    }
    let name = if cfg!(windows) { "vicerpf.exe" } else { "vicerpf" };
    std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join(name))).filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(name))
}

/// The address and token in the backend's output lines, as far as they have come.
fn parse(line: &str, url: &mut Option<String>, token: &mut Option<String>) {
    if let Some(rest) = line.strip_prefix("vicerpf gui at ") {
        *url = rest.split_whitespace().next().map(|u| u.trim_end_matches('/').to_string());
    } else if let Some(t) = line.strip_prefix("token ") {
        *token = Some(t.trim().to_string());
    }
}

impl Backend {
    pub fn start(game: &Path) -> Backend {
        Backend::start_with(&program(), game, CLOSE_WAIT)
    }

    fn start_with(program: &Path, game: &Path, wait: Duration) -> Backend {
        let shared = Arc::new(Mutex::new((State::Starting("starting vicerpf".into()), None)));
        let mut cmd = Command::new(program);
        cmd.arg("gui").arg(game).args(["--serve", "--stop-on-stdin-close", "--ask-launcher"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        // for checks: a mods folder of its own, so building and installing touch no real one
        if let Some(m) = std::env::var_os("VICERPF_APP_MODS") {
            cmd.arg("--mods").arg(m);
        }
        // no console window of its own (CREATE_NO_WINDOW): what it says shows in the app
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
        let child = cmd.spawn();
        let mut child = match child {
            Ok(c) => c,
            Err(e) => {
                shared.lock().unwrap().0 = State::Failed(format!("{} could not be started: {e}", program.display()));
                return Backend { child: None, wait, shared };
            }
        };
        // what it says while it reads the archives shows in the window
        if let Some(err) = child.stderr.take() {
            let s = shared.clone();
            std::thread::spawn(move || {
                for l in BufReader::new(err).lines().map_while(Result::ok) {
                    let mut g = s.lock().unwrap();
                    match &g.0 {
                        State::Starting(_) => g.0 = State::Starting(l),
                        State::Failed(f) if !l.trim().is_empty() => g.0 = State::Failed(format!("{f}\n{l}")),
                        _ => {}
                    }
                }
            });
        }
        let out = child.stdout.take().unwrap();
        let s = shared.clone();
        std::thread::spawn(move || {
            let (mut url, mut token) = (None, None);
            let mut lines = BufReader::new(out).lines();
            for l in lines.by_ref().map_while(Result::ok) {
                parse(&l, &mut url, &mut token);
                if let (Some(u), Some(t)) = (&url, &token) {
                    *s.lock().unwrap() = (State::Ready, Some((u.clone(), t.clone())));
                    break;
                }
            }
            // the rest of its output is not needed, but must be read so it never blocks on a full pipe
            for _ in lines {}
            let mut g = s.lock().unwrap();
            if !matches!(g.0, State::Ready) {
                let why = match &g.0 {
                    State::Starting(l) => l.clone(),
                    _ => String::new(),
                };
                g.0 = State::Failed(format!("vicerpf stopped: {why}"));
            }
        });
        Backend { child: Some(child), wait, shared }
    }

    /// A server that still reads the archives and says `line`.
    #[cfg(test)]
    pub fn reading(line: &str) -> Backend {
        Backend { child: None, wait: CLOSE_WAIT, shared: Arc::new(Mutex::new((State::Starting(line.into()), None))) }
    }

    /// A test's own server at `url`.
    #[cfg(test)]
    pub fn at(url: String) -> Backend {
        Backend { child: None, wait: CLOSE_WAIT, shared: Arc::new(Mutex::new((State::Ready, Some((url, "0".into()))))) }
    }

    /// Closes the server's stdin: it takes no new change, finishes the one it is making to the mods, and ends. True once it has ended.
    /// The app does not wait for it after this.
    pub fn close(&mut self) -> bool {
        self.wait = Duration::ZERO;
        let Some(c) = &mut self.child else { return true };
        drop(c.stdin.take());
        !matches!(c.try_wait(), Ok(None))
    }

    pub fn state(&self) -> State {
        self.shared.lock().unwrap().0.clone()
    }

    /// A handle on the API that can be sent to a worker thread (so a slow call does not hold the window).
    pub fn api(&self) -> Result<Api, String> {
        let (url, token) = self.shared.lock().unwrap().1.clone().ok_or("vicerpf is not ready yet")?;
        Ok(Api { url, token })
    }

    /// GET `path` (with its query, `/api/...?...`): the body, or why not.
    pub fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        self.api()?.get(path)
    }

    /// POST `path` with no body (starting a job, `/api/job?kind=...`): the JSON reply, or why not.
    pub fn post(&self, path: &str) -> Result<serde_json::Value, String> {
        self.api()?.post(path, &[])
    }

    pub fn json(&self, path: &str) -> Result<serde_json::Value, String> {
        self.api()?.json(path)
    }
}

/// The backend's address and token: calls from any thread.
#[derive(Clone)]
pub struct Api {
    url: String,
    token: String,
}

/// What became of a mod's zip.
pub enum Sent {
    /// it is installed: the server's reply
    Installed(serde_json::Value),
    /// it is for another game version, in the server's words: installed only when it is sent again with `force=1`
    OtherVersion(String),
}

/// Calls go straight to the server on this PC, never through a proxy that the environment names.
fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().proxy(None).http_status_as_error(false).build().into()
}

impl Api {
    fn url(&self, path: &str) -> String {
        let sep = if path.contains('?') { '&' } else { '?' };
        format!("{}{path}{sep}t={}", self.url, self.token)
    }

    pub fn get(&self, path: &str) -> Result<Vec<u8>, String> {
        let r = agent().get(self.url(path)).call().map_err(|e| e.to_string())?;
        reply(r)
    }

    pub fn post(&self, path: &str, body: &[u8]) -> Result<serde_json::Value, String> {
        let r = agent().post(self.url(path)).send(body).map_err(|e| e.to_string())?;
        serde_json::from_slice(&reply(r)?).map_err(|e| e.to_string())
    }

    /// POST the file to `path` as it is read, however large it is.
    pub fn send(&self, path: &str, file: &std::fs::File) -> Result<Vec<u8>, String> {
        reply(agent().post(self.url(path)).send(file).map_err(|e| e.to_string())?)
    }

    /// POST a mod's zip to `path` as it is read, however large it is. The error is None when it could not be sent.
    pub fn install(&self, path: &str, zip: &std::fs::File) -> Result<Sent, Option<String>> {
        let r = agent().post(self.url(path)).send(zip).map_err(|_| None)?;
        let other = r.status() == ureq::http::StatusCode::CONFLICT;
        match reply(r) {
            Ok(body) => serde_json::from_slice(&body).map(Sent::Installed).map_err(|e| Some(e.to_string())),
            Err(why) if other => Ok(Sent::OtherVersion(serde_json::from_str::<serde_json::Value>(&why).ok().and_then(|v| Some(v["error"].as_str()?.to_string())).unwrap_or(why))),
            Err(why) => Err(Some(why)),
        }
    }

    pub fn json(&self, path: &str) -> Result<serde_json::Value, String> {
        serde_json::from_slice(&self.get(path)?).map_err(|e| e.to_string())
    }
}

/// A reply's body when it succeeded, else its text as the reason.
fn reply(mut r: ureq::http::Response<ureq::Body>) -> Result<Vec<u8>, String> {
    let ok = r.status().is_success();
    let mut body = Vec::new();
    r.body_mut().as_reader().read_to_end(&mut body).map_err(|e| e.to_string())?;
    if ok { Ok(body) } else { Err(String::from_utf8_lossy(&body).into_owned()) }
}

impl Drop for Backend {
    fn drop(&mut self) {
        let Some(mut c) = self.child.take() else { return };
        // the server finishes a running install and ends. It is never killed: that would leave the mods half changed
        drop(c.stdin.take());
        let end = Instant::now() + self.wait;
        while matches!(c.try_wait(), Ok(None)) {
            if Instant::now() >= end {
                std::thread::spawn(move || c.wait());
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A query value, percent-encoded.
pub fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~/".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn the_backend_s_address_and_token_are_read_from_its_output() {
        let (mut url, mut token) = (None, None);
        for l in ["reading the archives of G ...", "vicerpf gui at http://127.0.0.1:5123/ (staged changes in W)", "token 00ff", "Ctrl+C stops"] {
            parse(l, &mut url, &mut token);
        }
        assert_eq!((url.as_deref(), token.as_deref()), (Some("http://127.0.0.1:5123"), Some("00ff")));
        assert_eq!(enc("/a b/ü"), "/a%20b/%C3%BC");
    }

    /// The token goes to this PC's server only, whatever HTTP_PROXY says.
    #[test]
    fn no_proxy_is_used() {
        if std::env::var_os("HTTP_PROXY").is_some_and(|p| p == "http://127.0.0.1:9") {
            assert!(agent().config().proxy().is_none());
            return;
        }
        // this test again, in a program of its own that has a proxy set
        let own = Command::new(std::env::current_exe().unwrap()).args(["--exact", "backend::tests::no_proxy_is_used"]).env("HTTP_PROXY", "http://127.0.0.1:9").output().unwrap();
        assert!(own.status.success() && String::from_utf8_lossy(&own.stdout).contains("1 passed"), "{}", String::from_utf8_lossy(&own.stdout));
    }

    /// Closing the app closes the server's stdin and lets it finish: a short change before the app is gone, a long one after.
    #[test]
    fn closing_lets_the_server_finish() {
        let dir = std::env::temp_dir().join(format!("vicerpf-app-close-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // a server that waits for its stdin to close, then needs about a second more
        let (name, text) = if cfg!(windows) {
            ("server.bat", "@echo off\r\necho vicerpf gui at http://127.0.0.1:1/ (x)\r\necho token 00\r\nfindstr \"^^\" >nul\r\nping -n 2 127.0.0.1 >nul\r\necho %4 %5> \"%~2\\finished\"\r\n")
        } else {
            ("server.sh", "#!/bin/sh\necho 'vicerpf gui at http://127.0.0.1:1/ (x)'\necho token 00\ncat >/dev/null\nsleep 1\necho \"$4 $5\" > \"$2/finished\"\n")
        };
        let (server, finished) = (dir.join(name), dir.join("finished"));
        script(&server, text);
        for (wait, done) in [(Duration::from_secs(60), true), (Duration::from_millis(50), false)] {
            let _ = std::fs::remove_file(&finished);
            let b = Backend::start_with(&server, &dir, wait);
            let start = Instant::now();
            while !ready(&b) {
                assert!(start.elapsed() < Duration::from_secs(30), "the server did not start");
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(!finished.exists());
            drop(b);
            assert_eq!(finished.exists(), done);
            let start = Instant::now();
            while !std::fs::read_to_string(&finished).is_ok_and(|t| t.trim() == "--stop-on-stdin-close --ask-launcher") {
                assert!(start.elapsed() < Duration::from_secs(30), "the server was stopped before it finished");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Writes a program for a test. Another one writes it, not this process: a program that another test starts meanwhile would have the
    /// open file too, and Linux starts no file that is open for writing.
    fn script(file: &Path, text: &str) {
        if cfg!(windows) {
            return std::fs::write(file, text).unwrap();
        }
        let mut sh = Command::new("sh").args(["-c", "cat > \"$0\" && chmod 755 \"$0\""]).arg(file).stdin(Stdio::piped()).spawn().unwrap();
        std::io::Write::write_all(&mut sh.stdin.take().unwrap(), text.as_bytes()).unwrap();
        assert!(sh.wait().unwrap().success());
    }

    /// Whether a test's server is ready: one that could not be started ends the test with the reason.
    fn ready(b: &Backend) -> bool {
        match b.state() {
            State::Ready => true,
            State::Starting(_) => false,
            State::Failed(why) => panic!("the server did not start: {why}"),
        }
    }

    /// One frame of the window: whether its X was clicked, then what it shows and whether it closes or stays.
    pub fn frame(app: &mut crate::App, ctx: &eframe::egui::Context, x: bool) -> (Vec<String>, Vec<eframe::egui::ViewportCommand>) {
        use eframe::egui;
        fn texts(s: &egui::Shape, out: &mut Vec<String>) {
            match s {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|s| texts(s, out)),
                _ => {}
            }
        }
        let mut raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), ..Default::default() };
        if x {
            raw.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        }
        let mut o = ctx.run_ui(raw, |ui| {
            app.closes(ui.ctx());
            app.draw(ui);
        });
        o.textures_delta.clear(); // nothing draws them here
        let mut shown = Vec::new();
        o.shapes.iter().for_each(|s| texts(&s.shape, &mut shown));
        let mut does = o.viewport_output.remove(&egui::ViewportId::ROOT).map(|v| v.commands).unwrap_or_default();
        does.retain(|c| matches!(c, egui::ViewportCommand::Close | egui::ViewportCommand::CancelClose));
        (shown, does)
    }

    /// The window's X while the mods are changed: the window stays and says why, and goes when the server has ended. Clicked again later,
    /// it goes at once, and the server still finishes.
    #[test]
    fn the_window_says_why_it_is_still_open() {
        use eframe::egui::ViewportCommand::{CancelClose, Close};
        let dir = std::env::temp_dir().join(format!("vicerpf-app-x-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // a server that is not through with its change until the file `go` is there (or a minute is over)
        let (name, text) = if cfg!(windows) {
            ("server.bat", "@echo off\r\necho vicerpf gui at http://127.0.0.1:1/ (x)\r\necho token 00\r\nfindstr \"^^\" >nul\r\nfor /l %%i in (1,1,60) do if not exist \"%~2\\go\" ping -n 2 127.0.0.1 >nul\r\necho x> \"%~2\\finished\"\r\n")
        } else {
            ("server.sh", "#!/bin/sh\necho 'vicerpf gui at http://127.0.0.1:1/ (x)'\necho token 00\ncat >/dev/null\ni=0\nwhile [ ! -e \"$2/go\" ] && [ $i -lt 60 ]; do sleep 1; i=$((i+1)); done\necho x > \"$2/finished\"\n")
        };
        let (server, go, finished) = (dir.join(name), dir.join("go"), dir.join("finished"));
        script(&server, text);
        let until = |what: &str, ok: &mut dyn FnMut() -> bool| {
            let start = Instant::now();
            while !ok() {
                assert!(start.elapsed() < Duration::from_secs(30), "{what}");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        const FINISHING: &str = "vicerpf is finishing the change to your mods. This window closes when it is done.";
        let says = |shown: &[String], text: &str| shown.iter().any(|t| t.starts_with(text));
        for again in [false, true] {
            let (_, _) = (std::fs::remove_file(&go), std::fs::remove_file(&finished));
            let (mut app, ctx) = (crate::App::start(None), eframe::egui::Context::default());
            // or the test would write the app's settings
            app.saved = true;
            // this server answers no call, so nothing that a frame waits for may be asked
            (app.langs, app.tab) = (vec![("en".into(), "English".into(), false)], crate::Tab::Tools);
            app.backend = Some(Backend::start_with(&server, &dir, Duration::from_secs(60)));
            until("the server did not start", &mut || ready(app.backend.as_ref().unwrap()));
            let (shown, does) = frame(&mut app, &ctx, false);
            assert!(!says(&shown, FINISHING) && does.is_empty(), "{shown:?} {does:?}");
            assert_eq!(frame(&mut app, &ctx, true).1, [CancelClose]);
            // a server that ends soon needs no words
            assert!(!says(&frame(&mut app, &ctx, false).0, FINISHING));
            until("the window does not say why it stays", &mut || {
                let (shown, does) = frame(&mut app, &ctx, false);
                assert!(does.is_empty(), "{does:?}");
                says(&shown, FINISHING)
            });
            // a second click soon after the first, a double click too, changes nothing
            let (shown, does) = frame(&mut app, &ctx, true);
            assert!(!says(&shown, "This can take some minutes.") && does == [CancelClose], "{shown:?} {does:?}");
            if again {
                app.closing = Instant::now().checked_sub(crate::AGAIN);
                let (shown, does) = frame(&mut app, &ctx, false);
                assert!(says(&shown, FINISHING) && says(&shown, "This can take some minutes.") && does.is_empty(), "{shown:?} {does:?}");
                assert!(frame(&mut app, &ctx, true).1.is_empty(), "the window was kept open");
                // the app is gone at once
                let start = Instant::now();
                drop(app);
                assert!(start.elapsed() < Duration::from_secs(20) && !finished.exists());
                std::fs::write(&go, "").unwrap();
            } else {
                std::fs::write(&go, "").unwrap();
                until("the window stays open", &mut || frame(&mut app, &ctx, false).1 == [Close]);
                assert!(finished.exists());
                // that close is not held back
                assert!(frame(&mut app, &ctx, true).1.is_empty());
            }
            until("the server was stopped before it finished", &mut || finished.exists());
        }
        // a zip that waits is named meanwhile, and after the change the window stays until its X is clicked again
        let (_, _) = (std::fs::remove_file(&go), std::fs::remove_file(&finished));
        let (mut app, ctx) = (crate::App::start(None), eframe::egui::Context::default());
        app.saved = true;
        (app.langs, app.tab) = (vec![("en".into(), "English".into(), false)], crate::Tab::Tools);
        app.backend = Some(Backend::start_with(&server, &dir, Duration::from_secs(60)));
        until("the server did not start", &mut || matches!(app.backend.as_ref().unwrap().state(), State::Ready));
        app.changes.dropped(vec!["a.zip".into()]);
        const LEAVE: &str = "Close the window again to leave.";
        let (shown, does) = frame(&mut app, &ctx, true);
        assert!(shown.iter().any(|t| t == "vicerpf is finishing the change to your mods.") && says(&shown, "a.zip was not installed.") && !says(&shown, LEAVE) && does == [CancelClose], "{shown:?} {does:?}");
        std::fs::write(&go, "").unwrap();
        until("the window does not say how to leave", &mut || {
            let (shown, does) = frame(&mut app, &ctx, false);
            assert!(says(&shown, "a.zip was not installed.") && does.is_empty(), "{shown:?} {does:?}");
            says(&shown, LEAVE) && !says(&shown, "vicerpf is finishing")
        });
        app.closing = Instant::now().checked_sub(crate::SAYS);
        assert!(frame(&mut app, &ctx, true).1.is_empty(), "the window was kept open");
        // with no server there is nothing to wait for
        let mut app = crate::App::start(None);
        assert!(frame(&mut app, &eframe::egui::Context::default(), true).1.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
