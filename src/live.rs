//! `vicerpf mod live`: a mod folder packed for the mod loader, then kept in step with it while the game
//! runs. Changed entries are stored uncompressed (in codec 0 chunks where the entry has a chunk
//! table, a resource after its 16 zero bytes), so an edit that keeps an entry's size (a texture, a PSIN value, a raw file of the same length)
//! is written straight into the rebuilt archive the game has open (the loader opens rebuilt archives
//! with write sharing). The new bytes are in the file at once; whether the running game reads the entry
//! again, and when, has not been shown. An edit that changes the size needs a restart, which `mod live`
//! says. An entry stored as one deflate stream (161 in the game) cannot be stored so, and `mod live`
//! refuses a mod that touches one. A texture of a store (src/ttpf.rs) is packed in stored chunks too:
//! its size never changes, so every edit of it goes in place.

use crate::{modpack, mods, unconvert, Ctx};
use anyhow::{bail, ensure, Context, Result};
use std::collections::BTreeMap;
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The files of one entry: (the member name `unconvert` takes, or "" for a raw file; the file).
type Group = Vec<(String, PathBuf)>;

/// The mod's files grouped by the entry they change (its path in the package).
fn groups(src: &Path) -> Result<BTreeMap<String, Group>> {
    let mut by: BTreeMap<String, Group> = BTreeMap::new();
    for (rel, file) in modpack::files(src)?.into_iter().filter(|f| f.0 != mods::MANIFEST) {
        let t = mods::target(&rel);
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

/// Writes `bytes` over `target` in the rebuilt archive under `out`, when it has room for exactly them.
fn write_in_place(ctx: &Ctx, out: &Path, target: &str, bytes: &[u8]) -> Result<()> {
    let (a, e) = ctx.open(&format!("{}/{target}", out.display()))?;
    let e = e.with_context(|| format!("{target} is an archive"))?;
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

pub fn live(ctx: &Ctx, game: &Path, src: &Path, out: &Path) -> Result<()> {
    let list: Vec<_> = modpack::files(src)?.into_iter().filter(|f| f.0 != mods::MANIFEST).collect();
    ensure!(!list.is_empty(), "{} holds no files", src.display());
    modpack::pack_files_with(ctx, game, list, out, true)?;
    let mut seen: BTreeMap<String, Vec<Option<SystemTime>>> = groups(src)?.iter().map(|(t, g)| (t.clone(), stamp(g))).collect();
    println!("watching {} (Ctrl+C stops); same-size edits go into the running game's archives", src.display());
    loop {
        std::thread::sleep(std::time::Duration::from_millis(700));
        let Ok(now) = groups(src) else { continue };
        for (t, g) in &now {
            let st = stamp(g);
            if seen.get(t) == Some(&st) {
                continue;
            }
            seen.insert(t.clone(), st);
            let done = if t.to_ascii_lowercase().ends_with(".ttpf") {
                crate::ttpf::write_in_place(&out.join(t), g)
            } else {
                contents(ctx, game, t, g).and_then(|b| write_in_place(ctx, out, t, &b))
            };
            match done {
                Ok(()) => println!("updated {t}"),
                Err(e) => eprintln!("{t}: {e:#}"),
            }
        }
    }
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
}
