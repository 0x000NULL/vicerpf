//! `vicerpf gui`'s window: the native app (app/, `vicerpf-app`), a program of its own that comes in the same zip. It starts
//! `vicerpf gui <game> --serve` itself (gui.rs) and shows what that serves.

use anyhow::{bail, Context, Result};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const APP: &str = if cfg!(windows) { "vicerpf-app.exe" } else { "vicerpf-app" };

/// Opens the window for `vicerpf gui` and a double click (`start`).
pub fn open(game: Option<&Path>, options: &[(&str, Option<OsString>)]) -> Result<()> {
    start(&needed(&std::env::current_exe().context("looking for the window's file")?)?, game, options)
}

/// The app beside `me`, or where to get it: only one of the two files was copied, or `cargo install` made vicerpf, which can't bring it.
fn needed(me: &Path) -> Result<PathBuf> {
    match beside(me) {
        Some(app) => Ok(app),
        None => bail!("the window is a program of its own, {APP}, and it is not in {}. Download vicerpf from {}/releases and keep the two files of the zip in one folder", me.parent().unwrap_or(me).display(), env!("CARGO_PKG_REPOSITORY")),
    }
}

/// The app in the folder of the program `me`, when it is there. Never one from the PATH or the folder vicerpf is started in: that could be
/// anybody's.
fn beside(me: &Path) -> Option<PathBuf> {
    // a link to vicerpf can stand somewhere else than the two files (on Windows this would only put \\?\ in front)
    #[cfg(unix)]
    let me = &me.canonicalize().unwrap_or_else(|_| me.to_path_buf());
    Some(me.with_file_name(APP)).filter(|p| p.is_absolute() && p.is_file())
}

/// What the app is started with: the game folder (none: it finds or asks for it), then the options that `vicerpf gui` was given, each
/// with its value. The app gives them to the vicerpf it starts.
fn args(game: Option<&Path>, options: &[(&str, Option<OsString>)]) -> Vec<OsString> {
    let given = options.iter().filter_map(|(name, value)| Some([OsString::from(name), value.clone()?])).flatten();
    game.map(|g| g.as_os_str().to_owned()).into_iter().chain(given).collect()
}

/// Starts the app and does not wait for it: the terminal is free again, and the app goes on when the terminal closes.
fn start(app: &Path, game: Option<&Path>, options: &[(&str, Option<OsString>)]) -> Result<()> {
    let mut cmd = Command::new(app);
    // not a pipe of a script that would wait for the app to close it. Without a window the app says why in a message box, on Linux here
    #[cfg(windows)]
    keep_streams();
    cmd.args(args(game, options)).stdin(Stdio::null()).stdout(Stdio::null());
    if !says_here() {
        cmd.stderr(Stdio::null());
    }
    // Ctrl+C in the terminal is not for it: that would stop a change to the mods half way
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let mut child = cmd.spawn().with_context(|| format!("starting {}", app.display()))?;
    // an AppImage is gone from the disk once the program it ran ends, and the app starts vicerpf from it
    if std::env::var_os("APPDIR").is_some() {
        child.wait()?;
    }
    Ok(())
}

/// On Linux the app says what is wrong where vicerpf does, in a terminal or a file. A script that reads it would wait for the app to close.
fn says_here() -> bool {
    #[cfg(target_os = "linux")]
    return std::fs::metadata("/proc/self/fd/2").is_ok_and(|m| m.is_file() || std::os::unix::fs::FileTypeExt::is_char_device(&m.file_type()));
    #[cfg(not(target_os = "linux"))]
    false
}

/// On Windows a started program also gets the streams of this one, whatever it is given as its own. These stay here.
#[cfg(windows)]
fn keep_streams() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> *mut std::ffi::c_void;
        fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
    }
    for which in [-10i32, -11, -12] {
        // 1 is HANDLE_FLAG_INHERIT. No stream there: nothing to do
        unsafe { SetHandleInformation(GetStdHandle(which as u32), 1, 0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The app is taken only from vicerpf's own folder.
    #[test]
    fn the_app_beside_vicerpf_is_taken() {
        let dir = std::env::temp_dir().join(format!("vicerpf-beside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("own").join(APP)).unwrap();
        std::fs::create_dir_all(dir.join("other")).unwrap();
        std::fs::write(dir.join("other").join(APP), b"").unwrap();
        let me = dir.join("own").join("vicerpf.exe");
        std::fs::write(&me, b"").unwrap();
        // a folder of that name is not it
        assert_eq!(beside(&me), None);
        std::fs::remove_dir(dir.join("own").join(APP)).unwrap();
        assert_eq!(beside(&me), None);
        // without it the message has its name, the folder it goes in and where to get it
        let why = needed(&me).unwrap_err().to_string();
        assert!([APP, &dir.join("own").display().to_string(), "https://github.com/0x000NULL/vicerpf/releases"].iter().all(|t| why.contains(t)), "{why}");
        std::fs::write(dir.join("own").join(APP), b"").unwrap();
        assert_eq!(needed(&me).unwrap(), beside(&me).unwrap());
        assert_eq!(beside(&me).unwrap().canonicalize().unwrap(), dir.join("own").join(APP).canonicalize().unwrap());
        // no folder told: not the one it is started in
        assert_eq!(beside(Path::new("vicerpf.exe")), None);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&me, dir.join("other").join("vicerpf")).unwrap();
            std::fs::remove_file(dir.join("other").join(APP)).unwrap();
            assert_eq!(beside(&dir.join("other").join("vicerpf")).unwrap(), dir.join("own").join(APP).canonicalize().unwrap());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The app gets the game folder first and only the options that were given, also a folder with spaces.
    #[test]
    fn the_app_gets_what_vicerpf_was_given() {
        let os = |l: &[&str]| l.iter().map(OsString::from).collect::<Vec<_>>();
        let options = [("--work", Some("my mod".into())), ("--mods", None), ("--layer", Some("larp".into()))];
        assert_eq!(args(Some(Path::new("D:/GTA 6")), &options), os(&["D:/GTA 6", "--work", "my mod", "--layer", "larp"]));
        assert_eq!(args(None, &[("--mods", None)]), os(&[]));
    }

    /// A program that takes the time `app` takes: it says what it got in the file `got`, waits for the file `go` and writes `done`.
    fn slow_app(name: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!("vicerpf-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let app = dir.join(if cfg!(windows) { "app.bat" } else { "app" });
        let text = if cfg!(windows) {
            "@echo off\r\necho %~1^|%~2^|%~3> \"%~dp0got.new\"\r\nren \"%~dp0got.new\" got\r\nfor /l %%i in (1,1,60) do if not exist \"%~dp0go\" ping -n 2 127.0.0.1 >nul\r\necho x> \"%~dp0done\"\r\n"
        } else {
            "#!/bin/sh\nd=$(dirname \"$0\")\necho no window >&2\necho \"$1|$2|$3\" > \"$d/got.new\"\nmv \"$d/got.new\" \"$d/got\"\ni=0; while [ ! -e \"$d/go\" ] && [ $i -lt 60 ]; do sleep 1; i=$((i+1)); done\necho x > \"$d/done\"\n"
        };
        std::fs::write(&app, text).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&app, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        (dir, app)
    }

    /// `start`, again when the file is still busy, which one just written can be on Linux.
    fn started(app: &Path, game: Option<&Path>, options: &[(&str, Option<OsString>)]) {
        let mut tries = 0;
        while let Err(e) = start(app, game, options) {
            tries += 1;
            assert!(tries < 100, "{e:#}");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    fn until(dir: &Path, f: &str) {
        let since = std::time::Instant::now();
        while !dir.join(f).exists() {
            assert!(since.elapsed().as_secs() < 60, "no {f}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }

    /// It is started and not waited for.
    #[test]
    fn the_app_is_started_and_left_alone() {
        let (dir, app) = slow_app("start");
        started(&app, Some(Path::new("a b")), &[("--layer", Some("larp".into()))]);
        until(&dir, "got");
        assert!(!dir.join("done").exists());
        assert_eq!(std::fs::read_to_string(dir.join("got")).unwrap().trim(), "a b|--layer|larp");
        std::fs::write(dir.join("go"), b"").unwrap();
        until(&dir, "done");
        std::thread::sleep(std::time::Duration::from_millis(200));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A script that reads what vicerpf says has it all when vicerpf ends, not when the app closes. This test starts itself as that vicerpf.
    #[test]
    fn a_script_does_not_wait_for_the_app() {
        const APP_OF_IT: &str = "VICERPF_TEST_STARTS";
        if let Some(app) = std::env::var_os(APP_OF_IT) {
            return started(Path::new(&app), None, &[]);
        }
        let (dir, app) = slow_app("script");
        let me = std::env::current_exe().unwrap();
        let o = Command::new(me).arg("a_script_does_not_wait_for_the_app").env(APP_OF_IT, &app).output().unwrap();
        let waited = dir.join("done").exists();
        until(&dir, "got");
        std::fs::write(dir.join("go"), b"").unwrap();
        until(&dir, "done");
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stdout));
        assert!(!waited);
        // what the app says is not lost when vicerpf's errors go to a file
        #[cfg(target_os = "linux")]
        {
            let said = std::fs::File::create(dir.join("said")).unwrap();
            let me = std::env::current_exe().unwrap();
            assert!(Command::new(me).arg("a_script_does_not_wait_for_the_app").env(APP_OF_IT, &app).stdout(Stdio::null()).stderr(said).status().unwrap().success());
            let since = std::time::Instant::now();
            while !std::fs::read_to_string(dir.join("said")).unwrap().contains("no window") {
                assert!(since.elapsed().as_secs() < 60, "the app's words are lost");
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
