//! `vicerpf mod live`: a mod folder packed for the mod loader, then kept in step with it while the game
//! runs. Changed entries are stored uncompressed (in codec 0 chunks where the entry has a chunk
//! table, a resource after its 16 zero bytes), so an edit that keeps an entry's size (a texture, a PSIN value, a raw file of the same length)
//! is written straight into the rebuilt archive the game has open (the loader opens rebuilt archives
//! with write sharing). The new bytes are in the file at once; whether the running game reads the entry
//! again, and when, has not been shown. An edit that changes the size needs a restart, which `mod live`
//! says. An entry stored as one deflate stream (161 in the game) cannot be stored so, and `mod live`
//! refuses a mod that touches one. A texture of a store (src/ttpf.rs) is packed in stored chunks too:
//! its size never changes, so every edit of it goes in place.
//!
//! Each write reads the archive's table of contents again from the file, and stops `mod live` when the
//! entry is no longer where it was packed (something else rebuilt the archive). Into the managed mods
//! folder (its `rpf`, the default) the installed mods are packed with the live one and the archives are
//! listed in `mods.json`; when `mod live` stops (Ctrl+C) they are rebuilt from the installed mods alone.

use crate::{modpack, mods, unconvert, Ctx};
use anyhow::{bail, ensure, Context, Result};
use std::collections::BTreeMap;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

/// The files of one entry: (the member name `unconvert` takes, or "" for a raw file; the file).
type Group = Vec<(String, PathBuf)>;

/// The mod's files grouped by the entry they change (its path in the package). A file whose path names
/// an entry of the game is that entry's whole file whatever its extension (`is_entry`, kept in `known`).
/// A file whose path is not plain is left out, said once: edits are written by that path below the output folder.
fn groups(ctx: &Ctx, game: &Path, src: &Path, known: &mut BTreeMap<String, bool>) -> Result<BTreeMap<String, Group>> {
    let exts = mods::plugin_exts(ctx);
    let mut by: BTreeMap<String, Group> = BTreeMap::new();
    for (rel, file) in modpack::files(src)?.into_iter().filter(|f| f.0 != mods::MANIFEST) {
        if !mods::plain(&rel) {
            if known.insert(rel, false).is_none() {
                eprintln!("warning: {}: not a plain name, so its edits are not followed: rename it", file.display());
            }
            continue;
        }
        let mut t = mods::target(&rel, &exts);
        if t != rel {
            let whole = match known.get(&rel) {
                Some(&w) => w,
                None => *known.entry(rel.clone()).or_insert(mods::is_entry(ctx, game, &rel)?),
            };
            if whole {
                t = rel.clone();
            }
        }
        let member = if t == rel { String::new() } else if let Some(m) = rel.strip_prefix(&format!("{t}/")) { m.to_string() } else { rel[t.len()..].to_string() };
        by.entry(t).or_default().push((member, file));
    }
    Ok(by)
}

fn stamp(g: &Group) -> Vec<Option<SystemTime>> {
    g.iter().map(|(_, f)| std::fs::metadata(f).and_then(|m| m.modified()).ok()).collect()
}

/// The new contents of `target` from its files. A whole file is the base the edits go on, as in
/// `mod pack` (it sorts before the edits of its entry, which is the order pack follows).
fn contents(ctx: &Ctx, game: &Path, target: &str, g: &Group) -> Result<Vec<u8>> {
    let (raw, edits): (Group, Group) = g.iter().cloned().partition(|(m, _)| m.is_empty());
    let raw = raw.first().map(|(_, f)| std::fs::read(f)).transpose()?;
    if edits.is_empty() {
        if let Some(raw) = raw {
            return Ok(raw);
        }
    }
    let (a, e) = ctx.open(&format!("{}/{target}", game.display()))?;
    let e = e.with_context(|| format!("{target} is an archive"))?;
    let base = match raw {
        Some(raw) => raw,
        None => a.read(&ctx.exe, &e)?,
    };
    unconvert::entry(&ctx.plugins, ctx.exe.platform, &base, &ctx.name(&e), e.virt, &edits)
}

/// The archive under `out` was rebuilt by something else since `mod live` packed it.
#[derive(Debug)]
struct Rebuilt(String);
impl std::fmt::Display for Rebuilt {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Rebuilt {}

/// Where the rebuilt archive under `out` holds `target` now, read from the file (not a map of it):
/// (its offset in the file, its stored length).
fn place(ctx: &Ctx, out: &Path, target: &str) -> Result<(u64, u64)> {
    let (a, e) = ctx.open_unmapped(&format!("{}/{target}", out.display()))?;
    let e = e.with_context(|| format!("{target} is an archive"))?;
    Ok((a.base + e.offset, e.stored))
}

/// Writes `bytes` over `target` in the rebuilt archive under `out`, when it has room for exactly them
/// and the entry is still at `packed` (where `place` found it after the pack).
fn write_in_place(ctx: &Ctx, out: &Path, target: &str, bytes: &[u8], packed: Option<(u64, u64)>) -> Result<()> {
    let (a, e) = ctx.open_unmapped(&format!("{}/{target}", out.display()))?;
    let e = e.with_context(|| format!("{target} is an archive"))?;
    if packed.is_some_and(|p| p != (a.base + e.offset, e.stored)) {
        bail!(Rebuilt(format!("{}: rebuilt since mod live packed it ({target} has moved): mod live stops; start it again", a.path.display())));
    }
    if bytes.len() as u64 != e.size {
        bail!("{target} is now {} bytes, {} before: restart the game (mod live packs it again)", bytes.len(), e.size);
    }
    // The form `mod live` packed it in: the contents as they are (after 16 zero bytes for a resource),
    // in stored chunks if in any.
    let stored = vicerpf_core::write::raw_stored(bytes, e.virt)?;
    let plain = e.cipher.is_none() && stored.len() as u64 == e.stored && e.chunks.iter().all(|c| c.codec == 0) && (e.virt == 0 || !e.chunks.is_empty());
    ensure!(plain, "{target} is not stored for live edits in the rebuilt archive: run mod live again");
    let mut f = std::fs::OpenOptions::new().write(true).open(&a.path).with_context(|| format!("opening {}", a.path.display()))?;
    f.seek(SeekFrom::Start(a.base + e.offset))?;
    f.write_all(&stored)?;
    f.sync_data()?;
    Ok(())
}

static STOP: AtomicBool = AtomicBool::new(false);

/// Ctrl+C (or the console closing) ends `mod live` at its next look at the folder rather than at once,
/// so that it can rebuild the mods folder's archives without its edits.
fn stop_on_ctrl_c() {
    #[cfg(windows)]
    {
        extern "system" fn handler(_: u32) -> i32 {
            STOP.store(true, Ordering::SeqCst);
            1
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn SetConsoleCtrlHandler(h: Option<extern "system" fn(u32) -> i32>, add: i32) -> i32;
        }
        unsafe { SetConsoleCtrlHandler(Some(handler), 1) };
    }
    #[cfg(unix)]
    {
        extern "C" fn handler(_: i32) {
            STOP.store(true, Ordering::SeqCst);
        }
        extern "C" {
            fn signal(sig: i32, h: extern "C" fn(i32)) -> usize;
        }
        // SIGINT, SIGTERM
        unsafe { (signal(2, handler), signal(15, handler)) };
    }
}

/// An error when the mods folder `root` is in the mod folder `src`, or can't be looked at. Only the default one (not
/// `given` by --out) may be missing: it is made later.
fn check_root(src: &Path, root: &Path, given: bool) -> Result<()> {
    match root.canonicalize() {
        Ok(r) => ensure!(!r.starts_with(src.canonicalize()?), "{}: a mods folder in the mod folder: choose another --out", r.display()),
        Err(e) if !given && e.kind() == std::io::ErrorKind::NotFound && !root.is_symlink() => {}
        Err(e) => return Err(e).with_context(|| format!("reading {}", root.display())),
    }
    Ok(())
}

/// `mod live` of `src` into `out` (none: the managed mods folder's rpf). An `rpf` folder beside a mods
/// folder's `vicerpf\mods.json` is managed too.
pub fn live(ctx: &Ctx, game: &Path, src: &Path, out: Option<&Path>, stop_on_stdin_close: bool) -> Result<()> {
    let mut warnings = Vec::new();
    let list = modpack::mod_files(src, &mut warnings)?;
    for w in &warnings {
        eprintln!("warning: {w}");
    }
    ensure!(!list.is_empty(), "{} holds no files", src.display());
    // absolute: the folder of a bare `rpf` is the current one, and its parent as given is an empty path
    let given = out.map(std::path::absolute).transpose()?;
    let (out, root) = match given.as_deref() {
        None => {
            let r = mods::default_root()?;
            (r.join("rpf"), Some(r))
        }
        Some(o) => (o.to_path_buf(), o.parent().filter(|r| o.file_name().is_some_and(|n| n.eq_ignore_ascii_case("rpf")) && r.join("vicerpf").join("mods.json").is_file()).map(Path::to_path_buf)),
    };
    if let Some(r) = &root {
        check_root(src, r, given.is_some())?;
    }
    modpack::check_out(src, &out)?;
    let (lock, mut files) = match &root {
        Some(r) => mods::installed(r).map(|(l, f)| (Some(l), f))?,
        None => (None, Vec::new()),
    };
    if !files.is_empty() {
        println!("the installed mods are packed with it ({} files), under it in the load order; they get their own archives back when mod live stops", files.len());
    }
    files.extend(list);
    stop_on_ctrl_c();
    if stop_on_stdin_close {
        // the window that started it holds the other end: closing it (or the window ending) stops it as Ctrl+C does
        std::thread::spawn(|| {
            let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
            STOP.store(true, Ordering::SeqCst);
        });
    }
    let written = modpack::pack_files_with(ctx, game, files, &out, true)?;
    if let (Some(r), Some(l)) = (&root, &lock) {
        mods::track(l, r, game, src, &written)?;
    }
    // watching runs unlocked: an install meanwhile rebuilds the archives, and watch stops on that
    drop(lock);
    let r = watch(ctx, game, src, &out);
    if let Some(r) = &root {
        mods::redeploy(ctx, game, r)?;
        println!("mod live stopped: the archives in {} are the installed mods' again", out.display());
    }
    r
}

/// Writes the edits of `src` into the archives under `out` until Ctrl+C, or until an archive is found
/// rebuilt by something else.
fn watch(ctx: &Ctx, game: &Path, src: &Path, out: &Path) -> Result<()> {
    let mut known = BTreeMap::new();
    let first = groups(ctx, game, src, &mut known)?;
    let mut seen: BTreeMap<String, Vec<Option<SystemTime>>> = first.iter().map(|(t, g)| (t.clone(), stamp(g))).collect();
    let packed: BTreeMap<String, (u64, u64)> = first.keys().filter(|t| !t.to_ascii_lowercase().ends_with(".ttpf")).filter_map(|t| Some((t.clone(), place(ctx, out, t).ok()?))).collect();
    println!("watching {} (Ctrl+C stops); same-size edits go into the running game's archives", src.display());
    while !STOP.load(Ordering::SeqCst) {
        std::thread::sleep(std::time::Duration::from_millis(700));
        let Ok(now) = groups(ctx, game, src, &mut known) else { continue };
        for (t, g) in &now {
            let st = stamp(g);
            if seen.get(t) == Some(&st) {
                continue;
            }
            seen.insert(t.clone(), st);
            let done = if t.to_ascii_lowercase().ends_with(".ttpf") {
                crate::ttpf::write_in_place(&out.join(t), g)
            } else {
                contents(ctx, game, t, g).and_then(|b| write_in_place(ctx, out, t, &b, packed.get(t).copied()))
            };
            match done {
                Ok(()) => println!("updated {t}"),
                Err(e) if e.is::<Rebuilt>() => return Err(e),
                Err(e) => eprintln!("{t}: {e:#}"),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modpack::tests::{archive, ctx};
    use crate::texttable::{self, tests::table};
    use vicerpf_core::rpf::{COL_LOC, COL_NAME};

    /// A whole file and an edit of one entry make the contents the way `mod pack` does: the edit goes on
    /// top of the whole file, not of the game's entry.
    #[test]
    fn a_whole_file_is_the_base_of_the_edits_of_its_entry() {
        let ctx = ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-livebase-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        archive(&ctx, &dir.join("x.rpf"), &[(COL_LOC, 24), (COL_NAME, 8)], vec![("lang", None, table())]);
        let mut raw = table();
        raw[0xF0] = 0xAA; // a byte of the whole file that the game's table does not have
        let (raw_f, edit_f) = (dir.join("lang.raw"), dir.join("lang.json"));
        std::fs::write(&raw_f, &raw).unwrap();
        std::fs::write(&edit_f, br#"{"0x7C407083": "Edit"}"#).unwrap();
        let g: Group = vec![(String::new(), raw_f), (".json".to_string(), edit_f)];
        let got = contents(&ctx, &dir, "x.rpf/lang", &g).unwrap();
        assert_eq!((got[0xF0], texttable::entries(&got).unwrap().unwrap()[0].1.clone()), (0xAA, "Edit".to_string()));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `live` ends at once when told to before it starts: only its pack runs.
    #[cfg(unix)]
    fn live_once(manifest: bool) {
        STOP.store(true, Ordering::SeqCst);
        modpack::tests::refuses_a_name_that_is_not_plain("live", manifest, |c, g, s, o| live(c, g, s, Some(&o.join("packed")), false));
    }

    #[test]
    fn live_refuses_output_through_links() {
        STOP.store(true, Ordering::SeqCst);
        modpack::tests::refuses_output_through_links("live", |c, g, s, _, o| live(c, g, s, Some(o), false));
    }

    const LIST: &[u8] = br#"{"mods": [], "undo": [["../../mine/b.txt", false]]}"#;

    /// `modpack::tests::linked_field` in a folder of its own, with a mods folder in the mod.
    fn mods_folder_in_the_mod(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("vicerpf-{name}-{}", std::process::id()));
        modpack::tests::linked_field(&modpack::tests::ctx(), &dir);
        for d in ["mod/rpf", "mod/vicerpf"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        std::fs::write(dir.join("g/appxmanifest.xml"), r#"<Package><Identity Name="x" Version="1.0.2.1" /></Package>"#).unwrap();
        std::fs::write(dir.join("mod/vicerpf/mods.json"), LIST).unwrap();
        dir
    }

    /// A folder of the mod is no mods folder, whatever is in it: refused before its list is read.
    #[test]
    fn live_takes_no_mods_folder_in_the_mod() {
        let (ctx, dir) = (modpack::tests::ctx(), mods_folder_in_the_mod("livein"));
        STOP.store(true, Ordering::SeqCst);
        let r = live(&ctx, &dir.join("g"), &dir.join("mod"), Some(&dir.join("mod/rpf")), false);
        assert!(std::fs::read(dir.join("mine/b.txt")).is_ok_and(|b| b == b"mine"), "{r:?}");
        assert!(std::fs::read(dir.join("mod/vicerpf/mods.json")).unwrap() == LIST, "{r:?}");
        assert!(format!("{:#}", r.unwrap_err()).contains("choose another --out"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Only a default mods folder that is not there yet passes without a look; one that can't be read stops.
    #[test]
    fn a_mods_folder_that_cannot_be_read_stops() {
        let dir = std::env::temp_dir().join(format!("vicerpf-liveroot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("mod/in")).unwrap();
        mods::tests::link(&dir.join("gone"), &dir.join("dangling"));
        let check = |root: &str, given| check_root(&dir.join("mod"), &dir.join(root), given);
        check("none", false).unwrap();
        for (root, given) in [("none", true), ("dangling", false), ("dangling", true), ("mod/in", false), ("mod/in", true)] {
            assert!(check(root, given).is_err(), "{root} {given}");
        }
        assert!(check_root(&dir.join("mod"), Path::new(""), true).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The same by a relative path, from the mod folder and from others. The current folder is the whole
    /// process's, so each path is tried in a process of its own: this test again, with OUT set.
    #[test]
    fn live_takes_no_mods_folder_in_the_mod_by_a_relative_path() {
        const OUT: &str = "VICERPF_TEST_LIVE_OUT";
        if let Some(out) = std::env::var_os(OUT) {
            let dir = std::path::PathBuf::from(std::env::var_os("VICERPF_TEST_LIVE_DIR").unwrap());
            STOP.store(true, Ordering::SeqCst);
            let r = live(&modpack::tests::ctx(), &dir.join("g"), &dir.join("mod"), Some(Path::new(&out)), false);
            let e = format!("{:#}", r.unwrap_err());
            assert!(e.contains("a mods folder in the mod folder: choose another --out"), "{e}");
            return;
        }
        let mut wrong = Vec::new();
        for (at, out) in [("mod", "rpf"), ("mod", "./rpf"), ("", "mod/rpf"), ("mod/common.rpf", "../rpf"), ("mod/rpf", "../rpf")] {
            let dir = mods_folder_in_the_mod("liverel");
            let name = "live::tests::live_takes_no_mods_folder_in_the_mod_by_a_relative_path";
            let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
            cmd.args([name, "--exact", "--nocapture"]).current_dir(dir.join(at)).env(OUT, out).env("VICERPF_TEST_LIVE_DIR", &dir);
            let o = cmd.output().unwrap();
            let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
            let same = std::fs::read(dir.join("mine/b.txt")).is_ok_and(|b| b == b"mine") && std::fs::read(dir.join("mod/vicerpf/mods.json")).is_ok_and(|b| b == LIST);
            if !o.status.success() || !said.contains("1 passed") || !same {
                wrong.push(format!("{out} from {at:?}, files as they were: {same}\n{said}"));
            }
            std::fs::remove_dir_all(&dir).unwrap();
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[cfg(unix)]
    #[test]
    fn live_takes_plain_names_only() {
        live_once(false);
    }

    #[cfg(unix)]
    #[test]
    fn live_takes_plain_names_only_with_a_manifest() {
        live_once(true);
    }

    /// A file whose name is not plain, put in the mod folder while `mod live` runs, is not followed; the
    /// others are.
    #[cfg(unix)]
    #[test]
    fn live_follows_plain_names_only() {
        let ctx = ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-liveplain-{}", std::process::id()));
        let (game, src) = (dir.join("game"), dir.join("src"));
        std::fs::create_dir_all(src.join("x.rpf")).unwrap();
        std::fs::create_dir_all(&game).unwrap();
        archive(&ctx, &game.join("x.rpf"), &[(COL_LOC, 24), (COL_NAME, 8)], vec![("b.txt", None, b"b".to_vec())]);
        std::fs::write(src.join("x.rpf/b.txt"), b"c").unwrap();
        std::fs::write(src.join(r"..\game\x.rpf\b.txt"), b"c").unwrap();
        let g = groups(&ctx, &game, &src, &mut BTreeMap::new()).unwrap();
        assert_eq!(g.keys().collect::<Vec<_>>(), ["x.rpf/b.txt"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// An edit after the archive was rebuilt by something else (another pack into the same folder) is
    /// written at the entry's place in the new file, read from the file; when the entry has moved,
    /// `mod live` stops rather than write. A file that names an entry ending in .xml is that entry's.
    #[test]
    fn an_edit_after_a_rebuild_goes_where_the_entry_is_now_or_stops() {
        let ctx = ctx();
        let dir = std::env::temp_dir().join(format!("vicerpf-livestale-{}", std::process::id()));
        let (game, out, src) = (dir.join("game"), dir.join("out"), dir.join("src"));
        std::fs::create_dir_all(src.join("x.rpf")).unwrap();
        std::fs::create_dir_all(&game).unwrap();
        archive(&ctx, &game.join("x.rpf"), &[(COL_LOC, 24), (COL_NAME, 8)], vec![("a.xml", None, vec![b'a'; 3000]), ("b.txt", None, vec![b'b'; 3000])]);
        let a_file = src.join("x.rpf").join("a.xml");
        std::fs::write(&a_file, vec![b'1'; 3000]).unwrap();
        let mut known = BTreeMap::new();
        let g = groups(&ctx, &game, &src, &mut known).unwrap();
        assert_eq!(g.keys().collect::<Vec<_>>(), ["x.rpf/a.xml"]);
        modpack::pack_files_with(&ctx, &game, vec![("x.rpf/a.xml".into(), a_file.clone())], &out, true).unwrap();
        let packed = place(&ctx, &out, "x.rpf/a.xml").unwrap();
        let read = |name: &str| {
            let a = modpack::open_unmapped(&ctx, &out.join("x.rpf")).unwrap();
            let e = a.entries.iter().find(|e| ctx.names_entry(name, e)).unwrap().clone();
            a.read(&ctx.exe, &e).unwrap()
        };
        write_in_place(&ctx, &out, "x.rpf/a.xml", &[b'2'; 3000], Some(packed)).unwrap();
        assert_eq!(read("a.xml"), vec![b'2'; 3000]);
        // the archive as `mod live` used to see it, mapped for the life of the process
        ctx.open(&format!("{}/x.rpf/a.xml", out.display())).unwrap();
        // another pack into the same folder (b.txt grows)
        let b_file = dir.join("b.txt");
        std::fs::write(&b_file, vec![b'c'; 9000]).unwrap();
        modpack::pack_files_with(&ctx, &game, vec![("x.rpf/b.txt".into(), b_file), ("x.rpf/a.xml".into(), a_file)], &out, true).unwrap();
        let now = place(&ctx, &out, "x.rpf/a.xml").unwrap();
        let before = std::fs::read(out.join("x.rpf")).unwrap();
        let e = write_in_place(&ctx, &out, "x.rpf/a.xml", &[b'3'; 3000], Some((now.0 + 16, now.1))).unwrap_err();
        assert!(e.is::<Rebuilt>(), "{e:#}");
        assert_eq!(std::fs::read(out.join("x.rpf")).unwrap(), before);
        // written where the file says it is now: the other entry is untouched
        write_in_place(&ctx, &out, "x.rpf/a.xml", &[b'3'; 3000], Some(now)).unwrap();
        assert_eq!((read("a.xml"), read("b.txt")), (vec![b'3'; 3000], vec![b'c'; 9000]));
        let _ = std::fs::remove_dir_all(dir);
    }
}
