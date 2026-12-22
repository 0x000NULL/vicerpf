//! Mod packages and the installed set: `vicerpf mod init | install | uninstall | list | order`.
//!
//! A mod is a folder of files laid out like the package (as `mod pack` takes them: loose files and
//! converted forms) with a manifest, `vicerpf-mod.json`:
//!
//! ```json
//! { "name": "my-mod", "version": "1.0", "author": "", "description": "",
//!   "build": "1.0.2.1", "files": ["data.rpf/data/lang/american_final.rpf/global.json"] }
//! ```
//!
//! `build` is the game version the mod was made for (the game's appxmanifest.xml Identity Version).
//! Installed mods live in `<mods>/vicerpf/packages/<name>`, their load order in
//! `<mods>/vicerpf/mods.json`. Every change deploys: the archives all installed mods go into are
//! rebuilt together, in load order, into `<mods>/rpf` (where the mod loader looks), and archives no
//! longer needed are deleted. A later mod wins where two change the same thing; converted forms
//! merge (a text table per label, a dictionary per texture, an AWC per stream), raw files do not. Of a
//! raw file and converted edits of one entry the load order decides: a raw file replaces what the
//! mods before it did, and edits of later mods are applied on top of it (`conflicts`).
//! Uninstalling the last mod removes everything the manager made.

use crate::{modpack, Ctx};
use anyhow::{anyhow, bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use vicerpf_core::platform::PLATFORMS;

pub const MANIFEST: &str = "vicerpf-mod.json";

/// The layer the game runs under (`--layer`): it decides the default mods folder. The loader works the same
/// under each (it finds the game by its image's name or PDB name).
#[derive(Clone, Copy, Debug, PartialEq, clap::ValueEnum)]
pub enum Layer {
    Victory,
    Larp,
    Darner,
    Vodka,
}
static LAYER: std::sync::OnceLock<Layer> = std::sync::OnceLock::new();
pub fn set_layer(l: Layer) {
    let _ = LAYER.set(l);
}

/// The mods folder the loader reads, by each layer's own rule (as ViceHook's install.ps1 finds them).
/// VIctory (the default): `mods` in the folder `VICTORY_HOME` names when it is set (VIctory's home moved, as
/// its README tells people with a full C: drive), else %LOCALAPPDATA%\victory\mods. larp:
/// %LOCALAPPDATA%\larp\mods. darner: DARNER_HOME\mods, else %LOCALAPPDATA%\darner\mods. VODKA: LARP_MODS_DIR
/// (its other folder is beside vodka.exe: give --mods).
pub fn default_root() -> Result<PathBuf> {
    layer_root(*LAYER.get().unwrap_or(&Layer::Victory), |k| std::env::var_os(k))
}

fn layer_root(layer: Layer, env: impl Fn(&str) -> Option<std::ffi::OsString>) -> Result<PathBuf> {
    let set = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let local = |dir: &str| Ok::<_, anyhow::Error>(set("LOCALAPPDATA").context("LOCALAPPDATA is not set: give --mods")?.join(dir).join("mods"));
    match layer {
        Layer::Victory => root_from(env("VICTORY_HOME"), env("LOCALAPPDATA")),
        Layer::Larp => local("larp"),
        Layer::Darner => set("DARNER_HOME").map_or_else(|| local("darner"), |h| Ok(h.join("mods"))),
        Layer::Vodka => set("LARP_MODS_DIR").context("VODKA's mods folder is beside vodka.exe: give --mods (or set LARP_MODS_DIR)"),
    }
}

fn root_from(home: Option<std::ffi::OsString>, local: Option<std::ffi::OsString>) -> Result<PathBuf> {
    if let Some(h) = home.filter(|h| !h.is_empty()) {
        return Ok(PathBuf::from(h).join("mods"));
    }
    Ok(PathBuf::from(local.filter(|l| !l.is_empty()).context("neither VICTORY_HOME nor LOCALAPPDATA is set: give --mods")?).join("victory").join("mods"))
}

/// The game's version (appxmanifest.xml, Identity Version). A game folder with no appxmanifest.xml (a PC
/// build) is named by its executable's PE timestamp instead: "pe-<timestamp>".
pub fn game_build(game: &Path) -> Result<String> {
    let manifest = game.join("appxmanifest.xml");
    if !manifest.is_file() {
        let exe = std::fs::read_dir(game)
            .with_context(|| format!("reading {}", game.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                let n = n.to_ascii_lowercase();
                n.starts_with("game_") && n.ends_with("_master.exe")
            }))
            .with_context(|| format!("{} has no appxmanifest.xml and no game_*_master.exe", game.display()))?;
        let b = std::fs::read(&exe).with_context(|| format!("reading {}", exe.display()))?;
        let pe = b.get(0x3C..0x40).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize).unwrap_or(usize::MAX);
        let stamp = b.get(pe..pe + 12).filter(|h| &h[..4] == b"PE\0\0").context("the game executable is not a PE file")?;
        return Ok(format!("pe-{}", u32::from_le_bytes(stamp[8..12].try_into().unwrap())));
    }
    let x = std::fs::read_to_string(&manifest).with_context(|| format!("reading {}", manifest.display()))?;
    let id = &x[x.find("<Identity").context("appxmanifest.xml has no Identity")?..];
    let v = &id[id.find("Version=\"").context("appxmanifest.xml Identity has no Version")? + 9..];
    Ok(v[..v.find('"').unwrap_or(0)].to_string())
}

/// A warning when the mod loader is not in `root`: without its signature switch the game stops on
/// the first rebuilt archive it opens (an assertion in System Init).
pub fn loader_missing(root: &Path) -> Option<String> {
    (!root.join(LOADER).is_file()).then(|| {
        let fix = format!("`vicerpf mod loader --mods \"{}\"` downloads it (it asks first) and checks it.", root.display());
        format!("the mod loader ({LOADER}) is not in {}: without it the game stops on a rebuilt archive (its signature no longer matches). {fix}", root.display())
    })
}

const LOADER: &str = "vicerpf_mods.dll";

/// The loader lying beside the running program, where release zips up to 0.3.4 put it.
pub fn loader_beside() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(LOADER)).filter(|p| p.is_file())
}

/// The loader release this vicerpf takes, from the loader's own repository, and that file's SHA-256.
pub const LOADER_URL: &str = "https://github.com/0x000NULL/vicerpf-modloader/releases/download/v0.2.5/vicerpf_mods.dll";
const LOADER_SHA256: &str = "345c13d16087f68435574a35525fad9b110b6db51bbcfe0513bc300c277df789";

/// `bytes`, when their SHA-256 is the pinned release's.
fn pinned(bytes: Vec<u8>, sha256: &str) -> Result<Vec<u8>> {
    use sha2::Digest;
    let got: String = sha2::Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    ensure!(got.eq_ignore_ascii_case(sha256), "the downloaded loader's SHA-256 is {got}, not {sha256}: it was not written");
    Ok(bytes)
}

/// The pinned loader release, downloaded and checked.
pub fn fetch_loader() -> Result<Vec<u8>> {
    let bytes = ureq::get(LOADER_URL).call().with_context(|| format!("downloading {LOADER_URL}"))?.body_mut().with_config().limit(16 << 20).read_to_vec()?;
    pinned(bytes, LOADER_SHA256)
}

/// Copy the loader `from` into the mods folder `root` (made if it is not there); returns where it went.
pub fn install_loader(root: &Path, from: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(root).with_context(|| format!("making {}", root.display()))?;
    let to = root.join(LOADER);
    std::fs::copy(from, &to).with_context(|| format!("copying {} to {}", from.display(), to.display()))?;
    Ok(to)
}

/// `bytes` written into the mods folder `root` (made if it is not there) as the loader; returns where.
pub fn write_loader(root: &Path, bytes: &[u8]) -> Result<PathBuf> {
    std::fs::create_dir_all(root).with_context(|| format!("making {}", root.display()))?;
    let to = root.join(LOADER);
    std::fs::write(&to, bytes).with_context(|| format!("writing {}", to.display()))?;
    Ok(to)
}

/// `mod loader`: put the loader into the mods folder, from `from` or else downloaded after asking (`yes` skips the question).
pub fn loader(root: &Path, from: Option<&Path>, yes: bool) -> Result<()> {
    let old = std::fs::read(root.join(LOADER)).ok();
    let bytes = match from {
        Some(f) => std::fs::read(f).with_context(|| format!("reading {}", f.display()))?,
        None => {
            if !yes {
                eprint!("Download the mod loader from {LOADER_URL} and check its SHA-256? [y/N] ");
                let mut a = String::new();
                std::io::stdin().read_line(&mut a)?;
                ensure!(a.trim().eq_ignore_ascii_case("y") || a.trim().eq_ignore_ascii_case("yes"), "not downloaded; --from takes a loader file you have");
            }
            fetch_loader()?
        }
    };
    let to = write_loader(root, &bytes)?;
    let note = match old { Some(o) if o != bytes => " (replacing a different loader)", _ => "" };
    println!("wrote {}{note}", to.display());
    Ok(())
}

/// `f`, tried again for three seconds while it is refused: Windows refuses to rename or remove a file or
/// folder while another program still has it open, and a virus scanner opens what was just written.
pub(crate) fn patiently<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    for _ in 0..30 {
        match f() {
            // 32 is Windows' sharing violation, which has no kind of its own
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied || (cfg!(windows) && e.raw_os_error() == Some(32)) => std::thread::sleep(std::time::Duration::from_millis(100)),
            r => return r,
        }
    }
    f()
}

fn read_json(p: &Path) -> Result<Value> {
    serde_json::from_slice(&std::fs::read(p).with_context(|| format!("reading {}", p.display()))?).with_context(|| format!("{} is not JSON", p.display()))
}

/// Written beside and renamed: a stop or a full disk leaves the file as it was, never half a new one.
fn write_json(p: &Path, v: &Value) -> Result<()> {
    std::fs::create_dir_all(p.parent().unwrap())?;
    let tmp = PathBuf::from(format!("{}.partial", p.display()));
    let r = std::fs::write(&tmp, serde_json::to_string_pretty(v)? + "\n").and_then(|_| patiently(|| std::fs::rename(&tmp, p)));
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.with_context(|| format!("writing {}", p.display()))
}

/// A mod name that is a folder of its own on every system: no trailing '.' or space and no device name
/// (Windows takes `x.` for `x`, `CON` for the console).
pub fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_. ".contains(c)) && !name.starts_with('.') && crate::safe(name) == name;
    ensure!(ok, "mod name {name:?}: letters, digits, '-', '_', '.' and spaces, not starting with '.', not ending in '.' or a space, and not a name Windows keeps for a device (CON, NUL, COM1, ...)");
    Ok(())
}

/// A file of a manifest: a path relative to the mod folder, of plain names ('/' between them), that
/// `safe` keeps as it is: no root, drive, '\', ':', empty part, '.' or '..', no part ending in '.' or a
/// space (Windows would take `common.rpf.` for `common.rpf`) and no device name.
fn plain(f: &str) -> bool {
    crate::safe(f) == f
}

/// A mod folder's manifest, checked: a name usable as a folder, every listed file a plain relative path
/// and present, and the load order position, when it asks for one, a number from 1.
pub(crate) fn manifest(dir: &Path) -> Result<Value> {
    ensure!(dir.join(MANIFEST).exists(), "{} has no {MANIFEST}, so it is not a mod yet: `vicerpf mod init` writes one", dir.display());
    checked(dir, manifest_json(dir)?).map_err(|e| mistake(dir, format!("{e:#}")))
}

/// The error for a mod with a wrong manifest. A zip is somebody else's mod; a folder can be the author's own.
fn mistake(dir: &Path, what: String) -> anyhow::Error {
    let at = dir.display().to_string();
    let own = if crate::no_temp(at.clone()) == at { "; if it is your own mod, correct that file" } else { "" };
    anyhow!("there is a mistake in the mod itself ({what}): download it again, or tell its author{own}")
}

/// The manifest in `dir` as it is, not checked. Notepad and PowerShell can save it with a byte order mark or as
/// UTF-16, so those are read too.
pub(crate) fn manifest_json(dir: &Path) -> Result<Value> {
    let p = dir.join(MANIFEST);
    let b = std::fs::read(&p).with_context(|| format!("reading {}", p.display()))?;
    let wide = |of: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b[2..].as_chunks::<2>().0.iter().map(|c| of(*c)).collect::<Vec<_>>()).into_bytes();
    let text = match b.get(..2) {
        Some(b"\xFF\xFE") => wide(u16::from_le_bytes),
        Some(b"\xFE\xFF") => wide(u16::from_be_bytes),
        _ => b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b).to_vec(),
    };
    serde_json::from_slice(&text).map_err(|e| mistake(dir, format!("{MANIFEST} is not valid JSON, {e}")))
}

fn checked(dir: &Path, m: Value) -> Result<Value> {
    check_name(m["name"].as_str().with_context(|| format!("{MANIFEST} has no name"))?)?;
    let files = m["files"].as_array().with_context(|| format!("{MANIFEST} has no list of files"))?;
    ensure!(!files.is_empty(), "{MANIFEST} lists no files");
    for f in files {
        let f = f.as_str().with_context(|| format!("a file in {MANIFEST} is not text in quotes"))?;
        let inside = !leaves(f) && !f.contains('\\') && !f.split('/').any(|s| matches!(s, "" | "." | ".."));
        ensure!(plain(f) || !inside, "{NO_NAME} {f:?}, which {MANIFEST} lists: the file needs another name");
        ensure!(plain(f), "{f} in {MANIFEST} is not a path inside the mod folder, of plain names with '/' between them (no root, drive, '\\', ':', '.' or '..', no name ending in '.' or a space, no device name such as CON)");
        // a link or junction on the way would bring in a file from outside the mod folder (mod pack leaves them out)
        let mut p = dir.to_path_buf();
        for s in f.split('/') {
            p.push(s);
            ensure!(!p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()), "{f}: {} is a link or junction, which would bring in files from outside the mod folder", p.display());
        }
        ensure!(dir.join(f).is_file(), "{f} is listed in {MANIFEST} but is not in the mod");
    }
    ensure!(m.get("order").is_none_or(|o| o.as_u64().is_some_and(|o| o >= 1)), "order: the place in the load order the mod asks for, a number from 1 (first, lowest priority)");
    for k in RELATIONS {
        ensure!(m.get(k).is_none_or(|v| v.as_array().is_some_and(|a| a.iter().all(|n| n.as_str().is_some_and(|n| !n.is_empty())))), "{k}: a list of mod names");
    }
    Ok(m)
}

/// The manifest's lists of other mods by name: `requires` (installed first), `conflicts` (never installed
/// together), `load_after` and `load_before` (their place in the load order, when both are installed).
const RELATIONS: [&str; 4] = ["requires", "conflicts", "load_after", "load_before"];

fn names_in<'a>(m: &'a Value, k: &str) -> impl Iterator<Item = &'a str> {
    m[k].as_array().into_iter().flatten().filter_map(Value::as_str)
}

fn names(m: &Value, k: &str, other: &str) -> bool {
    names_in(m, k).any(|n| n.eq_ignore_ascii_case(other))
}

/// Why the installed mods, in this order, break what one of them asks: a requirement missing, two that
/// conflict, or one loaded on the wrong side of another it names in load_after or load_before.
fn broken(st: &State) -> Option<String> {
    for (i, m) in st.mods.iter().enumerate() {
        let me = State::name(m);
        if let Some(r) = names_in(m, "requires").find(|r| st.position(r).is_none()) {
            return Some(format!("{me} requires {r}, which is not installed: install {r} first (look for it on the page of {me})"));
        }
        for (j, o) in st.mods.iter().enumerate().filter(|(j, _)| *j != i) {
            let other = State::name(o);
            if names(m, "conflicts", other) {
                return Some(format!("{me} and {other} conflict ({me} says so in its manifest): only one of them can be installed"));
            }
            if (names(m, "load_after", other) || names(o, "load_before", me)) && j > i {
                return Some(format!("{me} loads after {other} (one of them says so in its manifest), but would come before it ({} and {} in load order)", i + 1, j + 1));
            }
        }
    }
    None
}

/// `mod init`: a manifest for a folder, listing every file in it.
pub fn init(dir: &Path, name: &str, version: &str, author: &str, description: &str, build: &str) -> Result<()> {
    init_with(dir, json!({ "name": name, "version": version, "author": author, "description": description, "build": build }), None)
}

/// Files the system makes in any folder, which no game archive holds.
const SYSTEM_FILES: [&str; 3] = ["thumbs.db", "desktop.ini", ".ds_store"];

/// `mod init` with the manifest's fields `m` (name, version, author, description, build, and order if
/// asked): the files are every file in the folder but those at its top (a readme.txt), the system's own
/// (Thumbs.db, desktop.ini, .DS_Store) anywhere and, with the game folder, those in no folder named as one
/// of its archives or stores; each left out is said. A manifest that would be refused is not written.
pub fn init_with(dir: &Path, mut m: Value, game: Option<&Path>) -> Result<()> {
    let mut files = Vec::new();
    for (rel, p) in modpack::files(dir)?.into_iter().filter(|f| f.0 != MANIFEST) {
        let file = rel.rsplit('/').next().unwrap_or_default().to_ascii_lowercase();
        if SYSTEM_FILES.contains(&file.as_str()) {
            eprintln!("warning: {}: a file the system makes, so it is left out", p.display());
        } else if rel.contains('/') && game.is_none_or(|g| modpack::archive_parts(g, &rel).is_some()) {
            files.push(rel);
        } else {
            eprintln!("warning: {}: not in a folder named as an archive or texture store of the game, so it is left out", p.display());
        }
    }
    ensure!(!files.is_empty(), "{} holds no files", dir.display());
    m["files"] = json!(files);
    let m = checked(dir, m)?;
    write_json(&dir.join(MANIFEST), &m)?;
    println!("{}: {} files", dir.join(MANIFEST).display(), files.len());
    Ok(())
}

#[derive(Default)]
struct State {
    root: PathBuf,
    /// installed mods in load order (first = lowest priority): their manifests
    mods: Vec<Value>,
    /// archives (relative to rpf/) the last deploy wrote
    deployed: Vec<String>,
    /// the game version they were built from
    built_for: String,
    /// the mods' files that name a game entry whole though they end as a converted form does (the game's
    /// own `w_fog.xml`), as the last deploy found them in the game
    entries: Vec<String>,
    /// the executable's entry type extensions as the last deploy read them (`x` and `x.zldbmt` name one entry)
    types: Vec<String>,
    /// the folder `mod live` packed into the archives with the mods (it runs, or it ended without Ctrl+C)
    live: Option<String>,
    /// a change under way: the archives it puts in place or removes, each with whether one was there before
    /// (kept aside, `modpack::aside`). Saved before the change and dropped by the save that keeps it: when
    /// mods.json still holds it, the change did not finish, and `tidy` puts the archives back.
    undo: Vec<(String, bool)>,
}

/// The mods folder `root` taken by one mod command at a time (a file lock on `vicerpf\lock`), so that one
/// does not remove what another is building. Dropped with nothing installed, it removes what it made.
pub struct Lock {
    _file: std::fs::File,
    root: PathBuf,
    made: bool,
}

fn lock(root: &Path) -> Result<Lock> {
    let made = !root.exists();
    let dir = root.join("vicerpf");
    std::fs::create_dir_all(&dir).with_context(|| format!("making {}", dir.display()))?;
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("lock")).with_context(|| format!("opening {}", dir.join("lock").display()))?;
    match file.try_lock() {
        Ok(()) => Ok(Lock { _file: file, root: root.to_path_buf(), made }),
        Err(std::fs::TryLockError::WouldBlock) => bail!("another vicerpf command is changing the mods folder {} now (an install, an uninstall, `mod live`, the window's Build and install): run this again when it has finished", root.display()),
        Err(std::fs::TryLockError::Error(e)) => Err(e).with_context(|| format!("locking {}", dir.join("lock").display())),
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let dir = self.root.join("vicerpf");
        if !dir.join("mods.json").exists() {
            // shortcut: removed while held; a command that opens it in that instant fails with "access
            // denied" rather than "busy". Only when nothing is installed.
            let _ = std::fs::remove_file(dir.join("lock"));
            let _ = std::fs::remove_dir(dir.join("packages"));
            let _ = std::fs::remove_dir(&dir);
            let _ = std::fs::remove_dir(self.root.join("rpf"));
            if self.made {
                let _ = std::fs::remove_dir(&self.root);
            }
        }
    }
}

/// Removes the file `p` and the folders it was in, up to `top`, that are then empty.
fn remove_file_and_folders(p: &Path, top: &Path) -> bool {
    if patiently(|| std::fs::remove_file(p)).is_err() {
        return false;
    }
    let mut d = p.parent();
    while let Some(dir) = d.filter(|d| *d != top && d.starts_with(top)) {
        if std::fs::remove_dir(dir).is_err() {
            break;
        }
        d = dir.parent();
    }
    true
}

impl State {
    fn dir(&self) -> PathBuf {
        self.root.join("vicerpf")
    }
    fn package(&self, name: &str) -> PathBuf {
        self.dir().join("packages").join(name)
    }
    fn load(root: &Path) -> Result<State> {
        let p = root.join("vicerpf").join("mods.json");
        let v = if p.is_file() { read_json(&p)? } else { json!({ "mods": [] }) };
        // another shape (`[]`, `{}`) read as "nothing installed" would let tidy remove every package
        ensure!(v["mods"].is_array(), "{} is not the list of installed mods vicerpf writes (it has no \"mods\" list); nothing was changed", p.display());
        let strings = |k: &str| v[k].as_array().into_iter().flatten().filter_map(|d| d.as_str().map(String::from)).collect();
        Ok(State {
            root: root.to_path_buf(),
            mods: v["mods"].as_array().cloned().unwrap_or_default(),
            deployed: strings("deployed"),
            built_for: v["built_for"].as_str().unwrap_or_default().to_string(),
            entries: strings("entries"),
            types: strings("types"),
            live: v["live"].as_str().map(String::from),
            undo: v["undo"].as_array().into_iter().flatten().filter_map(|u| Some((u[0].as_str()?.to_string(), u[1].as_bool()?))).collect(),
        })
    }
    fn save(&self) -> Result<()> {
        let p = self.dir().join("mods.json");
        if self.mods.is_empty() && self.deployed.is_empty() && self.undo.is_empty() {
            // nothing installed: leave no trace (the lock removes the rest)
            let _ = std::fs::remove_file(&p);
            let _ = std::fs::remove_dir(self.dir().join("packages"));
            let _ = std::fs::remove_dir(self.root.join("rpf"));
            return Ok(());
        }
        write_json(&p, &json!({ "mods": self.mods, "deployed": self.deployed, "built_for": self.built_for, "entries": self.entries, "types": self.types, "live": self.live, "undo": self.undo }))
    }
    fn name(m: &Value) -> &str {
        m["name"].as_str().unwrap_or_default()
    }
    fn position(&self, name: &str) -> Option<usize> {
        self.mods.iter().position(|m| Self::name(m).eq_ignore_ascii_case(name))
    }

    /// Puts right what a mod command that did not finish left (under the lock): a change mods.json still
    /// lists in `undo` is undone (the archives it replaced or removed go back, the ones it added go, an
    /// upgraded package's old copy goes back), then `.partial` files and archives kept aside are removed,
    /// and packages the list does not name. `say`: each is said (not when a command undoes its own change).
    fn tidy(&mut self, say: bool) -> Result<()> {
        let rpf = self.root.join("rpf");
        let undo = std::mem::take(&mut self.undo);
        for (rel, had) in &undo {
            let p = rpf.join(rel);
            modpack::put_back(&p, *had).with_context(|| format!("putting back {} as it was before a mod command that did not finish", p.display()))?;
        }
        // an archive put back is not the one the list of archives written in place may name: the loader
        // then turns the signature check off, which every archive loads with
        if !undo.is_empty() {
            let undone: Vec<String> = undo.iter().map(|u| u.0.clone()).collect();
            modpack::signed_list(&rpf, &undone, &[]).with_context(|| format!("writing {}", rpf.join(modpack::SIGNED).display()))?;
        }
        let mut gone = Vec::new();
        for d in std::fs::read_dir(self.dir().join("packages")).into_iter().flatten().flatten() {
            let n = d.file_name().to_string_lossy().into_owned();
            // an upgrade undone: its old copy goes back
            if let Some(m) = n.strip_suffix("~old").filter(|m| !undo.is_empty() && self.position(m).is_some()) {
                let pkg = self.package(m);
                if pkg.exists() {
                    patiently(|| std::fs::remove_dir_all(&pkg)).with_context(|| format!("removing {}", pkg.display()))?;
                }
                patiently(|| std::fs::rename(d.path(), &pkg)).with_context(|| format!("putting back {}", pkg.display()))?;
                continue;
            }
            if self.position(&n).is_none() && patiently(|| std::fs::remove_dir_all(d.path())).is_ok() {
                gone.push(d.path());
            }
        }
        if !undo.is_empty() {
            self.save()?;
            if say {
                eprintln!("put back the archives of a mod command that did not finish: {}", undo.iter().map(|u| u.0.as_str()).collect::<Vec<_>>().join(", "));
            }
        }
        for d in [rpf.clone(), self.dir()] {
            for (rel, p) in modpack::files(&d).unwrap_or_default() {
                // `.old` only in rpf: a mod's own file may end so
                if (rel.ends_with(".partial") || (d == rpf && rel.ends_with(".old"))) && remove_file_and_folders(&p, &rpf) {
                    gone.push(p);
                }
            }
        }
        if say {
            for p in gone {
                eprintln!("removed {}: left by a mod command that did not finish", p.display());
            }
        }
        Ok(())
    }
}

/// Runs `f`, a change of the mods folder `root`, under its lock, after what a command that did not finish
/// left is put right. When `f` fails, what it did is undone (the archives it put in place or removed, the
/// package it copied in), so the folder is as it was; when it succeeds, what it kept aside is removed.
fn change(root: &Path, f: impl FnOnce(&mut State) -> Result<()>) -> Result<()> {
    let _lock = lock(root)?;
    let mut st = State::load(root)?;
    st.tidy(true)?;
    // an upgrade's old copy tidy could not remove would be put back over the package if this change fails
    if let Some(d) = std::fs::read_dir(st.dir().join("packages")).into_iter().flatten().flatten().find(|d| d.file_name().to_string_lossy().ends_with("~old")) {
        bail!("{} is left from an earlier upgrade and could not be removed (a file in it may be open): remove it, then run this again", d.path().display());
    }
    let r = f(&mut st);
    let t = State::load(root).and_then(|mut s| s.tidy(false));
    match (r, t) {
        (Err(e), Err(t)) => Err(e.context(format!("the change failed, and undoing it failed too ({t:#}); the next mod command tries again"))),
        (r, t) => r.and(t),
    }
}

/// Whether `list` holds `rel` (archive paths: without case, as the game and the loader take them).
fn holds(list: &[String], rel: &str) -> bool {
    list.iter().any(|d| d.eq_ignore_ascii_case(rel))
}

/// The extensions of the files the loaded plugins write (`<entry>.<ext>`).
pub fn plugin_exts(ctx: &Ctx) -> Vec<String> {
    use vicerpf_core::plugin::Converter;
    ctx.plugins.iter().map(|p| p.ext().to_string()).collect()
}

/// The entry a mod file changes: its path with a converted form's extension (or a plugin's, `exts`) or
/// texture/stream file name taken off (`.../global.json` -> `.../global`, `.../x.ztd/tex.png` or `.dds`
/// -> `.../x.ztd`); a texture of a store names the store (`data/ttdb/ui/ttdb_ui.ttpf/tex.png` ->
/// `data/ttdb/ui/ttdb_ui.ttpf`).
pub fn target(f: &str, exts: &[String]) -> String {
    if let Some(stem) = crate::patch::stem(f).or(modpack::edit_of(f).map(|x| x.0)) {
        return stem.to_string();
    }
    let lower = f.to_ascii_lowercase();
    if let Some((dir, file)) = lower.rsplit_once('/') {
        let member = ((PLATFORMS.iter().any(|p| dir.ends_with(&p.ext("td"))) || crate::ttpf::split(f).is_some()) && (file.ends_with(".png") || file.ends_with(".dds"))) || ((file.ends_with(".opus") || file.ends_with(".wav")) && file.as_bytes().get(3) == Some(&b'_'));
        if member {
            return f[..dir.len()].to_string();
        }
    }
    match f.rsplit_once('.') {
        Some((stem, ext)) if crate::unconvert::WHOLE.contains(&ext.to_ascii_lowercase().as_str()) || exts.iter().any(|x| x == ext) => stem.to_string(),
        _ => f.to_string(),
    }
}

/// Entries changed by more than one installed mod: (entry, each mod's files for it in load order, with
/// whether the file is a converted form rather than a whole file). A path that names an entry itself
/// (`is_entry`, e.g. one of the game's own .xml files) is a whole file whatever its extension, as
/// modpack::rebuild takes it. Paths are compared without case (`COMMON.RPF/...` is `common.rpf/...`).
fn conflicts(st: &State, is_entry: &dyn Fn(&str) -> Result<bool>, exts: &[String]) -> Result<BTreeMap<String, Vec<(String, bool)>>> {
    let mut by: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    for m in &st.mods {
        let mut seen = std::collections::BTreeSet::new();
        for f in m["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let converted = target(f, exts) != f && !is_entry(f)?;
            let key = if converted { target(f, exts) } else { f.to_string() }.to_ascii_lowercase();
            if seen.insert((key.clone(), converted)) {
                by.entry(key).or_default().push((State::name(m).to_string(), converted));
            }
        }
    }
    // `x` and `x.<type extension>` are one entry, as a name without its extension finds the entry
    // (`global.json` of builds before the second extension table, `global.zldbmt.json` now)
    // shortcut: a stem two entries of different types share is merged into the first of them, which can only add a conflict line
    for k in by.keys().cloned().collect::<Vec<_>>() {
        let Some((stem, ext)) = k.rsplit_once('.') else { continue };
        if !st.types.iter().any(|t| t == ext) || !by.contains_key(stem) {
            continue;
        }
        let mut v = by.remove(stem).unwrap();
        v.extend(by.remove(&k).unwrap());
        v.sort_by_key(|m| st.position(&m.0));
        by.insert(k, v);
    }
    by.retain(|_, v| v.iter().any(|m| m.0 != v[0].0));
    Ok(by)
}

/// What deploy makes of an entry that `mods` (in load order, with whether each uses a converted form)
/// change: the last whole file replaces what the mods before it did, converted edits merge and go on
/// top of it (modpack::rebuild).
fn outcome(mods: &[(String, bool)]) -> String {
    let Some(k) = mods.iter().rposition(|m| !m.1) else {
        return format!("their edits merge; {} wins where two change the same thing", mods.last().unwrap().0);
    };
    let mut s = if k == 0 { format!("{}'s whole file is the entry", mods[0].0) } else { format!("{}'s whole file replaces what the mods before it did", mods[k].0) };
    if k + 1 < mods.len() {
        let mut later: Vec<_> = mods[k + 1..].iter().map(|m| m.0.as_str()).collect();
        later.dedup();
        s += &format!("; the edits of {} are applied on top of it", later.join(", "));
    }
    s
}

fn report_conflicts(json_out: bool, st: &State, is_entry: &dyn Fn(&str) -> Result<bool>, exts: &[String]) -> Result<()> {
    for (entry, mods) in conflicts(st, is_entry, exts)? {
        let what = outcome(&mods);
        let mut names: Vec<_> = mods.into_iter().map(|m| m.0).collect();
        names.dedup();
        if json_out {
            println!("{}", json!({ "conflict": entry, "mods": names, "wins": names.last(), "outcome": what }));
        } else {
            eprintln!("conflict: {entry} is changed by {}; {what}", names.join(", "));
        }
    }
    Ok(())
}

/// Whether `f` (a mod file's path in the package) names an entry of the game itself, as modpack::rebuild
/// takes it (a texture of a store never does).
pub fn is_entry(ctx: &Ctx, game: &Path, f: &str) -> Result<bool> {
    match ctx.open(&format!("{}/{f}", game.display())) {
        _ if crate::ttpf::split(f).is_some() => Ok(false),
        Ok((_, e)) => Ok(e.is_some()),
        Err(e) if e.is::<crate::NoEntry>() => Ok(false),
        Err(e) => Err(e.context(format!("looking for {f} in the game"))),
    }
}

/// The files of the installed mods, in load order, as `deploy` packs them: (path in the package, file);
/// the mod `from` names is taken from that folder rather than its package.
fn mod_files(st: &State, from: Option<(&str, &Path)>) -> Vec<(String, PathBuf)> {
    let mut files = Vec::new();
    for m in &st.mods {
        let dir = match from {
            Some((n, d)) if n == State::name(m) => d.to_path_buf(),
            _ => st.package(State::name(m)),
        };
        for f in m["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            // part by part: a message names the file with the system's own separators
            files.push((f.to_string(), f.split('/').fold(dir.clone(), |p, s| p.join(s))));
        }
    }
    files
}

/// The archive or texture store of the game a mod file goes into, as `modpack::build` groups them
/// (lower case: the game and the loader take paths without case); none outside every archive.
fn archive_of(game: &Path, f: &str) -> Option<String> {
    let k = modpack::archive_parts(game, f)?;
    Some(f.split('/').take(k).collect::<Vec<_>>().join("/").to_ascii_lowercase())
}

/// The archives `m`'s files go into: what installing, removing or moving that mod can change.
fn archives_of(game: &Path, m: &Value) -> BTreeSet<String> {
    m["files"].as_array().into_iter().flatten().filter_map(Value::as_str).filter_map(|f| archive_of(game, f)).collect()
}

/// Rebuilds the archives the installed mods go into, and deletes the ones no longer needed: all of
/// them are built first (`.partial`), what is about to change is listed in mods.json (`State::undo`),
/// then they are put in place, each archive they replace or remove kept aside. The caller's save keeps
/// the change; until then a failure or a stop is undone (`change`, `State::tidy`). The mod `from` names
/// is built from that folder (an install, before its copy is in place). With `only`, just those
/// archives are rebuilt (from every mod's files that go into them) and the others stay as they are,
/// unless all must be: `mod live` wrote into them, the game version changed, or one is missing.
fn deploy(ctx: &Ctx, game: &Path, st: &mut State, from: Option<(&str, &Path)>, only: Option<BTreeSet<String>>) -> Result<()> {
    let rpf = st.root.join("rpf");
    let all = st.live.is_some() || st.built_for != game_build(game)? || st.deployed.iter().any(|d| !rpf.join(d).is_file());
    let only = only.filter(|_| !all);
    let rebuilt = |a: &str| only.as_ref().is_none_or(|o| o.contains(&a.to_ascii_lowercase()));
    let mut files = mod_files(st, from);
    files.retain(|(f, _)| archive_of(game, f).is_none_or(|a| rebuilt(&a)));
    let built = if files.is_empty() { Vec::new() } else { modpack::build(ctx, game, files, &rpf, false)? };
    let exts = plugin_exts(ctx);
    let mut entries: Vec<String> = Vec::new();
    for f in st.mods.iter().flat_map(|m| m["files"].as_array().into_iter().flatten().filter_map(Value::as_str)) {
        if target(f, &exts) != f && !holds(&entries, f) && is_entry(ctx, game, f)? {
            entries.push(f.to_string());
        }
    }
    let gone: Vec<String> = st.deployed.iter().filter(|d| rebuilt(d) && !built.iter().any(|b| b.rel.eq_ignore_ascii_case(d))).cloned().collect();
    let untouched: Vec<String> = st.deployed.iter().filter(|d| !rebuilt(d)).cloned().collect();
    let mut was = State::load(&st.root)?;
    was.undo = built.iter().map(|b| b.rel.clone()).chain(gone.iter().cloned()).map(|r| (r.clone(), rpf.join(&r).is_file())).collect();
    was.save()?;
    let written = modpack::commit(ctx, built)?;
    let mut kept = Vec::new();
    let mut removed = Vec::new();
    for old in gone {
        let p = rpf.join(&old);
        if p.is_file() {
            if let Err(e) = patiently(|| std::fs::rename(&p, modpack::aside(&p))) {
                // the game may have it open: listed still, the next deploy removes it
                eprintln!("warning: {} is no longer needed but could not be removed ({e}); the next install, uninstall or redeploy removes it", p.display());
                kept.push(old);
                continue;
            }
        }
        removed.push(old);
    }
    // the list of archives written in place names none that is gone
    modpack::signed_list(&rpf, &removed, &[]).with_context(|| format!("writing {}", rpf.join(modpack::SIGNED).display()))?;
    st.deployed = untouched.into_iter().chain(written).chain(kept).collect();
    st.deployed.sort_by_key(|d| d.to_ascii_lowercase());
    st.built_for = game_build(game)?;
    st.entries = entries;
    st.types = (0..=255).filter_map(|t| ctx.exe.ext(t)).map(String::from).collect();
    st.live = None;
    report_conflicts(ctx.json, st, &|f| Ok(holds(&st.entries, f)), &exts)?;
    report_or_loader(ctx.json, st, game, &exts);
    Ok(())
}

/// Why `install` failed: its archives could not be built or put in place (the mods folder is as it was).
#[derive(Debug)]
pub struct NotBuilt;
impl std::fmt::Display for NotBuilt {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the mod's archives could not be built and put in place")
    }
}

/// Installs the mod in `src`, all or nothing: its files are copied in beside its package, its archives
/// (with every installed mod's) are built and put in place, the copy takes the package's place and the
/// mod is listed; a failure at any step leaves the mods folder as it was (`change`).
pub fn install(ctx: &Ctx, game: &Path, root: &Path, src: &Path, force: bool) -> Result<()> {
    // another tool's package: made into a mod folder of vicerpf's own first
    if crate::foreign::kind(src).is_some() {
        let tmp = std::env::temp_dir().join(format!("vicerpf-foreign-{}", std::process::id()));
        let r = crate::foreign::convert(ctx, game, src, &tmp).and_then(|d| install(ctx, game, root, &d, force));
        let _ = std::fs::remove_dir_all(&tmp);
        for f in std::fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().starts_with(&format!("vicerpf-foreign-{}-patch", std::process::id())) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        return r;
    }
    let mut m = manifest(src)?;
    let name = State::name(&m).to_string();
    let (want, have) = (m["build"].as_str().unwrap_or_default(), game_build(game)?);
    if want != have && !force {
        bail!("{name} is for game version {want:?}, this game is {have}: look for a newer version of the mod, or install it anyway (--force on the command line)");
    }
    let mut left = Vec::new();
    modpack::mod_files(src, &mut left)?;
    for w in &left {
        eprintln!("warning: {w}");
    }
    // a listed file in no archive of the game is said here, once, and not copied in
    let (files, loose): (Vec<&str>, Vec<&str>) = m["files"].as_array().unwrap().iter().filter_map(Value::as_str).partition(|f| modpack::archive_parts(game, f).is_some());
    for f in &loose {
        eprintln!("warning: {f}: not in a folder named as an archive or texture store of the game, so it is left out");
    }
    ensure!(!files.is_empty(), "{name}: none of its files is in a folder named as an archive or texture store of the game, so there is nothing to install");
    m["files"] = json!(files);
    change(root, |st| {
        if let Some(other) = st.mods.iter().map(State::name).find(|o| *o != name && o.eq_ignore_ascii_case(&name)) {
            bail!("{name}: {other} is installed, and Windows does not tell their folders apart: give this mod another name, or spell it {other} to replace that one");
        }
        // the archives it changes: its own, and those of the version it replaces
        let mut touched = archives_of(game, &m);
        // an upgrade keeps its place in the load order; a new mod goes where its manifest asks, else last
        match st.position(&name) {
            Some(i) => touched.extend(archives_of(game, &std::mem::replace(&mut st.mods[i], m.clone()))),
            None => {
                let mut at = m["order"].as_u64().map_or(st.mods.len(), |o| (o as usize - 1).min(st.mods.len()));
                // after the mods it loads after, before those it loads before (or that load after it)
                let after = |o: &Value| names(&m, "load_after", State::name(o)) || names(o, "load_before", &name);
                let before = |o: &Value| names(&m, "load_before", State::name(o)) || names(o, "load_after", &name);
                if let Some(k) = st.mods.iter().rposition(after) {
                    at = at.max(k + 1);
                }
                if let Some(k) = st.mods.iter().position(before) {
                    at = at.min(k);
                }
                st.mods.insert(at, m.clone());
            }
        }
        if let Some(why) = broken(st) {
            bail!("{name} is not installed: {why}");
        }
        // the listed files copied in beside first: a name or a disk that does not take them stops here
        let pkg = st.package(&name);
        let (staging, old) = (pkg.with_file_name(format!("{name}~new")), pkg.with_file_name(format!("{name}~old")));
        for f in m["files"].as_array().unwrap().iter().filter_map(Value::as_str) {
            let to = staging.join(f);
            std::fs::create_dir_all(to.parent().unwrap()).and_then(|_| std::fs::copy(src.join(f), &to)).with_context(|| format!("copying {f} to {}", staging.display()))?;
        }
        write_json(&staging.join(MANIFEST), &m)?;
        // built from the mod's own folder: a message names its files, not the copy's
        deploy(ctx, game, st, Some((&name, src)), Some(touched)).context(NotBuilt)?;
        if pkg.exists() {
            patiently(|| std::fs::rename(&pkg, &old)).with_context(|| format!("moving {} aside", pkg.display()))?;
        }
        patiently(|| std::fs::rename(&staging, &pkg)).with_context(|| format!("moving the mod's files to {}", pkg.display()))?;
        // the change is kept from here
        st.save()?;
        if let Some(w) = loader_missing(root) {
            eprintln!("warning: {w}");
        }
        println!("installed {name} ({} of {} in load order)", st.position(&name).unwrap() + 1, st.mods.len());
        Ok(())
    })
}

/// Removes an installed mod: the others are rebuilt first, and when that fails nothing has changed.
pub fn uninstall(ctx: &Ctx, game: &Path, root: &Path, name: &str) -> Result<()> {
    change(root, |st| {
        let i = st.position(name).with_context(|| format!("{name} is not installed"))?;
        let m = st.mods.remove(i);
        if let Some(why) = broken(st) {
            bail!("{} stays installed: {why}", State::name(&m));
        }
        deploy(ctx, game, st, None, Some(archives_of(game, &m))).with_context(|| format!("{} stays installed: the other mods' archives could not be built without it", State::name(&m)))?;
        // its package, no longer listed, goes with what the change kept aside
        st.save()?;
        println!("uninstalled {}", State::name(&m));
        Ok(())
    })
}

/// Moves `name` to `to` (1 = first, lowest priority) in the load order.
pub fn order(ctx: &Ctx, game: &Path, root: &Path, name: &str, to: usize) -> Result<()> {
    change(root, |st| {
        let i = st.position(name).with_context(|| format!("{name} is not installed"))?;
        ensure!(to >= 1 && to <= st.mods.len(), "position {to}: there are {} mods", st.mods.len());
        let m = st.mods.remove(i);
        let touched = archives_of(game, &m);
        st.mods.insert(to - 1, m);
        if let Some(why) = broken(st) {
            bail!("{name} stays where it was: {why}");
        }
        deploy(ctx, game, st, None, Some(touched))?;
        st.save()
    })
}

/// The installed mods' manifests, in load order (what `list` prints, for the window).
pub fn manifests(root: &Path) -> Result<Vec<Value>> {
    Ok(State::load(root)?.mods)
}

/// `mod list`; `exts` are the loaded plugins' extensions (`plugin_exts`). It puts right what a command
/// that did not finish left, unless another command is changing the folder now (then it only reads).
pub fn list(json_out: bool, root: &Path, game: Option<&Path>, exts: &[String]) -> Result<()> {
    let mut st = State::load(root)?;
    if st.dir().is_dir() {
        match lock(root) {
            Ok(_lock) => {
                st = State::load(root)?;
                st.tidy(true)?;
            }
            Err(e) => eprintln!("note: {e:#}; the list is as it was before that change"),
        }
    }
    if let Some(g) = game {
        let now = game_build(g)?;
        if !st.deployed.is_empty() && st.built_for != now {
            eprintln!("warning: the mods were built from game version {}, the game is now {now}: run `vicerpf mod redeploy` (the game would otherwise get old archives)", st.built_for);
        }
    }
    if let Some(l) = &st.live {
        eprintln!("warning: `mod live` of {l} has written its edits into the archives in {} (it is running, or it ended without Ctrl+C): `vicerpf mod redeploy` gives them back the installed mods alone", st.root.join("rpf").display());
    }
    for (i, m) in st.mods.iter().enumerate() {
        let n = m["files"].as_array().map_or(0, Vec::len);
        if json_out {
            println!("{}", json!({ "order": i + 1, "name": m["name"], "version": m["version"], "build": m["build"], "files": n }));
        } else {
            println!("{:>3}  {}  {}  (game {}, {n} files)", i + 1, State::name(m), m["version"].as_str().unwrap_or("-"), m["build"].as_str().unwrap_or("?"));
        }
    }
    if st.mods.is_empty() && !json_out {
        println!("no mods installed in {}", root.display());
    }
    // which files name a game entry whole, as the last deploy found them in the game
    report_conflicts(json_out, &st, &|f| Ok(holds(&st.entries, f)), exts)?;
    if let Some(g) = game {
        report_or_loader(json_out, &st, g, exts);
    }
    Ok(())
}

/// Entries an installed mod changes that a mod of ragetools' or_loader.dll (in `<game>\\mods`) changes too: (entry,
/// installed mod, or_loader's mod). Both loaders take the game's file opens; or_loader serves its files through
/// the game's own file functions, so its version is the one the game reads, and neither says so in the game.
fn or_loader_clashes(st: &State, game: &Path, exts: &[String]) -> Vec<(String, String, String)> {
    let theirs = crate::foreign::or_loader_mods(game);
    let mut out = Vec::new();
    for m in &st.mods {
        for f in m["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let entry = target(f, exts).to_ascii_lowercase();
            for (other, _) in theirs.iter().filter(|o| o.1.contains(&entry)) {
                out.push((entry.clone(), State::name(m).to_string(), other.clone()));
            }
        }
    }
    out.dedup();
    out
}

fn report_or_loader(json_out: bool, st: &State, game: &Path, exts: &[String]) {
    for (entry, ours, other) in or_loader_clashes(st, game, exts) {
        if json_out {
            println!("{}", json!({ "clash": entry, "mod": ours, "or_loader_mod": other, "wins": other }));
        } else {
            eprintln!("clash: {entry} is changed by {ours} and by {other} (or_loader.dll, {}\\mods); the game reads {other}'s", game.display());
        }
    }
}

/// `mod redeploy`: rebuilds the installed mods from the game as it is now (after a game update).
pub fn redeploy(ctx: &Ctx, game: &Path, root: &Path) -> Result<()> {
    change(root, |st| {
        let mut stale = Vec::new();
        let now = game_build(game)?;
        for m in &st.mods {
            if m["build"].as_str() != Some(now.as_str()) {
                stale.push(format!("{} (made for {})", State::name(m), m["build"].as_str().unwrap_or("?")));
            }
        }
        if !stale.is_empty() {
            eprintln!("warning: made for another game version, check them: {}", stale.join(", "));
        }
        deploy(ctx, game, st, None, None)?;
        st.save()
    })
}

/// `mod install` of whatever `src` is: a mod folder, the folder around one, or a zip. A zip under another name
/// (a download with no `.zip`) is taken as one, and any other file is refused with what it is.
pub fn install_from(ctx: &Ctx, game: &Path, root: &Path, src: &Path, force: bool) -> Result<()> {
    if src.is_dir() {
        return install(ctx, game, root, &find_mod(src, "folder")?, force);
    }
    there(src)?;
    install_zip(ctx, game, root, src, force)
}

/// An error that says what to do when there is nothing at `src`, a mod given to `mod install` or `mod check`.
pub(crate) fn there(src: &Path) -> Result<()> {
    if let Err(e) = src.metadata() {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e).with_context(|| format!("opening {}", src.display()));
        }
        // Windows shows no extension unless it is told to
        let zip = PathBuf::from(format!("{}.zip", src.display()));
        ensure!(!zip.is_file(), "there is nothing at {}, but there is a {}: add .zip to the name", src.display(), zip.display());
        bail!("there is nothing at {}: check the folder and the file name", src.display());
    }
    Ok(())
}

/// `mod install` of a zip: unpacked into a temporary folder, the mod folder found in it (`mod_in`),
/// installed as a folder is, and the temporary folder removed whatever happened.
pub fn install_zip(ctx: &Ctx, game: &Path, root: &Path, zip: &Path, force: bool) -> Result<()> {
    let tmp = std::env::temp_dir().join(format!("vicerpf-zip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let r = unzip(zip, &tmp).and_then(|left| {
        mod_in(&tmp).and_then(|p| install(ctx, game, root, &p, force)).map_err(|e| with_left(e, &left))?;
        left.iter().for_each(|n| eprintln!("warning: {}", left_out(n)));
        Ok(())
    });
    let _ = std::fs::remove_dir_all(&tmp);
    r
}

/// `mod zip`: the mod folder `dir` as one zip, its manifest (checked) at the top and the files it lists, stored
/// deflated. Gives the zip's path.
pub fn zip(dir: &Path, out: Option<&Path>) -> Result<PathBuf> {
    let m = manifest(dir)?;
    let name = State::name(&m);
    let out = match out {
        Some(o) => o.to_path_buf(),
        None => dir.with_file_name(format!("{name}-{}.zip", m["version"].as_str().unwrap_or("1.0"))),
    };
    let tmp = PathBuf::from(format!("{}.partial", out.display()));
    let r = (|| -> Result<()> {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?);
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
        for f in std::iter::once(MANIFEST).chain(m["files"].as_array().unwrap().iter().filter_map(Value::as_str)) {
            z.start_file(f, opts)?;
            std::io::copy(&mut std::fs::File::open(dir.join(f)).with_context(|| format!("reading {f}"))?, &mut z)?;
        }
        z.finish()?;
        Ok(())
    })();
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    std::fs::rename(&tmp, &out).with_context(|| format!("writing {}", out.display()))?;
    println!("{name}: {} files -> {}", m["files"].as_array().unwrap().len(), out.display());
    Ok(out)
}

/// Unpack `zip` into `to`. An entry whose path leaves `to` (`..`) or that is a link is refused, and a root or a
/// drive in front of one is dropped, so a zip cannot write outside the folder. A file with a name Windows cannot
/// hold is left out there, and what is given back is the names of those.
pub(crate) fn unzip(zip: &Path, to: &Path) -> Result<Vec<String>> {
    unpack(zip, to).map_err(|e| if crate::held(&e) { e.context(HeldZip(zip.to_path_buf())) } else { e })
}

/// On an error: the zip itself is what another program has open, not a file of the game.
#[derive(Debug)]
pub(crate) struct HeldZip(pub PathBuf);

impl std::fmt::Display for HeldZip {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "the zip is in use")
    }
}

/// The warning for a file `unzip` left out.
pub(crate) fn left_out(name: &str) -> String {
    format!("{name:?}: Windows cannot hold this name, so the file is left out")
}

/// The error `e` for a mod from a zip that `unzip` left the files `left` out of: one of them may be what it needs.
/// A file `e` already says this of (by its path in the mod) is not named again. `e` stays the cause, so its type
/// can still be found.
pub(crate) fn with_left(e: anyhow::Error, left: &[String]) -> anyhow::Error {
    let text = format!("{e:#}");
    let said = |n: &str| {
        let n = n.replace('\\', "/");
        std::iter::once(0).chain(n.match_indices('/').map(|(i, _)| i + 1)).any(|i| text.contains(&format!("{NO_NAME} {:?}", &n[i..])))
    };
    let left: Vec<&String> = left.iter().filter(|n| !said(n)).collect();
    if left.is_empty() {
        return e;
    }
    let names: Vec<String> = left.iter().map(|n| format!("{n:?}")).collect();
    e.context(format!("Windows cannot hold the name of {} in this zip, so {} left out: if the mod needs {}, ask its author for a zip with other names", some(&names), if left.len() == 1 { "it was" } else { "they were" }, if left.len() == 1 { "it" } else { "them" }))
}

/// How the errors for a name Windows cannot hold start; the name is next.
const NO_NAME: &str = "Windows cannot hold the name";

/// Where a file of a zip goes in the folder it is unpacked to: None for a path that leaves it, for a name Windows
/// cannot hold (there), and for a file whose path is only a root, a device or folders it goes back out of.
fn place<R: std::io::Read>(f: &zip::read::ZipFile<R>) -> Option<PathBuf> {
    f.enclosed_name().filter(|p| f.is_dir() || !p.as_os_str().is_empty())
}

fn unpack(zip: &Path, to: &Path) -> Result<Vec<String>> {
    let file = std::fs::File::open(zip).with_context(|| format!("opening {}", zip.display()))?;
    let mut a = match zip::ZipArchive::new(file) {
        Ok(a) => a,
        Err(zip::result::ZipError::Io(e)) if e.raw_os_error().is_some() => return Err(e).with_context(|| format!("reading {}", zip.display())),
        Err(_) => bail!(not_a_zip(zip)?),
    };
    let (mut left, mut files) = (Vec::new(), 0);
    // all of it is looked at before any of it is written
    for i in 0..a.len() {
        let f = a.by_index_raw(i).map_err(zip_error)?;
        let name = String::from_utf8_lossy(f.name_raw()).into_owned();
        if f.enclosed_name().is_none() {
            ensure!(!strays(&name), "{name} in this zip would be written outside the mod's own folder, so nothing was installed: do not use this zip, and tell the site you got it from");
            // written, it would be a stream of another file
            ensure!(!name.contains(':'), "{NO_NAME} {name:?} in this zip, so nothing was installed: ask the mod's author for a zip with other names");
        }
        if place(&f).is_none() {
            if !f.is_dir() {
                left.push(name);
            }
            continue;
        }
        files += usize::from(!f.is_dir());
        ensure!(!f.is_symlink(), "{name} in this zip is a link, which can point outside the mod's own folder, so nothing was installed: ask the mod's author for a zip with no links");
        ensure!(!f.encrypted(), "this zip has a password: unpack it with the password from the mod's page, zip the folder again without one, and install that");
        ensure!(matches!(f.compression(), zip::CompressionMethod::Stored | zip::CompressionMethod::Deflated), "this zip is packed in a way vicerpf cannot read ({}): unpack it with 7-Zip, then install the folder from the command line, or zip it again with 7-Zip and install that", f.compression());
    }
    ensure!(files > 0 || left.is_empty(), "Windows cannot hold the name of any file in this zip ({}): ask the mod's author for a zip with other names", some(&left.iter().map(|n| format!("{n:?}")).collect::<Vec<_>>()));
    std::fs::create_dir_all(to)?;
    for i in 0..a.len() {
        let mut f = a.by_index(i).map_err(zip_error)?;
        let name = String::from_utf8_lossy(f.name_raw()).into_owned();
        let Some(out) = place(&f).map(|n| to.join(n)) else { continue };
        if f.is_dir() {
            std::fs::create_dir_all(&out)?;
            continue;
        }
        std::fs::create_dir_all(out.parent().unwrap())?;
        let mut to = std::fs::File::create(&out).with_context(|| format!("writing {}", out.display()))?;
        match std::io::copy(&mut f, &mut to) {
            // the zip's own mistake, not the disk's
            Err(e) if e.raw_os_error().is_none() => bail!("{DAMAGED} ({name} does not unpack)"),
            r => r.with_context(|| format!("unpacking {name}"))?,
        };
    }
    Ok(left)
}

/// Whether the path `name` in a zip or a manifest goes outside the folder it is in: a root, a drive, or more `..`
/// than folders before it.
fn leaves(name: &str) -> bool {
    let b = name.as_bytes();
    let mut depth = 0i64;
    name.starts_with(['/', '\\'])
        || (b.len() > 1 && b[0].is_ascii_alphabetic() && b[1] == b':')
        || name.split(['/', '\\']).any(|p| {
            depth += match p {
                "" | "." => 0,
                ".." => -1,
                _ => 1,
            };
            depth < 0
        })
}

/// Whether an entry `name` of a zip, one with no place in the folder, has more wrong with it than a name Windows
/// cannot hold: it leaves the folder, or a part of it is a drive or a `..`, also one that Windows makes out of `.. `.
fn strays(name: &str) -> bool {
    let up = |p: &str| p.starts_with("..") && p.trim_end_matches(['.', ' ']).is_empty();
    leaves(name) || name.split(['/', '\\']).any(|p| leaves(p) || p.split(':').any(up))
}

/// A zip that cannot be read: the disk's error as it is (a file another program holds is exit code 3), and
/// anything else is the zip's own mistake.
fn zip_error(e: zip::result::ZipError) -> anyhow::Error {
    match e {
        zip::result::ZipError::Io(e) if e.raw_os_error().is_some() => anyhow::Error::new(e).context("reading the zip"),
        _ => anyhow!(DAMAGED),
    }
}

const DAMAGED: &str = "this zip is damaged, or its download stopped early: download it again";

/// What the file `p` is, which does not open as a zip, and what to do about it.
fn not_a_zip(p: &Path) -> Result<String> {
    use std::io::Read;
    let mut b = Vec::new();
    std::fs::File::open(p).and_then(|f| f.take(256).read_to_end(&mut b)).with_context(|| format!("reading {}", p.display()))?;
    let text = String::from_utf8_lossy(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&b)).trim_start().to_ascii_lowercase();
    Ok(match () {
        _ if b.is_empty() => "this file is empty, so its download did not finish: download it again".into(),
        _ if b.starts_with(b"PK") => DAMAGED.into(),
        _ if b.starts_with(b"Rar!") || b.starts_with(b"7z\xBC\xAF") => format!("this is a {} file, not a zip: unpack it with 7-Zip, make a zip of what was in it, and install that", if b[0] == b'R' { ".rar" } else { ".7z" }),
        _ if b.starts_with(b"MZ") => "this is a program or a plugin (.exe, .dll or .asi), not a mod for vicerpf: an .asi plugin needs ViceHook, so follow the steps on the mod's page".into(),
        _ if b.starts_with(b"9FPR") => "this is one of the game's archives (.rpf), not a mod for vicerpf: install the zip the mod came in, or follow the steps on the mod's page".into(),
        _ if text.starts_with("<!doctype html") || text.starts_with("<html") => "this is a web page, not a zip: open the mod's page in your browser and use its download button".into(),
        _ if text.starts_with('{') => "this is one file out of a mod, not the mod: install the zip or the folder it came in".into(),
        _ => "this is not a zip file: install the zip you downloaded, or the folder you unpacked it to".into(),
    })
}

/// The mod folder in an unpacked zip.
pub(crate) fn mod_in(dir: &Path) -> Result<PathBuf> {
    find_mod(dir, "zip")
}

/// The mod folder in `dir` (a `what`: "zip" or "folder"): `dir` itself, its `data\` (a ViceHook package,
/// vicemod.json), its one top folder or that one's `data\`; else the only folder deeper down that is a mod. A
/// folder with a `vicerpf-mod.json` goes before another tool's package, but for one at the top or in the one top
/// folder. With none, or more than one, the error says what is there and what to do.
fn find_mod(dir: &Path, what: &str) -> Result<PathBuf> {
    let found = match search(dir, what)? {
        Ok(p) => return Ok(p),
        Err(found) => found,
    };
    ensure!(!found.cut, too_big(what));
    let ending = |x: &[&str]| found.files.iter().filter(|f| x.iter().any(|x| f.to_ascii_lowercase().ends_with(x))).cloned().collect::<Vec<_>>();
    let named = |n: &str| found.files.iter().any(|f| f.eq_ignore_ascii_case(n));
    let (zips, packed, rpfs) = (ending(&[".zip"]), ending(&[".rar", ".7z"]), ending(&[".rpf"]));
    let own = if what == "folder" { "; if it is your own mod, `vicerpf mod init` writes that file" } else { "" };
    if named("assembly.xml") {
        bail!("this is an OpenIV package, made for an older game: it does not work in GTA VI");
    }
    if named("vicemod.json") || !ending(&[".asi", ".lua"]).is_empty() {
        bail!("this is a mod for ViceHook, not for vicerpf: follow the steps on the mod's page to put it in your launcher's mods folder");
    }
    if !zips.is_empty() {
        let (it, one) = if zips.len() == 1 { ("it", "that") } else { ("them", "the one you want") };
        bail!("this {what} is not the mod, it has {} in it: take {it} out and install {one}", some(&zips));
    }
    if !packed.is_empty() {
        bail!("this {what} is not the mod, it has {} in it: unpack that with 7-Zip, make a zip of what was in it, and install that", some(&packed));
    }
    if !rpfs.is_empty() {
        bail!("this {what} has whole game archives in it ({}), which vicerpf does not install: follow the steps on the mod's page{own}", some(&rpfs));
    }
    ensure!(!found.files.is_empty(), "this {what} is empty: download the mod again");
    bail!("there is no mod for vicerpf in this {what} (no {MANIFEST}): check on the mod's page that this is the right file, and which tool it is for{own}");
}

/// `mod check` of the folder `dir`: the mod `find_mod` finds there, else `dir` itself, which an author checks
/// before it has a manifest.
pub(crate) fn mod_or_self(dir: &Path) -> Result<PathBuf> {
    Ok(search(dir, "folder")?.unwrap_or_else(|_| dir.to_path_buf()))
}

fn some(v: &[String]) -> String {
    v.iter().take(3).cloned().collect::<Vec<_>>().join(", ") + if v.len() > 3 { ", ..." } else { "" }
}

fn too_big(what: &str) -> String {
    let then = if what == "zip" { "unpack it, make a zip of the mod's own folder, and install that" } else { "give the mod's own folder instead" };
    format!("this {what} holds too many files or folders to look through all of it for the mod: {then}")
}

/// The one mod in `dir`, or what is there when there is none. More than one is an error, and so is one with a part
/// of `dir` not looked at, which can hold another. A package vicerpf installs that is `dir` or its one top folder is
/// the mod, whatever is in it. Others count only when there is no `vicerpf-mod.json`, and one vicerpf cannot install
/// only when there is nothing else: its own error says why.
fn search(dir: &Path, what: &str) -> Result<std::result::Result<PathBuf, Found>> {
    let tops: Vec<PathBuf> = std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?.filter_map(|e| e.ok()).filter(|e| !system_made(&e.file_name().to_string_lossy())).map(|e| e.path()).collect();
    let mut places = vec![dir.to_path_buf(), dir.join("data")];
    if let [one] = tops.as_slice() {
        places.extend([one.clone(), one.join("data")]);
    }
    let package = |p: &Path| crate::foreign::kind(p).is_some_and(|k| !refused(k));
    // every other one is a `data\`
    if let Some((_, p)) = places.iter().enumerate().find(|(i, p)| p.join(MANIFEST).is_file() || (i % 2 == 0 && package(p))) {
        return Ok(Ok(p.clone()));
    }
    let mut found = Found::default();
    look(dir, 32, false, &mut found);
    // a package is one mod, whatever is in it, but for a vicerpf-mod.json: looked for on its own, so that a package
    // with many files still installs
    let mut under = Found::default();
    found.packages.iter().for_each(|p| look(p, 32, true, &mut under));
    found.mods.append(&mut under.mods);
    if found.mods.is_empty() {
        if let Some(p) = places.iter().find(|p| found.packages.contains(p)) {
            return Ok(Ok(p.clone()));
        }
        found.mods = std::mem::take(&mut found.packages);
        if found.mods.is_empty() {
            // `look` does not follow links, and one of the places can be one
            if let Some(p) = found.refused.take().or_else(|| places.into_iter().find(|p| crate::foreign::kind(p).is_some())) {
                return Ok(Ok(p));
            }
        }
    } else {
        found.cut |= under.cut;
    }
    if found.mods.len() > 1 {
        let names: Vec<String> = found.mods.iter().map(|m| m.strip_prefix(dir).unwrap_or(m).to_string_lossy().replace('\\', "/")).collect();
        bail!("there are {} mods in this {what} ({}): make a zip of each one's folder and install them one at a time", names.len(), some(&names));
    }
    ensure!(found.mods.is_empty() || !found.cut, too_big(what));
    Ok(found.mods.pop().ok_or(found))
}

/// Files and folders a system adds on its own, to a folder or to a zip it makes (`__MACOSX`).
fn system_made(name: &str) -> bool {
    name.eq_ignore_ascii_case("__MACOSX") || SYSTEM_FILES.iter().any(|s| name.eq_ignore_ascii_case(s))
}

/// What `look` finds: the mod folders, other tools' packages, and the names of the files outside them.
#[derive(Default)]
struct Found {
    /// with a vicerpf-mod.json
    mods: Vec<PathBuf>,
    /// of other tools, that vicerpf installs
    packages: Vec<PathBuf>,
    /// the first of a tool whose packages it cannot install
    refused: Option<PathBuf>,
    files: Vec<String>,
    seen: usize,
    /// a part was not looked at
    cut: bool,
}

/// The most entries `look` goes through (few in the tests, which make that many).
const LOOK: usize = if cfg!(test) { 200 } else { 20_000 };

/// Whether vicerpf has no installer for a package of this `foreign::kind`.
fn refused(kind: &str) -> bool {
    matches!(kind, "Keystone mod.json" | "HorizonMods pack")
}

/// Looks `depth` folders down, not through links, and at `LOOK` entries at most: the folder may be all of Downloads.
/// `package`: in another tool's package, where only a vicerpf-mod.json counts.
fn look(dir: &Path, depth: usize, package: bool, found: &mut Found) {
    if dir.join(MANIFEST).is_file() {
        found.mods.push(dir.to_path_buf());
        return;
    }
    match crate::foreign::kind(dir).filter(|_| !package) {
        Some(k) if refused(k) => {
            found.refused.get_or_insert_with(|| dir.to_path_buf());
        }
        Some(_) => return found.packages.push(dir.to_path_buf()),
        None => {}
    }
    let mut all: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().collect();
    all.sort_by_key(|e| e.file_name());
    for e in all {
        let name = e.file_name().to_string_lossy().into_owned();
        found.seen += 1;
        if found.seen > LOOK {
            found.cut = true;
            return;
        }
        match e.file_type() {
            _ if system_made(&name) => {}
            Ok(t) if t.is_dir() && depth > 0 => look(&e.path(), depth - 1, package, found),
            Ok(t) if t.is_dir() => found.cut = true,
            Ok(t) if t.is_file() => found.files.push(name),
            _ => {}
        }
    }
}

/// For `mod live` into the mods folder `root`: the installed mods' files in load order, which it packs
/// before its own, and the folder's lock, held until its archives are packed and tracked.
pub fn installed(root: &Path) -> Result<(Lock, Vec<(String, PathBuf)>)> {
    let lock = lock(root)?;
    let mut st = State::load(root)?;
    st.tidy(true)?;
    Ok((lock, mod_files(&st, None)))
}

/// For `mod live` of `src`: the archives it wrote under `root`'s rpf are listed as deployed, so that the
/// next deploy (its own when it stops, or an install, uninstall or redeploy) rebuilds or removes them,
/// and `mod list` says that they hold the live folder's edits.
pub fn track(_held: &Lock, root: &Path, game: &Path, src: &Path, rels: &[String]) -> Result<()> {
    let mut st = State::load(root)?;
    st.built_for = game_build(game)?;
    st.live = Some(src.display().to_string());
    for r in rels {
        if !holds(&st.deployed, r) {
            st.deployed.push(r.clone());
        }
    }
    st.save()
}

/// For `diff --mods`: a line for each installed mod that changes an entry `d` (an update) changed or
/// removed, saying what to do (on stderr, and for the changelog file).
pub fn affected(root: &Path, d: &crate::package::Diff, exts: &[String]) -> Result<Vec<String>> {
    let lines: Vec<String> = hit_by(&State::load(root)?, d, exts).into_iter().map(|(m, t, k)| format!("mod {m}: {t} was {k} by the update: the mod needs checking (`vicerpf mod check`), then `vicerpf mod redeploy`")).collect();
    for l in &lines {
        eprintln!("{l}");
    }
    Ok(lines)
}

/// (mod, entry, "changed" or "removed") for each entry of `d` a mod's files change. A file whose path is
/// one of the update's own entries (the game's `dlclist.xml`) names it whole, whatever its extension, as
/// modpack::rebuild takes it; any other file is a converted form of the entry `target` gives.
fn hit_by(st: &State, d: &crate::package::Diff, exts: &[String]) -> Vec<(String, String, &'static str)> {
    let lower: BTreeMap<String, &str> = d.changed.iter().map(|(o, _)| (o.path.to_ascii_lowercase(), "changed")).chain(d.removed.iter().map(|r| (r.path.to_ascii_lowercase(), "removed"))).collect();
    let mut out = Vec::new();
    for m in &st.mods {
        let mut seen = std::collections::BTreeSet::new();
        for f in m["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let t = if lower.contains_key(&f.to_ascii_lowercase()) { f.to_string() } else { target(f, exts) };
            if let Some(k) = lower.get(&t.to_ascii_lowercase()) {
                if seen.insert(t.clone()) {
                    out.push((State::name(m).to_string(), t, *k));
                }
            }
        }
    }
    out
}

/// The reads of VIctory's DirectStorage request log (`F <id> <path>` names a file, `R <queue> <kind> <id>
/// <offset> <size> ...` is a request), as (the file's path as the title names it, start, end).
fn dstorage_reads(log: &Path) -> Result<Vec<(String, u64, u64)>> {
    let text = std::fs::read_to_string(log).with_context(|| format!("reading {}", log.display()))?;
    let mut files = std::collections::HashMap::new();
    let mut out = Vec::new();
    for l in text.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        match f[..] {
            ["F", id, path, ..] => {
                files.insert(id.to_string(), path.to_string());
            }
            ["R", _, _, id, off, size, ..] => {
                if let (Some(p), Ok(off), Ok(size)) = (files.get(id), off.parse::<u64>(), size.parse::<u64>()) {
                    out.push((p.clone(), off, off + size));
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// A title path (`G:\\.\\data\\ttdb\\ui\\ttdb_ui.ttpf`) as a path under the package (`data/ttdb/ui/ttdb_ui.ttpf`).
fn title_rel(p: &str) -> String {
    let p = p.replace('\\', "/");
    let p = p.split_once(':').map_or(p.as_str(), |x| x.1);
    p.split('/').filter(|s| !s.is_empty() && *s != ".").collect::<Vec<_>>().join("/")
}

/// `mod reads`: from the loader's log (reads of the rebuilt files) and, with `dstorage`, VIctory's request
/// log, the entries and store textures the game read, and which of them mods changed.
pub fn reads(ctx: &Ctx, game: &Path, root: &Path, dstorage: Option<&Path>, all: bool) -> Result<()> {
    use vicerpf_core::rpf::Archive;
    let rpf = root.join("rpf");
    let mut by: BTreeMap<String, Vec<(u64, u64)>> = BTreeMap::new();
    let log = root.join("vicerpf_mods.log");
    match std::fs::read_to_string(&log) {
        Ok(text) => {
            for l in text.lines() {
                let Some(rest) = l.strip_prefix("read ") else { continue };
                let mut it = rest.rsplitn(3, ' ');
                let (len, off, path) = (it.next(), it.next(), it.next());
                let parse = |s: Option<&str>, p: &str| s.and_then(|s| s.strip_prefix(p)).and_then(|h| u64::from_str_radix(h.trim_start_matches("0x").trim_start_matches("0X"), 16).ok());
                if let (Some(len), Some(off), Some(path)) = (parse(len, "+"), parse(off, ""), path) {
                    let p = Path::new(path);
                    let rel = p.strip_prefix(&rpf).unwrap_or(p).to_string_lossy().replace('\\', "/");
                    by.entry(rel).or_default().push((off, off + len));
                }
            }
        }
        Err(e) if dstorage.is_none() => return Err(e).with_context(|| format!("reading {}", log.display())),
        Err(_) => {}
    }
    if let Some(d) = dstorage {
        for (p, lo, hi) in dstorage_reads(d)? {
            let rel = title_rel(&p);
            if rpf.join(&rel).is_file() {
                by.entry(rel).or_default().push((lo, hi));
            }
        }
    }
    ensure!(!by.is_empty(), "no reads of rebuilt archives in {}{} (an older loader, or the game read none)", log.display(), dstorage.map(|d| format!(" or {}", d.display())).unwrap_or_default());
    for (rel, ranges) in by {
        let p = rpf.join(&rel);
        if rel.to_ascii_lowercase().ends_with(".ttpf") {
            let st = crate::ttpf::Store::open(&p)?;
            let orig = crate::ttpf::Store::open(&game.join(&rel)).ok();
            let orig_spans: BTreeMap<u64, std::ops::Range<u64>> = orig.as_ref().map(|o| o.spans().into_iter().collect()).unwrap_or_default();
            // the mods' own file names for their textures, then the name list
            let st_mods = State::load(root).map(|s| s.mods).unwrap_or_default();
            let named: BTreeMap<u64, String> = st_mods
                .iter()
                .flat_map(|m| m["files"].as_array().into_iter().flatten().filter_map(Value::as_str))
                .filter_map(|f| crate::ttpf::split(f).filter(|(s, _)| s.eq_ignore_ascii_case(&rel)).map(|(_, file)| file.rsplit_once('.').map_or(file, |x| x.0)))
                .map(|stem| (crate::ttpf::key(stem), stem.to_string()))
                .collect();
            let name = |h: u64| named.get(&h).map(String::as_str).or(ctx.names.get(h)).map_or_else(|| format!("{h:016x}"), |n| format!("{n} ({h:016x})"));
            let mut read = 0;
            let mut lines = Vec::new();
            for (h, span) in st.spans() {
                let hits: Vec<&(u64, u64)> = ranges.iter().filter(|&&(lo, hi)| lo < span.end && hi > span.start).collect();
                if hits.is_empty() {
                    continue;
                }
                read += 1;
                let bytes = |path: &Path, r: &std::ops::Range<u64>| -> Result<Vec<u8>> {
                    use std::io::{Read, Seek};
                    let mut f = std::fs::File::open(path)?;
                    f.seek(std::io::SeekFrom::Start(r.start))?;
                    let mut b = vec![0; (r.end - r.start) as usize];
                    f.read_exact(&mut b)?;
                    Ok(b)
                };
                let how = match orig_spans.get(&h) {
                    None => "added",
                    Some(o) if bytes(&p, &span)? != bytes(&game.join(&rel), o)? => "replaced",
                    Some(_) => continue,
                };
                let at: Vec<String> = hits.iter().map(|&&(lo, hi)| format!("0x{lo:x}+0x{:x}", hi - lo)).collect();
                lines.push(format!("  changed ({how}), read: {} at 0x{:x}..0x{:x}, {} requests: {}", name(h), span.start, span.end, hits.len(), at.join(" ")));
            }
            println!("{rel}: {} reads, {read} textures read, {} of them changed by mods", ranges.len(), lines.len());
            for l in lines {
                println!("{l}");
            }
            continue;
        }
        let a = Archive::open(&ctx.exe, &p)?;
        let orig = Archive::open(&ctx.exe, &game.join(&rel)).ok();
        let mut out = Vec::new();
        walk_reads(ctx, &a, orig.as_ref(), &ranges, &mut out)?;
        let changed = out.iter().filter(|o| o.1).count();
        println!("{rel}: {} reads, {} entries read, {changed} of them changed by mods", ranges.len(), out.len());
        for (name, changed) in out.iter().filter(|o| o.1 || all) {
            println!("  {}read: {name}", if *changed { "changed, " } else { "" });
        }
    }
    Ok(())
}

fn walk_reads(ctx: &Ctx, a: &vicerpf_core::rpf::Archive, orig: Option<&vicerpf_core::rpf::Archive>, ranges: &[(u64, u64)], out: &mut Vec<(String, bool)>) -> Result<()> {
    for e in &a.entries {
        let (s, t) = (a.base + e.offset, a.base + e.offset + e.stored);
        if !ranges.iter().any(|&(lo, hi)| lo < t && hi > s) {
            continue;
        }
        let o = orig.and_then(|o| o.entries.iter().find(|x| x.name == e.name && x.ty == e.ty));
        if a.is_archive(e) {
            let inner = a.nested(&ctx.exe, e, &ctx.name(e))?;
            let inner_orig = match (orig, o) { (Some(oa), Some(oe)) => oa.nested(&ctx.exe, oe, &ctx.name(oe)).ok(), _ => None };
            walk_reads(ctx, &inner, inner_orig.as_ref(), ranges, out)?;
            continue;
        }
        // an entry written in place keeps its size and digest: its stored bytes tell
        let changed = match (orig, o) {
            (Some(oa), Some(o)) => o.size != e.size || o.digest != e.digest || o.stored != e.stored || oa.read_raw(o)? != a.read_raw(e)?,
            _ => true,
        };
        out.push((format!("{}/{}", a.label, ctx.name(e)), changed));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// VIctory's request log: files by id, requests by file, offset and size; title paths as package paths.
    #[test]
    fn a_dstorage_log_gives_the_reads_of_each_file() {
        let log = std::env::temp_dir().join(format!("vicerpf-dslog-{}.log", std::process::id()));
        std::fs::write(&log, "M\t1\t5\nF\t19f\tG:\\.\\data\\ttdb\\ui\\ttdb_ui.ttpf\nR\t16\t3\t19f\t274246336\t17978\t65536\t1\t0\nR\t16\t3\tnope\t1\t2\t3\nF\t1a0\tG:\\data.rpf\nR\t16\t5\t1a0\t4096\t512\t512\n").unwrap();
        let r = dstorage_reads(&log).unwrap();
        assert_eq!(r, [("G:\\.\\data\\ttdb\\ui\\ttdb_ui.ttpf".to_string(), 274246336, 274246336 + 17978), ("G:\\data.rpf".to_string(), 4096, 4608)]);
        assert_eq!(title_rel(&r[0].0), "data/ttdb/ui/ttdb_ui.ttpf");
        assert_eq!(title_rel(&r[1].0), "data.rpf");
        let _ = std::fs::remove_file(log);
    }

    /// A refusal is tried again until it passes; any other error comes back at once.
    #[test]
    fn a_game_without_appxmanifest_is_named_by_its_exe() {
        let d = std::env::temp_dir().join(format!("vicerpf-build-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let mut exe = vec![0u8; 0x100];
        exe[..2].copy_from_slice(b"MZ");
        exe[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        exe[0x80..0x84].copy_from_slice(b"PE\0\0");
        exe[0x88..0x8C].copy_from_slice(&1794606036u32.to_le_bytes());
        std::fs::write(d.join("game_win64_master.exe"), &exe).unwrap();
        assert_eq!(game_build(&d).unwrap(), "pe-1794606036");
        std::fs::write(d.join("appxmanifest.xml"), r#"<Package><Identity Name="x" Version="1.0.2.1" /></Package>"#).unwrap();
        assert_eq!(game_build(&d).unwrap(), "1.0.2.1");
        std::fs::remove_dir_all(&d).unwrap();
        let e = format!("{:#}", game_build(&std::env::temp_dir().join("vicerpf-no-such-game")).err().unwrap());
        assert!(e.contains("reading"), "{e}");
    }

    #[test]
    fn a_refused_rename_is_tried_again() {
        use std::io::{Error, ErrorKind};
        let mut calls = 0;
        let r = patiently(|| { calls += 1; if calls < 3 { Err(Error::from(ErrorKind::PermissionDenied)) } else { Ok(calls) } });
        assert_eq!(r.unwrap(), 3);
        let mut calls = 0;
        let r: std::io::Result<()> = patiently(|| { calls += 1; Err(Error::from(ErrorKind::NotFound)) });
        assert_eq!((r.unwrap_err().kind(), calls), (ErrorKind::NotFound, 1));
    }

    /// The loader is copied into a mods folder that does not exist yet, and the warning goes away.
    #[test]
    fn the_loader_is_copied_into_the_mods_folder() {
        let d = std::env::temp_dir().join(format!("vicerpf-loader-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let from = d.join("built.dll");
        std::fs::write(&from, b"MZ loader").unwrap();
        let root = d.join("mods").join("sub");
        let w = loader_missing(&root).unwrap();
        assert!(w.contains(&root.display().to_string()) && !w.contains("release zip holds"));
        let to = install_loader(&root, &from).unwrap();
        assert_eq!(to, root.join("vicerpf_mods.dll"));
        assert_eq!(std::fs::read(&to).unwrap(), b"MZ loader");
        assert!(loader_missing(&root).is_none());
        assert!(install_loader(&root, &d.join("none.dll")).is_err());
        // --from replaces it and says so; nothing is asked or downloaded
        std::fs::write(&from, b"MZ loader 2").unwrap();
        loader(&root, Some(&from), false).unwrap();
        assert_eq!(std::fs::read(root.join("vicerpf_mods.dll")).unwrap(), b"MZ loader 2");
        assert!(loader(&root, Some(&d.join("none.dll")), true).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// A download is kept only when its SHA-256 is the pinned one.
    #[test]
    fn only_the_pinned_loader_is_taken() {
        let abc = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(pinned(b"abc".to_vec(), abc).unwrap(), b"abc");
        assert_eq!(pinned(b"abc".to_vec(), &abc.to_uppercase()).unwrap(), b"abc");
        assert!(format!("{:#}", pinned(b"abd".to_vec(), abc).unwrap_err()).contains("not written"));
        assert!(LOADER_URL.starts_with("https://github.com/0x000NULL/vicerpf-modloader/releases/download/"));
    }

    #[test]
    fn files_name_the_entries_they_change() {
        assert_eq!(target("data.rpf/data/lang/american_final.rpf/global.json", &[]), "data.rpf/data/lang/american_final.rpf/global");
        assert_eq!(target("data.rpf/ui/x.ztd/tex_a.png", &[]), "data.rpf/ui/x.ztd");
        assert_eq!(target("data.rpf/ui/x.ztd/tex_a.dds", &[]), "data.rpf/ui/x.ztd");
        assert_eq!(target("audio.rpf/sfx/a.rpf/640c6721c3a9c4a4/001_ca81e8bd.opus", &[]), "audio.rpf/sfx/a.rpf/640c6721c3a9c4a4");
        assert_eq!(target("common.rpf/data/version.txt", &[]), "common.rpf/data/version.txt");
        assert_eq!(target("data/ttdb/ui/ttdb_ui.ttpf/filter_story.png", &[]), "data/ttdb/ui/ttdb_ui.ttpf");
    }

    /// A path that names an entry itself is a whole file, whatever its extension: two mods replacing one
    /// .xml entry do not merge, and the entry keeps its .xml in the report.
    #[test]
    fn a_whole_file_with_a_converted_extension_is_a_whole_file() {
        let f = "common.rpf/data/water.xml";
        let mods = ["xa", "xb"].map(|n| json!({ "name": n, "files": [f] })).to_vec();
        let st = State { mods, ..State::default() };
        let c = conflicts(&st, &|p| Ok(p == f), &[]).unwrap();
        assert_eq!(c[f], vec![("xa".to_string(), false), ("xb".to_string(), false)]);
        assert_eq!(outcome(&c[f]), "xb's whole file replaces what the mods before it did");
        assert!(conflicts(&st, &|_| Ok(false), &[]).unwrap().contains_key("common.rpf/data/water"));
    }

    /// A mod that ships a whole file and an edit of one entry is listed as both, in file order.
    #[test]
    fn a_mod_with_a_whole_file_and_an_edit_is_listed_as_both() {
        let mods = vec![json!({ "name": "xa", "files": ["a.rpf/t", "a.rpf/t.json"] }), json!({ "name": "xb", "files": ["a.rpf/t.json"] })];
        let st = State { mods, ..State::default() };
        let c = conflicts(&st, &|_| Ok(false), &[]).unwrap();
        assert_eq!(outcome(&c["a.rpf/t"]), "xa's whole file is the entry; the edits of xa, xb are applied on top of it");
    }

    /// `diff --mods` names a mod whose file is the game's own .xml entry; it used to strip the extension.
    #[test]
    fn diff_names_a_mod_that_replaces_an_xml_entry() {
        use crate::package::{Diff, Row};
        let row = |p: &str| Row { path: p.into(), size: 1, stored: 1, digest: None };
        let d = Diff { added: Vec::new(), removed: Vec::new(), changed: vec![(row("common.rpf/data/dlclist.xml"), row("common.rpf/data/dlclist.xml")), (row("a.rpf/t"), row("a.rpf/t"))] };
        let mods = vec![json!({ "name": "xa", "files": ["common.rpf/data/dlclist.xml", "a.rpf/t.json", "a.rpf/other.json"] })];
        let st = State { mods, ..State::default() };
        let h = hit_by(&st, &d, &[]);
        let got: Vec<_> = h.iter().map(|h| h.1.as_str()).collect();
        assert_eq!(got, ["common.rpf/data/dlclist.xml", "a.rpf/t"]);
    }

    /// VIctory's rule for its home: VICTORY_HOME when set, else %LOCALAPPDATA%\victory.
    #[test]
    fn the_mods_folder_follows_victory_home() {
        let s = |x: &str| Some(std::ffi::OsString::from(x));
        assert_eq!(root_from(s("E:/vh"), s("C:/l")).unwrap(), Path::new("E:/vh").join("mods"));
        assert_eq!(root_from(s(""), s("C:/l")).unwrap(), Path::new("C:/l").join("victory").join("mods"));
        assert_eq!(root_from(None, s("C:/l")).unwrap(), Path::new("C:/l").join("victory").join("mods"));
        assert!(root_from(None, None).is_err());
    }

    /// Each layer's mods folder, as ViceHook's install.ps1 finds them.
    #[test]
    fn each_layer_has_its_mods_folder() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|p| p.0 == k).map(|p| std::ffi::OsString::from(p.1))
        };
        let l = env(&[("LOCALAPPDATA", "C:/l")]);
        assert_eq!(layer_root(Layer::Victory, &l).unwrap(), Path::new("C:/l").join("victory").join("mods"));
        assert_eq!(layer_root(Layer::Larp, &l).unwrap(), Path::new("C:/l").join("larp").join("mods"));
        assert_eq!(layer_root(Layer::Darner, &l).unwrap(), Path::new("C:/l").join("darner").join("mods"));
        assert!(layer_root(Layer::Vodka, &l).is_err(), "VODKA's folder is beside vodka.exe: --mods");
        let set = env(&[("LOCALAPPDATA", "C:/l"), ("DARNER_HOME", "D:/d"), ("LARP_MODS_DIR", "E:/v/mods"), ("VICTORY_HOME", "F:/vh")]);
        assert_eq!(layer_root(Layer::Darner, &set).unwrap(), Path::new("D:/d").join("mods"));
        assert_eq!(layer_root(Layer::Vodka, &set).unwrap(), Path::new("E:/v/mods"));
        assert_eq!(layer_root(Layer::Victory, &set).unwrap(), Path::new("F:/vh").join("mods"));
        assert_eq!(layer_root(Layer::Larp, &set).unwrap(), Path::new("C:/l").join("larp").join("mods"));
        assert!(layer_root(Layer::Larp, env(&[])).is_err());
    }

    /// Manifest paths and mod names that would leave the mods folder, or be another folder's alias, are refused.
    #[test]
    fn hostile_manifest_paths_and_names_are_refused() {
        for bad in [r"\planted\payload.txt", "/etc/x", "../x", "a/../../x", "C:x", r"C:\x", "a\\b", "./a", "a//b", "", "a/./b", "x:ads", "common.rpf./data/x.xml", "common.rpf /data/x.xml", "common.rpf/data/x.xml.", "a/con.xml", "a/b?"] {
            assert!(!plain(bad), "{bad}");
        }
        assert!(plain("common.rpf/data/timecycle/w_fog.xml") && plain("data/ttdb/ui/ttdb_ui.ttpf/filter_story.png"));
        for bad in ["x.", "x ", "CON", "nul", "com1", "LPT9", ".x", "a/b", "a:b", ""] {
            assert!(check_name(bad).is_err(), "{bad}");
        }
        for good in ["x", "my-mod 2", "v1.0_final"] {
            check_name(good).unwrap();
        }
    }

    /// Paths that differ only in case are one entry for conflicts; a plugin's converted file is its entry.
    #[test]
    fn case_variants_and_plugin_files_conflict() {
        let mods = vec![json!({ "name": "a", "files": ["common.rpf/data/w_fog.xml"] }), json!({ "name": "b", "files": ["COMMON.RPF/data/W_FOG.xml"] })];
        let st = State { mods, ..State::default() };
        let c = conflicts(&st, &|_| Ok(true), &[]).unwrap();
        assert_eq!(c["common.rpf/data/w_fog.xml"], vec![("a".to_string(), false), ("b".to_string(), false)]);
        let mods = vec![json!({ "name": "a", "files": ["common.rpf/data/tune/c.meta.lf"] }), json!({ "name": "b", "files": ["common.rpf/data/tune/c.meta"] })];
        let st = State { mods, ..State::default() };
        assert!(conflicts(&st, &|_| Ok(false), &[]).unwrap().is_empty());
        let c = conflicts(&st, &|f| Ok(f == "common.rpf/data/tune/c.meta"), &["lf".to_string()]).unwrap();
        assert_eq!(outcome(&c["common.rpf/data/tune/c.meta"]), "b's whole file replaces what the mods before it did");
        assert!(holds(&["COMMON.RPF".to_string()], "common.rpf") && !holds(&["common.rpf".to_string()], "data.rpf"));
        assert_eq!(target("data.rpf/UI/X.ZTD/TEX.PNG", &[]), "data.rpf/UI/X.ZTD");
    }

    /// A text table's JSON named as before the second extension table (`global.json`) and as now
    /// (`global.zldbmt.json`) is one entry: one conflict, in load order; two entries of one stem stay two.
    #[test]
    fn a_name_with_and_without_its_extension_is_one_entry() {
        let t = "data.rpf/data/lang/american_final.rpf/global";
        let mods = vec![json!({ "name": "a", "files": [format!("{t}.zldbmt.json")] }), json!({ "name": "b", "files": [format!("{t}.json")] }), json!({ "name": "c", "files": [format!("{t}.zldbmt.json")] })];
        let types = ["ztd", "zmap", "ztyp", "zldbmt"].map(String::from).to_vec();
        let st = State { mods, types: types.clone(), ..State::default() };
        let c = conflicts(&st, &|_| Ok(false), &[]).unwrap();
        assert_eq!(c.keys().collect::<Vec<_>>(), [&format!("{t}.zldbmt")]);
        assert_eq!(c[&format!("{t}.zldbmt")].iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert_eq!(outcome(&c[&format!("{t}.zldbmt")]), "their edits merge; c wins where two change the same thing");
        let mods = vec![json!({ "name": "a", "files": ["a.rpf/m.zmap.xml"] }), json!({ "name": "b", "files": ["a.rpf/m.ztyp.xml"] })];
        assert!(conflicts(&State { mods, types: types.clone(), ..State::default() }, &|_| Ok(false), &[]).unwrap().is_empty());
        // an extension that is no entry type's names another entry (`c.meta.lf` is not `c.meta`)
        let mods = vec![json!({ "name": "a", "files": ["a.rpf/c.meta.lf"] }), json!({ "name": "b", "files": ["a.rpf/c.meta"] })];
        assert!(conflicts(&State { mods, types, ..State::default() }, &|_| Ok(false), &[]).unwrap().is_empty());
    }

    /// A synthetic game: appxmanifest.xml, a.rpf with hello.txt, b.rpf with a text table `lang`.
    fn game(ctx: &Ctx, dir: &Path) -> PathBuf {
        use crate::modpack::tests::archive;
        use vicerpf_core::rpf::{COL_LOC, COL_NAME};
        let g = dir.join("game");
        std::fs::create_dir_all(&g).unwrap();
        std::fs::write(g.join("appxmanifest.xml"), r#"<Package><Identity Name="x" Version="1.0.2.1" /></Package>"#).unwrap();
        archive(ctx, &g.join("a.rpf"), &[(COL_LOC, 24), (COL_NAME, 8)], vec![("hello.txt", None, b"hello".to_vec()), ("w.xml", None, b"<w/>".to_vec())]);
        archive(ctx, &g.join("b.rpf"), &[(COL_LOC, 24), (COL_NAME, 8)], vec![("lang", None, crate::texttable::tests::table())]);
        g
    }

    /// A mod folder `name` with `files` (path, contents) and its manifest.
    fn a_mod(dir: &Path, name: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let d = dir.join(format!("src-{name}"));
        for (p, b) in files {
            std::fs::create_dir_all(d.join(p).parent().unwrap()).unwrap();
            std::fs::write(d.join(p), b).unwrap();
        }
        let list: Vec<&str> = files.iter().map(|f| f.0).collect();
        write_json(&d.join(MANIFEST), &json!({ "name": name, "build": "1.0.2.1", "files": list })).unwrap();
        d
    }

    /// Every file under `d` with its bytes.
    /// Every file under `d` and its bytes; the list of archives written in place without its write times,
    /// which a rebuild of the same bytes changes.
    fn snapshot(d: &Path) -> Vec<(String, Vec<u8>)> {
        let untimed = |b: Vec<u8>| String::from_utf8_lossy(&b).lines().map(|l| l.rsplit_once('\t').map_or(l, |x| x.0).to_string() + "\n").collect::<String>().into_bytes();
        crate::modpack::files(d).unwrap_or_default().into_iter().map(|(r, p)| {
            let b = std::fs::read(&p).unwrap();
            let b = if r.ends_with(crate::modpack::SIGNED) { untimed(b) } else { b };
            (r, b)
        }).collect()
    }

    /// An install whose second archive fails changes nothing (no archive put in place, the mod not listed,
    /// no package), so the next install works; an uninstall that cannot rebuild the others changes nothing;
    /// what a stopped command left is removed by the next one; a name Windows folds into an installed
    /// one is refused; the load order a manifest asks for is given.
    #[test]
    fn an_install_is_all_or_nothing() {
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-allornothing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        install(&ctx, &g, &root, &a_mod(&dir, "m1", &[("a.rpf/hello.txt", b"from m1")]), false).unwrap();
        let before = snapshot(&root);
        assert_eq!(before.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["rpf/a.rpf", "vicerpf/lock", "vicerpf/mods.json", "vicerpf/packages/m1/a.rpf/hello.txt", "vicerpf/packages/m1/vicerpf-mod.json"]);
        let bad = a_mod(&dir, "m2", &[("a.rpf/hello.txt", b"from m2"), ("b.rpf/lang.json", b"{ not json")]);
        let e = install(&ctx, &g, &root, &bad, false).unwrap_err();
        assert!(e.is::<NotBuilt>(), "{e:#}");
        assert_eq!(snapshot(&root), before);
        // into a mods folder that was not there: still not there
        let fresh = dir.join("fresh");
        assert!(install(&ctx, &g, &fresh, &bad, false).is_err());
        assert!(!fresh.exists());
        // a stopped command's leftovers go at the next one
        std::fs::write(root.join("rpf").join("b.rpf.partial"), b"half").unwrap();
        std::fs::create_dir_all(root.join("vicerpf").join("packages").join("ghost")).unwrap();
        list(false, &root, None, &[]).unwrap();
        assert_eq!(snapshot(&root), before);
        assert!(!root.join("vicerpf").join("packages").join("ghost").exists());
        // a case variant of an installed name
        let e = install(&ctx, &g, &root, &a_mod(&dir, "M1", &[("a.rpf/hello.txt", b"x")]), false).unwrap_err();
        assert!(format!("{e:#}").contains("Windows does not tell"), "{e:#}");
        // asked for first in the load order
        let first = a_mod(&dir, "m0", &[("b.rpf/lang.json", br#"{"0x7C407083": "Edit"}"#)]);
        let mut m = read_json(&first.join(MANIFEST)).unwrap();
        m["order"] = json!(1);
        write_json(&first.join(MANIFEST), &m).unwrap();
        let a_rpf = root.join("rpf").join("a.rpf");
        let when = |p: &Path| std::fs::metadata(p).unwrap().modified().unwrap();
        let a_was = when(&a_rpf);
        install(&ctx, &g, &root, &first, false).unwrap();
        let st = State::load(&root).unwrap();
        assert_eq!(st.mods.iter().map(State::name).collect::<Vec<_>>(), ["m0", "m1"]);
        assert_eq!(st.deployed, ["a.rpf", "b.rpf"]);
        // a mod that goes into b.rpf alone leaves the a.rpf m1 made as it was
        assert_eq!(when(&a_rpf), a_was, "a.rpf was rebuilt for a mod of b.rpf");
        // a rebuild that fails changes nothing (redeploy rebuilds every archive)
        let pkg = root.join("vicerpf").join("packages").join("m0").join("b.rpf").join("lang.json");
        std::fs::write(&pkg, b"{ broken").unwrap();
        let now = snapshot(&root);
        assert!(redeploy(&ctx, &g, &root).is_err());
        assert_eq!(snapshot(&root), now);
        // an uninstall rebuilds only the archives of the mod it removes: not b.rpf, which m0's broken file goes into
        let b_rpf = root.join("rpf").join("b.rpf");
        let b_was = (when(&b_rpf), std::fs::read(&b_rpf).unwrap());
        uninstall(&ctx, &g, &root, "m1").unwrap();
        assert!(!a_rpf.exists());
        assert_eq!((when(&b_rpf), std::fs::read(&b_rpf).unwrap()), b_was);
        assert_eq!(State::load(&root).unwrap().deployed, ["b.rpf"]);
        std::fs::write(&pkg, br#"{"0x7C407083": "Edit"}"#).unwrap();
        uninstall(&ctx, &g, &root, "m0").unwrap();
        assert!(!root.exists() || snapshot(&root).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A failure after the first archive is in place puts it back: the second archive's place is taken (a
    /// folder, as a file the game holds open refuses), or the mod's name is too long for its package
    /// folder. A command stopped between putting the archives in place and saving the list is undone by the
    /// next one, `mod list` too.
    #[test]
    fn a_change_that_fails_or_stops_half_way_is_undone() {
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        install(&ctx, &g, &root, &a_mod(&dir, "m1", &[("a.rpf/hello.txt", b"from m1")]), false).unwrap();
        let before = snapshot(&root);
        std::fs::create_dir_all(root.join("rpf").join("b.rpf")).unwrap();
        std::fs::write(root.join("rpf").join("b.rpf").join("x"), b"x").unwrap();
        let both = [("a.rpf/hello.txt", &b"from m2"[..]), ("b.rpf/lang.json", br#"{"0x7C407083": "Edit"}"#)];
        let e = install(&ctx, &g, &root, &a_mod(&dir, "m2", &both), false).unwrap_err();
        assert!(e.is::<NotBuilt>(), "{e:#}");
        std::fs::remove_dir_all(root.join("rpf").join("b.rpf")).unwrap();
        assert_eq!(snapshot(&root), before);
        let long = a_mod(&dir, "long", &[("a.rpf/hello.txt", b"long")]);
        let mut m = read_json(&long.join(MANIFEST)).unwrap();
        m["name"] = json!("n".repeat(256));
        write_json(&long.join(MANIFEST), &m).unwrap();
        assert!(install(&ctx, &g, &root, &long, false).is_err());
        assert_eq!(snapshot(&root), before);
        // stopped after m2's archives were put in place and its package copied in, before the list was saved
        install(&ctx, &g, &root, &a_mod(&dir, "m2", &both), false).unwrap();
        let after = snapshot(&root);
        let mut st = State::load(&root).unwrap();
        st.mods.retain(|m| State::name(m) == "m1");
        st.deployed = vec!["a.rpf".into()];
        st.undo = vec![("a.rpf".into(), true), ("b.rpf".into(), false)];
        st.save().unwrap();
        let rpf = root.join("rpf");
        std::fs::write(modpack::aside(&rpf.join("a.rpf")), &before.iter().find(|f| f.0 == "rpf/a.rpf").unwrap().1).unwrap();
        list(false, &root, None, &[]).unwrap();
        assert_eq!(snapshot(&root), before);
        // the same with an upgrade of m1 stopped between its package's two renames
        let pkg = root.join("vicerpf").join("packages");
        std::fs::rename(pkg.join("m1"), pkg.join("m1~old")).unwrap();
        let mut st = State::load(&root).unwrap();
        st.undo = vec![("a.rpf".into(), true)];
        st.save().unwrap();
        list(false, &root, None, &[]).unwrap();
        assert_eq!(snapshot(&root), before);
        // kept: what the change kept aside goes
        std::fs::write(modpack::aside(&rpf.join("a.rpf")), b"old").unwrap();
        install(&ctx, &g, &root, &a_mod(&dir, "m2", &both), false).unwrap();
        assert_eq!(snapshot(&root), after);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// An upgrade's old copy that could not be removed stops the next change before it starts, rather
    /// than being put back over the package when that change fails.
    #[cfg(windows)]
    #[test]
    fn a_stale_old_copy_stops_the_next_change() {
        use std::os::windows::fs::OpenOptionsExt;
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-staleold-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        install(&ctx, &g, &root, &a_mod(&dir, "m1", &[("a.rpf/hello.txt", b"from m1")]), false).unwrap();
        let before = snapshot(&root);
        let old = root.join("vicerpf").join("packages").join("m1~old");
        std::fs::create_dir_all(&old).unwrap();
        // held without sharing: tidy cannot remove it
        let held = std::fs::OpenOptions::new().create(true).truncate(false).write(true).share_mode(0).open(old.join("x")).unwrap();
        let e = install(&ctx, &g, &root, &a_mod(&dir, "m1", &[("a.rpf/hello.txt", b"m1 again")]), false).unwrap_err();
        assert!(format!("{e:#}").contains("left from an earlier upgrade"), "{e:#}");
        drop(held);
        let _ = std::fs::remove_dir_all(&old);
        assert_eq!(snapshot(&root), before);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A manifest that lists a file through a link is refused: the file is not the mod folder's.
    #[cfg(unix)]
    #[test]
    fn a_listed_file_through_a_link_is_refused() {
        let dir = std::env::temp_dir().join(format!("vicerpf-maniflink-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = a_mod(&dir, "m", &[("a.rpf/hello.txt", b"x")]);
        std::fs::create_dir_all(dir.join("outside")).unwrap();
        std::fs::write(dir.join("outside/secret.txt"), b"s").unwrap();
        std::os::unix::fs::symlink(dir.join("outside"), src.join("a.rpf/j")).unwrap();
        let m = json!({ "name": "m", "build": "1.0.2.1", "files": ["a.rpf/j/secret.txt"] });
        let e = checked(&src, m).unwrap_err();
        assert!(format!("{e:#}").contains("link or junction"), "{e:#}");
        checked(&src, json!({ "name": "m", "files": ["a.rpf/hello.txt"] })).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    /// One command at a time: while one holds the folder, another change is refused and `mod list` removes
    /// nothing it is building. A mods.json of another shape is refused, not read as "nothing installed".
    #[test]
    fn one_command_at_a_time_and_a_list_of_another_shape_is_refused() {
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-lock-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        let m1 = a_mod(&dir, "m1", &[("a.rpf/hello.txt", b"from m1")]);
        install(&ctx, &g, &root, &m1, false).unwrap();
        let held = lock(&root).unwrap();
        let building = root.join("rpf").join("b.rpf.partial");
        std::fs::write(&building, b"half").unwrap();
        list(false, &root, None, &[]).unwrap();
        assert!(building.is_file());
        let e = uninstall(&ctx, &g, &root, "m1").unwrap_err();
        assert!(format!("{e:#}").contains("another vicerpf command"), "{e:#}");
        drop(held);
        std::fs::remove_file(&building).unwrap();
        let before = snapshot(&root);
        let mj = root.join("vicerpf").join("mods.json");
        let good = std::fs::read(&mj).unwrap();
        for bad in ["[1,2,3]", "{}", r#"{"mods": 1}"#] {
            std::fs::write(&mj, bad).unwrap();
            assert!(list(false, &root, None, &[]).is_err());
            assert!(install(&ctx, &g, &root, &m1, false).is_err());
            assert!(root.join("vicerpf").join("packages").join("m1").is_dir());
        }
        std::fs::write(&mj, good).unwrap();
        assert_eq!(snapshot(&root), before);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The game's own .xml shipped whole by two mods: the list says what the install said (the later one
    /// replaces), as deploy found it in the game. A mod whose files go into no archive is not installed; a
    /// file of it in no archive is not copied in. `mod init` writes no manifest it would refuse, and leaves
    /// out the system's own files. `mod live`'s archives are said until a deploy.
    #[test]
    fn what_the_list_and_the_package_hold() {
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-listed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        install(&ctx, &g, &root, &a_mod(&dir, "xa", &[("a.rpf/w.xml", b"<a/>"), ("readme.txt", b"hi")]), false).unwrap();
        install(&ctx, &g, &root, &a_mod(&dir, "xb", &[("a.rpf/w.xml", b"<b/>")]), false).unwrap();
        let st = State::load(&root).unwrap();
        assert_eq!(st.entries, ["a.rpf/w.xml"]);
        assert_eq!(st.mods[0]["files"], json!(["a.rpf/w.xml"]));
        assert!(!root.join("vicerpf").join("packages").join("xa").join("readme.txt").exists());
        let c = conflicts(&st, &|f| Ok(holds(&st.entries, f)), &[]).unwrap();
        assert_eq!(outcome(&c["a.rpf/w.xml"]), "xb's whole file replaces what the mods before it did");
        let e = install(&ctx, &g, &root, &a_mod(&dir, "loose", &[("readme.txt", b"hi")]), false).unwrap_err();
        assert!(format!("{e:#}").contains("nothing to install"), "{e:#}");
        assert!(!root.join("vicerpf").join("packages").join("loose").exists());
        track(&lock(&root).unwrap(), &root, &g, &dir.join("live"), &["a.rpf".into()]).unwrap();
        assert!(State::load(&root).unwrap().live.is_some());
        redeploy(&ctx, &g, &root).unwrap();
        assert!(State::load(&root).unwrap().live.is_none());
        let src = dir.join("init");
        std::fs::create_dir_all(src.join("a.rpf")).unwrap();
        for f in ["a.rpf/hello.txt", "a.rpf/Thumbs.db", "a.rpf/desktop.ini", "a.rpf/.DS_Store"] {
            std::fs::write(src.join(f), b"x").unwrap();
        }
        assert!(init_with(&src, json!({ "name": "ok", "build": "1.0.2.1", "order": 0 }), None).is_err());
        assert!(init_with(&src, json!({ "name": "bad name.", "build": "1.0.2.1" }), None).is_err());
        assert!(!src.join(MANIFEST).exists());
        init_with(&src, json!({ "name": "ok", "build": "1.0.2.1" }), Some(&g)).unwrap();
        assert_eq!(read_json(&src.join(MANIFEST)).unwrap()["files"], json!(["a.rpf/hello.txt"]));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_conflict_report_says_what_deploy_does() {
        let m = |l: &[(&str, bool)]| outcome(&l.iter().map(|(n, c)| (n.to_string(), *c)).collect::<Vec<_>>());
        assert_eq!(m(&[("a", true), ("b", true)]), "their edits merge; b wins where two change the same thing");
        assert_eq!(m(&[("a", true), ("b", false)]), "b's whole file replaces what the mods before it did");
        assert_eq!(m(&[("a", false), ("b", true), ("c", true)]), "a's whole file is the entry; the edits of b, c are applied on top of it");
        assert_eq!(m(&[("a", false), ("b", false), ("c", true)]), "b's whole file replaces what the mods before it did; the edits of c are applied on top of it");
    }

    /// A zip of `files` (path, contents), deflated.
    fn a_zip(path: &Path, files: &[(&str, &[u8])]) {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (n, b) in files {
            z.start_file(*n, o).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap();
    }

    /// Zips are unpacked to one temporary folder a process, so the tests that install them take turns.
    static ZIPS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    /// A zip installs as its folder does, with the mod at its top, in data\ (a ViceHook package) or in its
    /// one top folder; no copy is left behind; a zip with no manifest, or a path that leaves the folder, is
    /// refused before anything is written.
    #[test]
    fn a_zip_installs_as_its_folder_does() {
        let _turn = ZIPS.lock().unwrap_or_else(|e| e.into_inner());
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-zip-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        let m = |n: &str| serde_json::to_vec(&json!({ "name": n, "build": "1.0.2.1", "files": ["a.rpf/hello.txt"] })).unwrap();
        for (i, (man, file)) in [("vicerpf-mod.json", "a.rpf/hello.txt"), ("data/vicerpf-mod.json", "data/a.rpf/hello.txt"), ("top/vicerpf-mod.json", "top/a.rpf/hello.txt"), ("top/data/vicerpf-mod.json", "top/data/a.rpf/hello.txt")].into_iter().enumerate() {
            let z = dir.join(format!("z{i}.zip"));
            let name = format!("z{i}");
            let body = format!("from {name}");
            let manifest = m(&name);
            let mut files: Vec<(&str, &[u8])> = vec![(man, &manifest), (file, body.as_bytes())];
            if i == 1 {
                files.push(("vicemod.json", b"{}"));
            }
            a_zip(&z, &files);
            // mod check takes the zip as install does
            crate::modpack::check(&ctx, &g, &z, None).unwrap();
            install_zip(&ctx, &g, &root, &z, false).unwrap();
            assert_eq!(std::fs::read(root.join("vicerpf/packages").join(&name).join("a.rpf/hello.txt")).unwrap(), body.as_bytes());
        }
        assert!(!std::env::temp_dir().join(format!("vicerpf-zip-{}", std::process::id())).exists());
        let before = snapshot(&root);
        let z = dir.join("none.zip");
        a_zip(&z, &[("readme.txt", b"hi")]);
        assert!(format!("{:#}", install_zip(&ctx, &g, &root, &z, false).unwrap_err()).contains("no vicerpf-mod.json"));
        a_zip(&z, &[("../evil.txt", b"x"), ("vicerpf-mod.json", &m("evil"))]);
        assert!(format!("{:#}", install_zip(&ctx, &g, &root, &z, false).unwrap_err()).contains("outside the mod's own folder"));
        assert!(!std::env::temp_dir().join("evil.txt").exists());
        std::fs::write(&z, b"not a zip").unwrap();
        assert!(format!("{:#}", install_zip(&ctx, &g, &root, &z, false).unwrap_err()).contains("not a zip"));
        assert_eq!(snapshot(&root), before);
        let _ = std::fs::remove_dir_all(&dir);
    }

    const LML: &[u8] = br#"<?xml version="1.0"?><EasyInstall><Name>LML Deep</Name><Author>a</Author><Version>0.1</Version><Resources><Resource><FileReplacement><GamePath>a.rpf\hello.txt</GamePath><FilePath>bodies/hello.txt</FilePath></FileReplacement></Resource></Resources></EasyInstall>"#;

    const KEYSTONE: &[u8] = br#"{"spec":1,"id":"p"}"#;

    /// Every wrong thing given to `mod install`, and what is said: one line, what it is and what to do. The mods
    /// folder stays as it was.
    #[test]
    fn a_wrong_install_says_what_to_do() {
        let _turn = ZIPS.lock().unwrap_or_else(|e| e.into_inner());
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-wrong-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        std::fs::create_dir_all(&root).unwrap();
        let before = snapshot(&root);
        let said = |p: &Path, want: &[&str]| {
            let e = crate::explain(&install_from(&ctx, &g, &root, p, false).unwrap_err());
            assert!(want.iter().all(|w| e.contains(w)) && !e.contains('\n') && !e.contains("vicerpf-zip-"), "{}: {e}", p.display());
            // a zip is somebody else's mod
            assert!(p.is_dir() || !e.contains("your own mod"), "{e}");
            assert_eq!(snapshot(&root), before);
        };
        let m = |n: &str| serde_json::to_vec(&json!({ "name": n, "build": "1.0.2.1", "files": ["a.rpf/hello.txt"] })).unwrap();
        let (good, file) = (m("good"), ("a.rpf/hello.txt", b"hi".as_slice()));

        let check = |p: &Path| crate::modpack::check_report(&ctx, &g, p, None).map(|r| r.0);

        // not there, and the name typed without the .zip that Windows does not show
        said(&dir.join("gone.zip"), &["there is nothing at", "check the folder and the file name"]);
        a_zip(&dir.join("hidden.zip"), &[(MANIFEST, &good), file]);
        said(&dir.join("hidden"), &["hidden.zip", "add .zip to the name"]);
        for n in ["gone.zip", "hidden"] {
            assert_eq!(check(&dir.join(n)).unwrap_err().to_string(), install_from(&ctx, &g, &root, &dir.join(n), false).unwrap_err().to_string());
        }

        // files that are no zip, whatever they are called
        let whole = std::fs::read(dir.join("hidden.zip")).unwrap();
        for (i, (bytes, want)) in [
            (b"".as_slice(), ["is empty", "download it again"]),
            (b"\n<!DOCTYPE html><html>", ["web page", "download button"]),
            (b"<html><body>", ["web page", "download button"]),
            (&whole[..whole.len() / 2], ["damaged", "download it again"]),
            (b"Rar!\x1a\x07\x01\x00", ["a .rar file", "make a zip"]),
            (b"7z\xBC\xAF\x27\x1C", ["a .7z file", "make a zip"]),
            (b"MZ\x90\x00", ["program or a plugin", "ViceHook"]),
            (b"9FPR\x00\x00", ["game's archives", "mod's page"]),
            (&good, ["one file out of a mod", "install the zip or the folder"]),
            (b"hello", ["not a zip file", "install the zip you downloaded"]),
        ].into_iter().enumerate() {
            let p = dir.join(format!("file{i}.zip"));
            std::fs::write(&p, bytes).unwrap();
            said(&p, &want);
        }

        // zips that hold something else
        let z = dir.join("z.zip");
        for (files, want) in [
            (vec![("readme.txt", b"hi".as_slice())], ["no mod for vicerpf in this zip (no vicerpf-mod.json)", "which tool it is for"]),
            (vec![], ["this zip is empty", "download the mod again"]),
            (vec![("one/vicerpf-mod.json", &good), ("two/vicerpf-mod.json", &good)], ["2 mods in this zip (one, two)", "one at a time"]),
            (vec![("mod.zip", b"x"), ("readme.txt", b"x")], ["it has mod.zip in it", "take it out and install that"]),
            (vec![("a.zip", b"x"), ("b.zip", b"x")], ["it has a.zip, b.zip in it", "install the one you want"]),
            (vec![("mod.rar", b"x")], ["it has mod.rar in it", "make a zip"]),
            (vec![("x/plugin.asi", b"MZ")], ["for ViceHook", "mods folder"]),
            (vec![("vicemod.json", b"{}"), ("main.lua", b"")], ["for ViceHook", "mods folder"]),
            (vec![("assembly.xml", b"<package/>")], ["OpenIV", "does not work in GTA VI"]),
            (vec![("mods/common.rpf", b"9FPR")], ["whole game archives in it (common.rpf)", "mod's page"]),
            (vec![(MANIFEST, b"{ name: 1 }")], ["mistake in the mod itself (vicerpf-mod.json is not valid JSON", "tell its author"]),
            (vec![(MANIFEST, &good)], ["a.rpf/hello.txt is listed in vicerpf-mod.json but is not in the mod", "download it again"]),
            (vec![(MANIFEST, b"{}")], ["vicerpf-mod.json has no name", "tell its author"]),
            (vec![(MANIFEST, br#"{"name":"x"}"#)], ["vicerpf-mod.json has no list of files", "tell its author"]),
            (vec![(MANIFEST, br#"{"name":"x","files":[]}"#)], ["vicerpf-mod.json lists no files", "tell its author"]),
            (vec![(MANIFEST, br#"{"name":"x","files":["../a"]}"#)], ["not a path inside the mod folder", "tell its author"]),
            (vec![("../evil.txt", b"x"), (MANIFEST, &good)], ["outside the mod's own folder", "do not use this zip"]),
            (vec![("a/../../evil.txt", b"x"), (MANIFEST, &good)], ["outside the mod's own folder", "do not use this zip"]),
            (vec![("../aux.txt", b"x"), (MANIFEST, &good)], ["outside the mod's own folder", "do not use this zip"]),
            (vec![(MANIFEST, br#"{"name":"x","files":["a.rpf/aux.txt"]}"#), ("a.rpf/aux.txt", b"x")], ["Windows cannot hold the name \"a.rpf/aux.txt\"", "needs another name"]),
            (vec![(MANIFEST, br#"{"name":"x","files":["a.rpf/What is this?.txt"]}"#), ("a.rpf/What is this?.txt", b"x")], ["Windows cannot hold the name", "needs another name"]),
            (vec![("one/data/vicerpf-mod.json", &good), ("two/data/vicerpf-mod.json", &good)], ["2 mods in this zip (one/data, two/data)", "one at a time"]),
            (vec![("one/install.xml", LML), ("two/install.xml", LML)], ["2 mods in this zip (one, two)", "one at a time"]),
            (vec![("one/vicerpf-mod.json", &good), ("two/vicerpf-mod.json", &good), ("three/install.xml", LML)], ["2 mods in this zip (one, two)", "one at a time"]),
            // a package of a tool vicerpf has no installer for keeps its own error, and does not count beside another
            (vec![("readme.txt", b""), ("p/mod.json", KEYSTONE)], ["Keystone", ""]),
            (vec![("a/mod.json", KEYSTONE), ("b/mod.json", KEYSTONE)], ["Keystone", ""]),
        ] {
            a_zip(&z, &files);
            said(&z, &want);
        }

        // on Windows (plain names elsewhere) the zip is refused, not only the file left out: when more than a name is
        // wrong, and for a colon in a name
        let stray = ["outside the mod's own folder", "do not use this zip"];
        let colon = ["Windows cannot hold the name \"", "ask the mod's author for a zip with other names"];
        for (files, want) in [
            (vec![(".. /evil.txt", b"x".as_slice()), (MANIFEST, &good), file], stray),
            (vec![("b/.. /../../evil.txt", b"x"), (MANIFEST, &good), file], stray),
            (vec![("b/C:../../../evil.txt", b"x"), (MANIFEST, &good), file], stray),
            (vec![("b/C:..", b"x"), (MANIFEST, &good), file], stray),
            (vec![("a.rpf/hello.txt:evil", b"x"), (MANIFEST, &good), file], colon),
            (vec![("b/x:..", b"x"), (MANIFEST, &good), file], stray),
            (vec![("Notes 12:30.txt", b"x"), (MANIFEST, &good), file], colon),
        ] {
            if cfg!(windows) {
                a_zip(&z, &files);
                said(&z, &want);
                assert_eq!(crate::explain(&install_from(&ctx, &g, &root, &z, false).unwrap_err()).contains("do not use"), want == stray);
            }
        }

        // one byte of a stored file changed; then the same entry marked as having a password, and as LZMA
        {
            use std::io::Write;
            let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
            w.start_file("a.txt", zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored)).unwrap();
            w.write_all(b"SOMETEXT").unwrap();
            w.finish().unwrap();
        }
        let stored = std::fs::read(&z).unwrap();
        let at = |b: &[u8]| stored.windows(b.len()).position(|w| w == b).unwrap();
        let (local, central) = (at(b"PK\x03\x04"), at(b"PK\x01\x02"));
        for (edits, want) in [
            (vec![(at(b"SOMETEXT"), b'X')], ["damaged", "download it again"]),
            (vec![(local + 6, 1), (central + 8, 1)], ["has a password", "zip the folder again without one"]),
            (vec![(local + 8, 14), (central + 10, 14)], ["cannot read", "install the folder"]),
        ] {
            let mut b = stored.clone();
            edits.into_iter().for_each(|(i, v)| b[i] = v);
            std::fs::write(&z, b).unwrap();
            said(&z, &want);
        }

        // the mod needs a file that was left out: the error names it, and what to do
        let bodies = String::from_utf8(LML.to_vec()).unwrap().replace("bodies/hello.txt", "bodies/hello?.txt");
        for (files, want) in [
            (vec![("My mod?/vicerpf-mod.json", good.as_slice()), ("My mod?/a.rpf/hello.txt", b"hi")], ["any file in this zip (\"My mod?/vicerpf-mod.json\", \"My mod?/a.rpf/hello.txt\")", "a zip with other names"]),
            (vec![("readme.txt", b""), ("My mod?/vicerpf-mod.json", &good), ("My mod?/a.rpf/hello.txt", b"hi")], ["no mod for vicerpf in this zip", "\"My mod?/vicerpf-mod.json\", \"My mod?/a.rpf/hello.txt\" in this zip, so they were left out"]),
            (vec![("install.xml", bodies.as_bytes()), ("bodies/hello?.txt", b"hi")], ["bodies/hello?.txt: no such file in the package", "\"bodies/hello?.txt\" in this zip, so it was left out: if the mod needs it, ask its author"]),
        ] {
            if cfg!(windows) {
                a_zip(&z, &files);
                said(&z, &want);
                let e = crate::explain(&check(&z).unwrap_err());
                assert!(want.iter().all(|w| e.contains(w)), "{e}");
            }
        }
        // an error that names the file already does not do it twice; another left-out file is still named
        if cfg!(windows) {
            let m = br#"{"name":"x","files":["a.rpf/aux.txt"]}"#;
            for (other, times) in [("readme.txt", 1), ("What?.txt", 2)] {
                a_zip(&z, &[("top/vicerpf-mod.json", m), ("top/a.rpf/aux.txt", b"x"), (&format!("top/{other}"), b"x")]);
                let e = crate::explain(&install_from(&ctx, &g, &root, &z, false).unwrap_err());
                assert!(e.matches("Windows cannot hold").count() == times && e.matches("aux.txt").count() == 1 && e.contains(other) == (times == 2), "{e}");
            }
        }
        // the error's type is still found: a caller offers what to do by it
        #[derive(Debug)]
        struct Typed;
        impl std::fmt::Display for Typed {
            fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("typed")
            }
        }
        impl std::error::Error for Typed {}
        let e = with_left(anyhow::Error::new(Typed), &["What?.txt".into()]).context("checking");
        assert!(e.downcast_ref::<Typed>().is_some() && format!("{e:#}").contains("\"What?.txt\""));
        // and the disk's error keeps its exit code
        let io = with_left(anyhow::Error::from(std::io::Error::from_raw_os_error(32)), &["a?".into()]);
        assert!(crate::held(&io) == cfg!(windows) && format!("{io:#}").contains("\"a?\""));

        // a drive or a root in front is dropped: the file stays in the folder
        let rooted = if cfg!(windows) { &["/one.txt", "C:/two.txt", "C:three.txt", "\\four.txt"][..] } else { &["/one.txt"] };
        a_zip(&z, &rooted.iter().map(|n| (*n, b"x".as_slice())).collect::<Vec<_>>());
        let to = dir.join("rooted");
        assert!(unzip(&z, &to).unwrap().is_empty());
        assert!(["one.txt", "two.txt", "three.txt", "four.txt"][..rooted.len()].iter().all(|n| to.join(n).is_file()));

        // a search that stops early says so: another mod can be in the part not looked at
        let many: Vec<String> = (0..LOOK).map(|i| format!("b/{i}.txt")).collect();
        let mut files: Vec<(&str, &[u8])> = vec![("a/vicerpf-mod.json", &good), ("a/a.rpf/hello.txt", b"hi")];
        files.extend(many.iter().map(|n| (n.as_str(), b"".as_slice())));
        files.extend([("c/vicerpf-mod.json", good.as_slice()), ("c/a.rpf/hello.txt", b"hi")]);
        a_zip(&z, &files);
        said(&z, &["too many files or folders", "the mod's own folder"]);
        a_zip(&z, &files[2..]);
        said(&z, &["too many files or folders", "the mod's own folder"]);
        let far = format!("{}vicerpf-mod.json", "d/".repeat(34));
        a_zip(&z, &[("a/vicerpf-mod.json", &good), ("a/a.rpf/hello.txt", b"hi"), (&far, &good)]);
        said(&z, &["too many files or folders", "the mod's own folder"]);

        // the disk's error, not the zip's: a file another program holds keeps its exit code
        let disk = zip_error(zip::result::ZipError::Io(std::io::Error::from_raw_os_error(33)));
        assert!(disk.chain().any(|c| c.downcast_ref::<std::io::Error>().is_some_and(|e| e.raw_os_error() == Some(33))) && !format!("{disk:#}").contains("damaged"));
        #[cfg(windows)]
        {
            let held = std::fs::File::open(&z).unwrap();
            held.lock().unwrap();
            let z = z.display().to_string();
            for e in [install_from(&ctx, &g, &root, z.as_ref(), false).unwrap_err(), check(z.as_ref()).unwrap_err()] {
                let (code, line) = crate::failure(&e);
                assert!(code == 3 && line.starts_with(&format!("{z} is open in another program: close whatever has it open")), "{line}");
            }
        }

        // folders
        let own = a_mod(&dir, "own", &[("a.rpf/hello.txt", b"hi")]);
        std::fs::write(own.join(MANIFEST), b"{").unwrap();
        said(&own, &["is not valid JSON", "if it is your own mod, correct that file"]);
        std::fs::write(own.join(MANIFEST), b"{}").unwrap();
        said(&own, &["has no name", "if it is your own mod, correct that file"]);
        std::fs::remove_file(own.join(MANIFEST)).unwrap();
        said(&own, &["no mod for vicerpf in this folder", "if it is your own mod, `vicerpf mod init` writes that file"]);
        assert!(format!("{:#}", zip(&own, None).unwrap_err()).contains("`vicerpf mod init` writes one"));
        let f = dir.join("folder");
        std::fs::create_dir_all(&f).unwrap();
        said(&f, &["this folder is empty"]);
        std::fs::write(f.join("mod.zip"), b"x").unwrap();
        said(&f, &["this folder is not the mod, it has mod.zip in it"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// No error names a folder a zip was unpacked to: a file in it is named as it is in the mod.
    #[test]
    fn no_error_names_a_temporary_folder() {
        for kind in ["zip", "check-zip", "foreign", "foreign-check"] {
            let d = std::env::temp_dir().join(format!("vicerpf-{kind}-{}", std::process::id()));
            let e = anyhow!("reading {}: {} holds no files", d.join("a.txt").display(), d.display());
            assert_eq!(crate::explain(&e), "reading a.txt: the mod holds no files");
        }
        let e = anyhow!("reading {}", std::env::temp_dir().join("own/a.txt").display());
        assert_eq!(crate::explain(&e), format!("{e}"));
    }

    /// What used to be refused and is a mod all the same: the folder around the mod, a mod further down in its
    /// zip, a zip a Mac made, a zip with no `.zip` to its name, and a manifest saved with a byte order mark or as
    /// UTF-16.
    #[test]
    fn a_mod_is_found_where_it_is() {
        let _turn = ZIPS.lock().unwrap_or_else(|e| e.into_inner());
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-found-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        let m = |n: &str| serde_json::to_vec(&json!({ "name": n, "build": "1.0.2.1", "files": ["a.rpf/hello.txt"] })).unwrap();
        let ok = |p: &Path, n: &str| {
            let (files, r) = crate::modpack::check_report(&ctx, &g, p, None).unwrap();
            assert!(files == 1 && r.errors.is_empty(), "{n}: {files} files, {:?}", r.errors);
            install_from(&ctx, &g, &root, p, false).unwrap();
            assert_eq!(std::fs::read(root.join("vicerpf/packages").join(n).join("a.rpf/hello.txt")).unwrap(), b"hi", "{n}");
            assert_eq!(read_json(&root.join("vicerpf/packages").join(n).join(MANIFEST)).unwrap()["name"], n);
        };
        let z = dir.join("z.zip");
        a_zip(&z, &[("readme.txt", b""), ("x/y/vicerpf-mod.json", &m("deep")), ("x/y/a.rpf/hello.txt", b"hi")]);
        ok(&z, "deep");
        a_zip(&z, &[("mac/vicerpf-mod.json", &m("mac")), ("mac/a.rpf/hello.txt", b"hi"), ("__MACOSX/mac/._vicerpf-mod.json", b"x"), (".DS_Store", b"x")]);
        ok(&z, "mac");
        let around = dir.join("around");
        std::fs::create_dir_all(&around).unwrap();
        std::fs::write(around.join("readme.txt"), b"").unwrap();
        std::fs::rename(a_mod(&dir, "inner", &[("a.rpf/hello.txt", b"hi")]), around.join("inner")).unwrap();
        ok(&around, "inner");
        let said = |p: &Path| crate::modpack::check_report(&ctx, &g, p, None).unwrap().1.warnings;
        assert!(said(&around).iter().any(|w| w == "the mod is in the folder inner in there, so that is what was checked") && !said(&around.join("inner")).iter().any(|w| w.contains("in there")));
        a_zip(&dir.join("no-ending"), &[(MANIFEST, &m("no-ending")), ("a.rpf/hello.txt", b"hi")]);
        ok(&dir.join("no-ending"), "no-ending");
        // names Windows cannot hold, which a Mac or Linux zips: left out, and `mod check` says which
        a_zip(&z, &[(MANIFEST, &m("names")), ("a.rpf/hello.txt", b"hi"), ("Icon\r", b"x"), ("What is this?.txt", b"x"), ("notes /a.txt", b"x"), ("docs./a.txt", b"x"), ("aux.txt", b"x")]);
        ok(&z, "names");
        if cfg!(windows) {
            let w = crate::modpack::check_report(&ctx, &g, &z, None).unwrap().1.warnings;
            assert_eq!(w.iter().filter(|w| w.contains("Windows cannot hold this name")).count(), 5, "{w:?}");
        }
        // a path that is only a device: left out by its name
        a_zip(&z, &[(MANIFEST, &m("device")), ("a.rpf/hello.txt", b"hi"), (r"\\.\PhysicalDrive9", b"x")]);
        ok(&z, "device");
        assert_eq!(unzip(&z, &dir.join("device")).unwrap(), [r"\\.\PhysicalDrive9"]);
        // the one vicerpf-mod.json is the mod, whatever is beside it
        for (i, (at, other, b)) in [("vicerpf", "LML/install.xml", LML), ("mod", "plugin/mod.json", KEYSTONE), ("mod", "src/mod.json", b"{}"), ("M/files", "M/mod.json", KEYSTONE), ("M", "M/install.xml", LML), ("mod", "pack.json", b"{}")].into_iter().enumerate() {
            let n = format!("one{i}");
            a_zip(&z, &[(&format!("{at}/vicerpf-mod.json"), &m(&n)), (&format!("{at}/a.rpf/hello.txt"), b"hi"), (other, b)]);
            ok(&z, &n);
        }
        // but a package at the top, or in the one top folder, is the mod, whatever is further down in it
        for (top, old) in [("", "old"), ("M/", "M/files"), ("", "data")] {
            a_zip(&z, &[(&format!("{top}install.xml"), LML), (&format!("{top}bodies/hello.txt"), b"hi"), (&format!("{old}/vicerpf-mod.json"), &m("old")), (&format!("{old}/a.rpf/hello.txt"), b"old")]);
            ok(&z, "LML Deep");
            uninstall(&ctx, &g, &root, "LML Deep").unwrap();
        }
        a_zip(&z, &[("M/install.xml", LML), ("M/bodies/hello.txt", b"hi"), ("M/vicerpf-mod.json", &m("beside")), ("M/a.rpf/hello.txt", b"hi")]);
        ok(&z, "beside");
        uninstall(&ctx, &g, &root, "beside").unwrap();
        // a link to a package, which the search does not follow
        let real = dir.join("real");
        for (n, b) in [("lml/install.xml", LML), ("lml/bodies/hello.txt", b"hi"), ("key/mod.json", KEYSTONE)] {
            std::fs::create_dir_all(real.join(n).parent().unwrap()).unwrap();
            std::fs::write(real.join(n), b).unwrap();
        }
        for (i, (link, to, beside)) in [("p", "lml", false), ("data", "lml", true), ("p", "key", false)].into_iter().enumerate() {
            let d = dir.join(format!("linked{i}"));
            std::fs::create_dir_all(&d).unwrap();
            if beside {
                std::fs::write(d.join("readme.txt"), b"").unwrap();
            }
            #[cfg(unix)]
            std::os::unix::fs::symlink(real.join(to), d.join(link)).unwrap();
            #[cfg(windows)]
            assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).args([d.join(link), real.join(to)]).output().unwrap().status.success());
            if to == "lml" {
                ok(&d, "LML Deep");
                uninstall(&ctx, &g, &root, "LML Deep").unwrap();
            } else {
                let e = format!("{:#}", install_from(&ctx, &g, &root, &d, false).unwrap_err());
                assert!(e.contains("Keystone"), "{e}");
            }
        }
        // a package with more files than are looked through, and one inside it
        let many: Vec<String> = (0..LOOK).map(|i| format!("p/b/{i}.txt")).collect();
        let mut files: Vec<(&str, &[u8])> = vec![("readme.txt", b""), ("k/mod.json", KEYSTONE), ("p/install.xml", LML), ("p/bodies/hello.txt", b"hi"), ("p/old/install.xml", LML)];
        files.extend(many.iter().map(|n| (n.as_str(), b"".as_slice())));
        a_zip(&z, &files);
        ok(&z, "LML Deep");
        uninstall(&ctx, &g, &root, "LML Deep").unwrap();
        // another tool's package one folder down, with a file next to it: in a zip and as a folder
        a_zip(&z, &[("readme.txt", b""), ("p/install.xml", LML), ("p/bodies/hello.txt", b"hi")]);
        ok(&z, "LML Deep");
        uninstall(&ctx, &g, &root, "LML Deep").unwrap();
        a_zip(&z, &[("readme.txt", b""), ("p/mod.json", br#"{"schema":"openrage-mod/1","id":"or-deep","version":"1"}"#), ("p/data/a/hello.txt", b"hi")]);
        ok(&z, "or-deep");
        let deep = dir.join("lml-deep");
        std::fs::create_dir_all(deep.join("p/bodies")).unwrap();
        for (n, b) in [("readme.txt", b"".as_slice()), ("p/install.xml", LML), ("p/bodies/hello.txt", b"hi")] {
            std::fs::write(deep.join(n), b).unwrap();
        }
        ok(&deep, "LML Deep");
        let text = |n: &str| String::from_utf8(m(n)).unwrap();
        let wide = |n: &str, of: fn(u16) -> [u8; 2]| std::iter::once(0xFEFF).chain(text(n).encode_utf16()).flat_map(of).collect::<Vec<u8>>();
        for (n, b) in [("bom", format!("\u{feff}{}", text("bom")).into_bytes()), ("le", wide("le", u16::to_le_bytes)), ("be", wide("be", u16::to_be_bytes))] {
            a_zip(&z, &[(MANIFEST, &b), ("a.rpf/hello.txt", b"hi")]);
            ok(&z, n);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `mod check` has an error for a mod whose manifest `mod install` refuses, in the same words.
    #[test]
    fn check_refuses_the_manifests_install_refuses() {
        let _turn = ZIPS.lock().unwrap_or_else(|e| e.into_inner());
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-refuses-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        let z = dir.join("z.zip");
        let hello = ("a.rpf/hello.txt", b"hi".as_slice());
        for (files, extra) in [(json!(["a.rpf/hello.txt", "a.rpf/aux.txt"]), "a.rpf/aux.txt"), (json!(["a.rpf/aux.txt"]), "a.rpf/aux.txt"), (json!(["a.rpf/hello.txt", "a.rpf/gone.txt"]), "readme.txt")] {
            let m = serde_json::to_vec(&json!({ "name": "listed", "build": "1.0.2.1", "files": files })).unwrap();
            a_zip(&z, &[(MANIFEST, &m), hello, (extra, b"x")]);
            let install = crate::explain(&install_from(&ctx, &g, &root, &z, false).unwrap_err());
            let r = crate::modpack::check_report(&ctx, &g, &z, None).unwrap().1;
            assert!(!r.errors.is_empty() && install.contains(&r.errors[0]), "{install}: {:?}", r.errors);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// requires, conflicts, load_after and load_before: an install that would break one is refused and names
    /// both mods, a mod goes after what it loads after (and before what loads after it), an uninstall or a
    /// move that would break one is refused; `mod zip` makes a zip that installs as its folder does.
    #[test]
    fn manifests_name_other_mods() {
        let _turn = ZIPS.lock().unwrap_or_else(|e| e.into_inner());
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-relations-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        let with = |name: &str, extra: Value| {
            let d = a_mod(&dir, name, &[("a.rpf/hello.txt", format!("from {name}").as_bytes())]);
            let mut m = read_json(&d.join(MANIFEST)).unwrap();
            for (k, v) in extra.as_object().unwrap() {
                m[k] = v.clone();
            }
            write_json(&d.join(MANIFEST), &m).unwrap();
            d
        };
        let names_now = |root: &Path| State::load(root).unwrap().mods.iter().map(|m| State::name(m).to_string()).collect::<Vec<_>>();
        let err = |r: Result<()>| format!("{:#}", r.unwrap_err());
        let needs = with("needs-base", json!({ "requires": ["base"] }));
        assert!(err(install(&ctx, &g, &root, &needs, false)).contains("needs-base requires base, which is not installed"));
        install(&ctx, &g, &root, &with("base", json!({})), false).unwrap();
        install(&ctx, &g, &root, &needs, false).unwrap();
        // asked to be first, it still goes after what it loads after
        install(&ctx, &g, &root, &with("late", json!({ "order": 1, "load_after": ["needs-base"] })), false).unwrap();
        assert_eq!(names_now(&root), ["base", "needs-base", "late"]);
        // one another mod says loads before it: put ahead of that one
        install(&ctx, &g, &root, &with("early", json!({ "load_before": ["base"] })), false).unwrap();
        assert_eq!(names_now(&root), ["early", "base", "needs-base", "late"]);
        let e = err(install(&ctx, &g, &root, &with("rival", json!({ "conflicts": ["Base"] })), false));
        assert!(e.contains("rival and base conflict"), "{e}");
        // the other way round: an installed mod names the new one
        install(&ctx, &g, &root, &with("picky", json!({ "conflicts": ["newcomer"] })), false).unwrap();
        assert!(err(install(&ctx, &g, &root, &with("newcomer", json!({})), false)).contains("picky and newcomer conflict"));
        assert!(err(uninstall(&ctx, &g, &root, "base")).contains("base stays installed: needs-base requires base"));
        assert!(err(super::order(&ctx, &g, &root, "late", 1)).contains("late stays where it was: late loads after"));
        assert!(err(install(&ctx, &g, &root, &with("bad", json!({ "requires": "base" })), false)).contains("requires: a list of mod names"));
        assert_eq!(names_now(&root), ["early", "base", "needs-base", "late", "picky"]);
        // a one-file package
        let z = zip(&with("zipped", json!({ "version": "2.1" })), None).unwrap();
        assert_eq!(z.file_name().unwrap(), "zipped-2.1.zip");
        install_zip(&ctx, &g, &root, &z, false).unwrap();
        assert_eq!(std::fs::read(root.join("vicerpf/packages/zipped/a.rpf/hello.txt")).unwrap(), b"from zipped");
        let _ = std::fs::remove_dir_all(&dir);
    }


    /// Other tools' packages install as vicerpf mods: ragetools' openrage-mod/1 (and its older form), LML's
    /// install.xml and forge9's mod.toml (an XML op guarded by base_sha256); Keystone's and HorizonMods' are
    /// refused with the reason; a conflict one of them declares names both mods.
    #[test]
    fn other_tools_packages_install() {
        use sha2::Digest;
        use vicerpf_core::{hash::name64, rpf::Archive};
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-foreign-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        let put = |rel: &str, body: &[u8]| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        };
        let entry = |n: &str| {
            // unmapped: a map of the file this path held before would be read otherwise
            let a = crate::modpack::open_unmapped(&ctx, &root.join("rpf/a.rpf")).unwrap();
            let e = a.entries.iter().find(|e| e.name == name64(n)).unwrap().clone();
            a.read(&ctx.exe, &e).unwrap()
        };
        // openrage-mod/1: a data/<device>/ file, and a conflict with the LML mod below
        put("or/mod.json", br#"{"schema":"openrage-mod/1","id":"OR-Hello","version":"1.2.0","targets":[{"title":"gta6","platform":"xbox-series","builds":["1.0.2.1"]}],"conflicts":["lml hello"],"load_after":[]}"#);
        put("or/data/a/hello.txt", b"from openrage");
        install(&ctx, &g, &root, &dir.join("or"), false).unwrap();
        assert_eq!(entry("hello.txt"), b"from openrage");
        // LML install.xml: a replacement by archive and row; it clashes with the openrage mod
        put("lml/install.xml", br#"<?xml version="1.0"?><EasyInstall><Name>LML Hello</Name><Author>a</Author><Version>0.1</Version><Resources><Resource><FileReplacement><GamePath>a.rpf\hello.txt</GamePath><FilePath>bodies/hello.txt</FilePath></FileReplacement></Resource></Resources></EasyInstall>"#);
        put("lml/bodies/hello.txt", b"from lml");
        // mod check takes the package as install does
        crate::modpack::check(&ctx, &g, &dir.join("lml"), None).unwrap();
        let e = format!("{:#}", install(&ctx, &g, &root, &dir.join("lml"), false).unwrap_err());
        assert!(e.contains("or-hello and LML Hello conflict"), "{e}");
        uninstall(&ctx, &g, &root, "or-hello").unwrap();
        install(&ctx, &g, &root, &dir.join("lml"), false).unwrap();
        assert_eq!(entry("hello.txt"), b"from lml");
        // the older openrage form: archive, row and body
        put("legacy/mod.json", br#"{"format":"openrage-gta6-mod","name":"legacy","version":"1.0","author":"s","about":"x","files":[{"archive":"a.rpf","row":["w.xml"],"body":"bodies/w.xml"}]}"#);
        put("legacy/bodies/w.xml", b"<w a='1'/>");
        install(&ctx, &g, &root, &dir.join("legacy"), false).unwrap();
        assert_eq!(entry("w.xml"), b"<w a='1'/>");
        uninstall(&ctx, &g, &root, "legacy").unwrap();
        // forge9 mod.toml: an XML attribute set on the entry by index, guarded by its SHA-256
        let a = Archive::open(&ctx.exe, &g.join("a.rpf")).unwrap();
        let idx = a.entries.iter().position(|e| e.name == name64("w.xml")).unwrap();
        let sum: String = sha2::Sha256::digest(b"<w/>").iter().map(|b| format!("{b:02x}")).collect();
        put("f9/mod.toml", format!("[mod]\nname = \"f9-tweak\"\nversion = \"0.1.0\"\ntarget_archive = \"a.rpf\"\n\n[[patch]]\npath = \"{idx}\"\nbase_sha256 = \"{sum}\"\n\n[[patch.op]]\ntype = \"xml\"\npath = \"w\"\nattr = \"k\"\nvalue = \"v\"\n").as_bytes());
        install(&ctx, &g, &root, &dir.join("f9"), false).unwrap();
        assert_eq!(entry("w.xml"), b"<w k=\"v\"/>");
        // made against another w.xml: refused with the reason
        put("f9bad/mod.toml", format!("[mod]\nname = \"f9-bad\"\nversion = \"0.1.0\"\ntarget_archive = \"a.rpf\"\n\n[[patch]]\npath = \"{idx}\"\nbase_sha256 = \"{}\"\n\n[[patch.op]]\ntype = \"xml\"\npath = \"w\"\nattr = \"k\"\nvalue = \"w\"\n", "0".repeat(64)).as_bytes());
        assert!(format!("{:#}", install(&ctx, &g, &root, &dir.join("f9bad"), false).unwrap_err()).contains("the game was updated"));
        // Keystone and HorizonMods carry nothing for the game's archives
        put("ks/mod.json", br#"{"spec":1,"id":"someone.horn","name":"Horn","version":"1.0.0","authors":["s"],"license":"MIT","kind":"plugin","framework":{"id":"vicehook"},"entry":"horn.asi","builds":["xbox-1.0.2.1"]}"#);
        assert!(format!("{:#}", install(&ctx, &g, &root, &dir.join("ks"), false).unwrap_err()).contains("Keystone package carries plugins"));
        put("hz/pack.json", br#"{"ident":"a/b","title":"t","rev":"1.0.0","blurb":"By HorizonMods","credits":[{"who":"x","role":"y"}],"licence":"MIT","class":"asset","target":{"game":"gta6","builds":["1.0.2.1"]},"place":[]}"#);
        assert!(format!("{:#}", install(&ctx, &g, &root, &dir.join("hz"), false).unwrap_err()).contains("HorizonMods pack writes only under"));
        // an or_loader mod in the game's own mods folder that changes what an installed mod does is named
        put("game/mods/or-weather/mod.json", br#"{"schema":"openrage-mod/1","id":"or-weather"}"#);
        put("game/mods/or-weather/data/a/hello.txt", b"from or_loader");
        put("game/mods/off.disabled/mod.json", br#"{"schema":"openrage-mod/1","id":"off"}"#);
        put("game/mods/off.disabled/data/a/hello.txt", b"x");
        let st = State::load(&root).unwrap();
        assert_eq!(or_loader_clashes(&st, &g, &[]), [("a.rpf/hello.txt".to_string(), "LML Hello".to_string(), "or-weather".to_string())]);
        let _ = std::fs::remove_dir_all(&dir);
    }


    /// `<entry>.delete` takes an entry out of an archive and `<entry>.rename` gives it the name the file holds; an
    /// entry the game does not have is refused; uninstalling puts both back.
    #[test]
    fn entries_are_taken_out_and_renamed_by_a_mod() {
        use vicerpf_core::hash::name64;
        let ctx = crate::modpack::tests::ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-entry-edits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let g = game(&ctx, &dir);
        let root = dir.join("mods");
        let names = |root: &Path| {
            let a = crate::modpack::open_unmapped(&ctx, &root.join("rpf/a.rpf")).unwrap();
            let mut v: Vec<(u64, Vec<u8>)> = a.entries.iter().map(|e| (e.name, a.read(&ctx.exe, e).unwrap())).collect();
            v.sort();
            v
        };
        install(&ctx, &g, &root, &a_mod(&dir, "edits", &[("a.rpf/w.xml.delete", b""), ("a.rpf/hello.txt.rename", b"hi.txt\n")]), false).unwrap();
        assert_eq!(names(&root), [(name64("hi.txt"), b"hello".to_vec())]);
        let bad = a_mod(&dir, "bad", &[("a.rpf/nope.txt.delete", b"")]);
        assert!(format!("{:#}", install(&ctx, &g, &root, &bad, false).unwrap_err()).contains("nope.txt is not in the game, so it cannot be taken out"));
        uninstall(&ctx, &g, &root, "edits").unwrap();
        assert!(!root.join("rpf/a.rpf").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

}
