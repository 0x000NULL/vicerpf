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
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vicerpf_core::platform::PLATFORMS;

pub const MANIFEST: &str = "vicerpf-mod.json";

/// The mods folder the loader reads: %LOCALAPPDATA%\victory\mods.
pub fn default_root() -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").context("LOCALAPPDATA is not set: give --mods")?;
    Ok(PathBuf::from(base).join("victory").join("mods"))
}

/// The game's version (appxmanifest.xml, Identity Version).
pub fn game_build(game: &Path) -> Result<String> {
    let x = std::fs::read_to_string(game.join("appxmanifest.xml")).with_context(|| format!("reading {}", game.join("appxmanifest.xml").display()))?;
    let id = &x[x.find("<Identity").context("appxmanifest.xml has no Identity")?..];
    let v = &id[id.find("Version=\"").context("appxmanifest.xml Identity has no Version")? + 9..];
    Ok(v[..v.find('"').unwrap_or(0)].to_string())
}

/// A warning when the mod loader is not in `root`: without its signature switch the game stops on
/// the first rebuilt archive it opens (an assertion in System Init).
pub fn loader_missing(root: &Path) -> Option<String> {
    (!root.join(LOADER).is_file()).then(|| {
        let fix = if loader_beside().is_some() { format!("`vicerpf mod loader --mods \"{}\"` copies it from beside the program.", root.display()) } else { "It is not beside the program: the Windows x64 release zip will hold it from the next release on; until then build it from tools/modloader.".into() };
        format!("the mod loader ({LOADER}) is not in {}: without it the game stops on a rebuilt archive (its signature no longer matches). {fix}", root.display())
    })
}

const LOADER: &str = "vicerpf_mods.dll";

/// The loader lying beside the running program, where a release zip puts it.
pub fn loader_beside() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name(LOADER)).filter(|p| p.is_file())
}

/// Copy the loader `from` into the mods folder `root` (made if it is not there); returns where it went.
pub fn install_loader(root: &Path, from: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(root).with_context(|| format!("making {}", root.display()))?;
    let to = root.join(LOADER);
    std::fs::copy(from, &to).with_context(|| format!("copying {} to {}", from.display(), to.display()))?;
    Ok(to)
}

/// `mod loader`: put the loader from beside the program into the mods folder.
pub fn loader(root: &Path) -> Result<()> {
    let from = loader_beside().with_context(|| format!("{LOADER} is not beside the program: the Windows x64 release zip will hold it from the next release on; until then build it from tools/modloader (its README)"))?;
    let old = std::fs::read(root.join(LOADER)).ok();
    let to = install_loader(root, &from)?;
    let note = match old { Some(o) if o != std::fs::read(&to)? => " (replacing a different loader)", _ => "" };
    println!("copied {} to {}{note}", from.display(), to.display());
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

fn write_json(p: &Path, v: &Value) -> Result<()> {
    std::fs::create_dir_all(p.parent().unwrap())?;
    std::fs::write(p, serde_json::to_string_pretty(v)? + "\n").with_context(|| format!("writing {}", p.display()))
}

/// A mod folder's manifest, checked: a name usable as a folder, and every listed file present.
fn manifest(dir: &Path) -> Result<Value> {
    let m = read_json(&dir.join(MANIFEST))?;
    let name = m["name"].as_str().context("the manifest has no name")?;
    ensure!(!name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_. ".contains(c)) && !name.starts_with('.'), "mod name {name:?}: letters, digits, '-', '_', '.' and spaces only");
    let files = m["files"].as_array().context("the manifest has no files list")?;
    ensure!(!files.is_empty(), "the manifest lists no files");
    for f in files {
        let f = f.as_str().context("files: not a string")?;
        ensure!(!f.contains("..") && !f.starts_with('/'), "{f}: paths must stay inside the mod");
        ensure!(dir.join(f).is_file(), "{f} is listed in the manifest but missing");
    }
    Ok(m)
}

/// `mod init`: a manifest for a folder, listing every file in it.
pub fn init(dir: &Path, name: &str, version: &str, author: &str, description: &str, build: &str) -> Result<()> {
    let files: Vec<String> = modpack::files(dir)?.into_iter().map(|f| f.0).filter(|f| f != MANIFEST).collect();
    ensure!(!files.is_empty(), "{} holds no files", dir.display());
    let m = json!({ "name": name, "version": version, "author": author, "description": description, "build": build, "files": files });
    write_json(&dir.join(MANIFEST), &m)?;
    manifest(dir)?;
    println!("{}: {} files", dir.join(MANIFEST).display(), files.len());
    Ok(())
}

struct State {
    root: PathBuf,
    /// installed mods in load order (first = lowest priority): their manifests
    mods: Vec<Value>,
    /// archives (relative to rpf/) the last deploy wrote
    deployed: Vec<String>,
    /// the game version they were built from
    built_for: String,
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
        let v = if p.is_file() { read_json(&p)? } else { json!({}) };
        let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
        Ok(State {
            root: root.to_path_buf(),
            mods: list("mods"),
            deployed: list("deployed").iter().filter_map(|d| d.as_str().map(String::from)).collect(),
            built_for: v["built_for"].as_str().unwrap_or_default().to_string(),
        })
    }
    fn save(&self) -> Result<()> {
        let p = self.dir().join("mods.json");
        if self.mods.is_empty() && self.deployed.is_empty() {
            // nothing installed: leave no trace
            let _ = std::fs::remove_file(&p);
            let _ = std::fs::remove_dir(self.dir().join("packages"));
            let _ = std::fs::remove_dir(self.dir());
            let _ = std::fs::remove_dir(self.root.join("rpf"));
            return Ok(());
        }
        write_json(&p, &json!({ "mods": self.mods, "deployed": self.deployed, "built_for": self.built_for }))
    }
    fn name(m: &Value) -> &str {
        m["name"].as_str().unwrap_or_default()
    }
    fn position(&self, name: &str) -> Option<usize> {
        self.mods.iter().position(|m| Self::name(m).eq_ignore_ascii_case(name))
    }
}

/// The entry a mod file changes: its path with a converted form's extension or texture/stream file
/// name taken off (`.../global.json` -> `.../global`, `.../x.ztd/tex.png` or `.dds` -> `.../x.ztd`); a texture of
/// a store names the store (`data/ttdb/ui/ttdb_ui.ttpf/tex.png` -> `data/ttdb/ui/ttdb_ui.ttpf`).
pub fn target(f: &str) -> String {
    if let Some((dir, file)) = f.rsplit_once('/') {
        let member = ((PLATFORMS.iter().any(|p| dir.ends_with(&p.ext("td"))) || crate::ttpf::split(f).is_some()) && (file.ends_with(".png") || file.ends_with(".dds"))) || ((file.ends_with(".opus") || file.ends_with(".wav")) && file.as_bytes().get(3) == Some(&b'_'));
        if member {
            return dir.to_string();
        }
    }
    match f.rsplit_once('.') {
        Some((stem, ext)) if crate::unconvert::WHOLE.contains(&ext) => stem.to_string(),
        _ => f.to_string(),
    }
}

/// Entries changed by more than one installed mod: (entry, each mod's files for it in load order, with
/// whether the file is a converted form rather than a whole file). A path that names an entry itself
/// (`is_entry`, e.g. one of the game's own .xml files) is a whole file whatever its extension, as
/// modpack::rebuild takes it.
fn conflicts(st: &State, is_entry: &dyn Fn(&str) -> Result<bool>) -> Result<BTreeMap<String, Vec<(String, bool)>>> {
    let mut by: BTreeMap<String, Vec<(String, bool)>> = BTreeMap::new();
    for m in &st.mods {
        let mut seen = std::collections::BTreeSet::new();
        for f in m["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let converted = target(f) != f && !is_entry(f)?;
            let key = if converted { target(f) } else { f.to_string() };
            if seen.insert((key.clone(), converted)) {
                by.entry(key).or_default().push((State::name(m).to_string(), converted));
            }
        }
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

fn report_conflicts(json_out: bool, st: &State, is_entry: &dyn Fn(&str) -> Result<bool>) -> Result<()> {
    for (entry, mods) in conflicts(st, is_entry)? {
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

/// Rebuilds every archive the installed mods go into, and deletes the ones no longer needed.
fn deploy(ctx: &Ctx, game: &Path, st: &mut State) -> Result<()> {
    let rpf = st.root.join("rpf");
    let mut files = Vec::new();
    for m in &st.mods {
        let dir = st.package(State::name(m));
        for f in m["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            files.push((f.to_string(), dir.join(f)));
        }
    }
    let written = if files.is_empty() { Vec::new() } else { modpack::pack_files(ctx, game, files, &rpf)? };
    for old in st.deployed.iter().filter(|d| !written.contains(d)) {
        let p = rpf.join(old);
        if p.is_file() {
            patiently(|| std::fs::remove_file(&p)).with_context(|| format!("removing {}", p.display()))?;
        }
        // and the folders it was in, when empty
        let mut d = p.parent();
        while let Some(dir) = d.filter(|d| *d != rpf && d.starts_with(&rpf)) {
            if std::fs::remove_dir(dir).is_err() {
                break;
            }
            d = dir.parent();
        }
    }
    st.deployed = written;
    st.built_for = game_build(game)?;
    // a texture of a store is never an entry of an archive
    report_conflicts(ctx.json, st, &|f| match ctx.open(&format!("{}/{f}", game.display())) {
        _ if crate::ttpf::split(f).is_some() => Ok(false),
        Ok((_, e)) => Ok(e.is_some()),
        Err(e) if e.is::<crate::NoEntry>() => Ok(false),
        Err(e) => Err(e.context(format!("looking for {f} in the game"))),
    })
}

/// Why `install` failed after it had registered the mod: its archives could not be built (the window removes the mod again).
#[derive(Debug)]
pub struct NotBuilt;
impl std::fmt::Display for NotBuilt {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("the mod's archives could not be built")
    }
}

pub fn install(ctx: &Ctx, game: &Path, root: &Path, src: &Path, force: bool) -> Result<()> {
    let m = manifest(src)?;
    let name = State::name(&m).to_string();
    let (want, have) = (m["build"].as_str().unwrap_or_default(), game_build(game)?);
    if want != have && !force {
        bail!("{name} is for game version {want:?}, this game is {have}: --force installs it anyway");
    }
    let mut st = State::load(root)?;
    // copy the listed files (an upgrade replaces the old copy and keeps its place in the load order)
    let pkg = st.package(&name);
    let staging = pkg.with_file_name(format!("{name}.new"));
    let _ = std::fs::remove_dir_all(&staging);
    let staged = (|| -> Result<()> {
        for f in m["files"].as_array().unwrap().iter().filter_map(Value::as_str) {
            let to = staging.join(f);
            std::fs::create_dir_all(to.parent().unwrap())?;
            std::fs::copy(src.join(f), &to).with_context(|| format!("copying {f}"))?;
        }
        write_json(&staging.join(MANIFEST), &m)?;
        if pkg.exists() {
            patiently(|| std::fs::remove_dir_all(&pkg)).with_context(|| format!("removing {}", pkg.display()))?;
        }
        patiently(|| std::fs::rename(&staging, &pkg)).with_context(|| format!("moving the mod's files to {}", pkg.display()))
    })();
    if staged.is_err() {
        // an install that failed leaves nothing behind
        let _ = std::fs::remove_dir_all(&staging);
    }
    staged?;
    match st.position(&name) {
        Some(i) => st.mods[i] = m,
        None => st.mods.push(m),
    }
    let r = deploy(ctx, game, &mut st);
    st.save()?;
    r.map_err(|e| e.context(NotBuilt))?;
    if let Some(w) = loader_missing(root) {
        eprintln!("warning: {w}");
    }
    println!("installed {name} ({} of {} in load order)", st.position(&name).unwrap() + 1, st.mods.len());
    Ok(())
}

pub fn uninstall(ctx: &Ctx, game: &Path, root: &Path, name: &str) -> Result<()> {
    let mut st = State::load(root)?;
    let i = st.position(name).with_context(|| format!("{name} is not installed"))?;
    let m = st.mods.remove(i);
    let pkg = st.package(State::name(&m));
    let r = deploy(ctx, game, &mut st);
    st.save()?;
    r?;
    if pkg.exists() {
        patiently(|| std::fs::remove_dir_all(&pkg)).with_context(|| format!("removing {}", pkg.display()))?;
    }
    st.save()?;
    println!("uninstalled {}", State::name(&m));
    Ok(())
}

/// Moves `name` to `to` (1 = first, lowest priority) in the load order.
pub fn order(ctx: &Ctx, game: &Path, root: &Path, name: &str, to: usize) -> Result<()> {
    let mut st = State::load(root)?;
    let i = st.position(name).with_context(|| format!("{name} is not installed"))?;
    ensure!(to >= 1 && to <= st.mods.len(), "position {to}: there are {} mods", st.mods.len());
    let m = st.mods.remove(i);
    st.mods.insert(to - 1, m);
    let r = deploy(ctx, game, &mut st);
    st.save()?;
    r
}

/// The installed mods' manifests, in load order (what `list` prints, for the window).
pub fn installed(root: &Path) -> Result<Vec<Value>> {
    Ok(State::load(root)?.mods)
}

pub fn list(json_out: bool, root: &Path, game: Option<&Path>) -> Result<()> {
    let st = State::load(root)?;
    if let Some(g) = game {
        let now = game_build(g)?;
        if !st.deployed.is_empty() && st.built_for != now {
            eprintln!("warning: the mods were built from game version {}, the game is now {now}: run `vicerpf mod redeploy` (the game would otherwise get old archives)", st.built_for);
        }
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
    // shortcut: `list` has no game executable, so a path is judged by its name alone (a game entry that
    // ends in .xml, .json or .opus is then called a converted form); upgrade by reading the game here
    report_conflicts(json_out, &st, &|_| Ok(false))?;
    Ok(())
}

/// `mod redeploy`: rebuilds the installed mods from the game as it is now (after a game update).
pub fn redeploy(ctx: &Ctx, game: &Path, root: &Path) -> Result<()> {
    let mut st = State::load(root)?;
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
    let r = deploy(ctx, game, &mut st);
    st.save()?;
    r
}

/// For `diff --mods`: the installed mods that change entries `d` (an update) changed or removed.
pub fn affected(root: &Path, d: &crate::package::Diff) -> Result<()> {
    for (m, t, k) in hit_by(&State::load(root)?, d) {
        eprintln!("mod {m}: {t} was {k} by the update");
    }
    Ok(())
}

/// (mod, entry, "changed" or "removed") for each entry of `d` a mod's files change. A file whose path is
/// one of the update's own entries (the game's `dlclist.xml`) names it whole, whatever its extension, as
/// modpack::rebuild takes it; any other file is a converted form of the entry `target` gives.
fn hit_by(st: &State, d: &crate::package::Diff) -> Vec<(String, String, &'static str)> {
    let lower: BTreeMap<String, &str> = d.changed.iter().map(|(o, _)| (o.path.to_ascii_lowercase(), "changed")).chain(d.removed.iter().map(|r| (r.path.to_ascii_lowercase(), "removed"))).collect();
    let mut out = Vec::new();
    for m in &st.mods {
        let mut seen = std::collections::BTreeSet::new();
        for f in m["files"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let t = if lower.contains_key(&f.to_ascii_lowercase()) { f.to_string() } else { target(f) };
            if let Some(k) = lower.get(&t.to_ascii_lowercase()) {
                if seen.insert(t.clone()) {
                    out.push((State::name(m).to_string(), t, *k));
                }
            }
        }
    }
    out
}

/// `mod reads`: which entries of the rebuilt archives the game read, from the loader's log (each read's
/// offset and length), nested archives included; entries that differ from the game's own are marked.
pub fn reads(ctx: &Ctx, game: &Path, root: &Path) -> Result<()> {
    use vicerpf_core::rpf::Archive;
    let log = root.join("vicerpf_mods.log");
    let text = std::fs::read_to_string(&log).with_context(|| format!("reading {}", log.display()))?;
    let rpf = root.join("rpf");
    let mut by: BTreeMap<String, Vec<(u64, u64)>> = BTreeMap::new();
    for l in text.lines() {
        let Some(rest) = l.strip_prefix("read ") else { continue };
        let mut it = rest.rsplitn(3, ' ');
        let (len, off, path) = (it.next(), it.next(), it.next());
        let parse = |s: Option<&str>, p: &str| s.and_then(|s| s.strip_prefix(p)).and_then(|h| u64::from_str_radix(h.trim_start_matches("0x").trim_start_matches("0X"), 16).ok());
        if let (Some(len), Some(off), Some(path)) = (parse(len, "+"), parse(off, ""), path) {
            by.entry(path.to_string()).or_default().push((off, off + len));
        }
    }
    ensure!(!by.is_empty(), "{} has no reads of rebuilt archives (an older loader, or the game read none)", log.display());
    for (path, ranges) in by {
        let p = Path::new(&path);
        let rel = p.strip_prefix(&rpf).unwrap_or(p).to_string_lossy().replace('\\', "/");
        if rel.to_ascii_lowercase().ends_with(".ttpf") {
            // the loader logs the reads of the header; the textures come through DirectStorage
            println!("{rel}: {} reads (a texture store: which textures the game read is not logged)", ranges.len());
            continue;
        }
        let a = Archive::open(&ctx.exe, p)?;
        let orig = Archive::open(&ctx.exe, &game.join(&rel)).ok();
        let mut out = Vec::new();
        walk_reads(ctx, &a, orig.as_ref(), &ranges, &mut out)?;
        let changed = out.iter().filter(|o| o.1).count();
        println!("{rel}: {} reads, {} entries read, {changed} of them changed by mods", ranges.len(), out.len());
        for (name, ch) in out.iter().filter(|o| o.1) {
            let _ = ch;
            println!("  changed, read: {name}");
        }
    }
    Ok(())
}

/// The entries of `a` the `ranges` (offsets in the file `a` is in) touch, nested archives walked; true
/// for entries whose size or digest differs from the same entry of `orig`.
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
        let changed = o.is_none_or(|o| o.size != e.size || o.digest != e.digest);
        out.push((format!("{}/{}", a.label, ctx.name(e)), changed));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A refusal is tried again until it passes; any other error comes back at once.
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
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn files_name_the_entries_they_change() {
        assert_eq!(target("data.rpf/data/lang/american_final.rpf/global.json"), "data.rpf/data/lang/american_final.rpf/global");
        assert_eq!(target("data.rpf/ui/x.ztd/tex_a.png"), "data.rpf/ui/x.ztd");
        assert_eq!(target("data.rpf/ui/x.ztd/tex_a.dds"), "data.rpf/ui/x.ztd");
        assert_eq!(target("audio.rpf/sfx/a.rpf/640c6721c3a9c4a4/001_ca81e8bd.opus"), "audio.rpf/sfx/a.rpf/640c6721c3a9c4a4");
        assert_eq!(target("common.rpf/data/version.txt"), "common.rpf/data/version.txt");
        assert_eq!(target("data/ttdb/ui/ttdb_ui.ttpf/filter_story.png"), "data/ttdb/ui/ttdb_ui.ttpf");
    }

    /// A path that names an entry itself is a whole file, whatever its extension: two mods replacing one
    /// .xml entry do not merge, and the entry keeps its .xml in the report.
    #[test]
    fn a_whole_file_with_a_converted_extension_is_a_whole_file() {
        let f = "common.rpf/data/water.xml";
        let mods = ["xa", "xb"].map(|n| json!({ "name": n, "files": [f] })).to_vec();
        let st = State { root: PathBuf::new(), mods, deployed: Vec::new(), built_for: String::new() };
        let c = conflicts(&st, &|p| Ok(p == f)).unwrap();
        assert_eq!(c[f], vec![("xa".to_string(), false), ("xb".to_string(), false)]);
        assert_eq!(outcome(&c[f]), "xb's whole file replaces what the mods before it did");
        assert!(conflicts(&st, &|_| Ok(false)).unwrap().contains_key("common.rpf/data/water"));
    }

    /// A mod that ships a whole file and an edit of one entry is listed as both, in file order.
    #[test]
    fn a_mod_with_a_whole_file_and_an_edit_is_listed_as_both() {
        let mods = vec![json!({ "name": "xa", "files": ["a.rpf/t", "a.rpf/t.json"] }), json!({ "name": "xb", "files": ["a.rpf/t.json"] })];
        let st = State { root: PathBuf::new(), mods, deployed: Vec::new(), built_for: String::new() };
        let c = conflicts(&st, &|_| Ok(false)).unwrap();
        assert_eq!(outcome(&c["a.rpf/t"]), "xa's whole file is the entry; the edits of xa, xb are applied on top of it");
    }

    /// `diff --mods` names a mod whose file is the game's own .xml entry; it used to strip the extension.
    #[test]
    fn diff_names_a_mod_that_replaces_an_xml_entry() {
        use crate::package::{Diff, Row};
        let row = |p: &str| Row { path: p.into(), size: 1, stored: 1, digest: None };
        let d = Diff { added: Vec::new(), removed: Vec::new(), changed: vec![(row("common.rpf/data/dlclist.xml"), row("common.rpf/data/dlclist.xml")), (row("a.rpf/t"), row("a.rpf/t"))] };
        let mods = vec![json!({ "name": "xa", "files": ["common.rpf/data/dlclist.xml", "a.rpf/t.json", "a.rpf/other.json"] })];
        let st = State { root: PathBuf::new(), mods, deployed: Vec::new(), built_for: String::new() };
        let h = hit_by(&st, &d);
        let got: Vec<_> = h.iter().map(|h| h.1.as_str()).collect();
        assert_eq!(got, ["common.rpf/data/dlclist.xml", "a.rpf/t"]);
    }

    #[test]
    fn the_conflict_report_says_what_deploy_does() {
        let m = |l: &[(&str, bool)]| outcome(&l.iter().map(|(n, c)| (n.to_string(), *c)).collect::<Vec<_>>());
        assert_eq!(m(&[("a", true), ("b", true)]), "their edits merge; b wins where two change the same thing");
        assert_eq!(m(&[("a", true), ("b", false)]), "b's whole file replaces what the mods before it did");
        assert_eq!(m(&[("a", false), ("b", true), ("c", true)]), "a's whole file is the entry; the edits of b, c are applied on top of it");
        assert_eq!(m(&[("a", false), ("b", false), ("c", true)]), "b's whole file replaces what the mods before it did; the edits of c are applied on top of it");
    }
}
