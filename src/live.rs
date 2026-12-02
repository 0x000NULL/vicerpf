//! `vicerpf mod live`: a mod folder packed for the mod loader, then kept in step with it while the game
//! runs. Changed entries are stored uncompressed (in codec 0 chunks where the entry has a chunk
//! table, a resource after its 16 zero bytes), so an edit that keeps an entry's size (a texture, a PSIN value, a raw file of the same length)
//! is written straight into the rebuilt archive the game has open (the loader opens rebuilt archives
//! with write sharing). The new bytes are in the file at once; whether the running game reads the entry
//! again, and when, has not been shown. An edit that changes the size needs a restart, which `mod live`
//! says. An entry stored as one deflate stream (161 in the game) cannot be stored so, and `mod live`
//! refuses a mod that touches one.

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

/// The new contents of `target` from its files.
fn contents(ctx: &Ctx, game: &Path, target: &str, g: &Group) -> Result<Vec<u8>> {
    if let [(m, f)] = &g[..] {
        if m.is_empty() {
            return Ok(std::fs::read(f)?);
        }
    }
    let (a, e) = ctx.open(&format!("{}/{target}", game.display()))?;
    let e = e.with_context(|| format!("{target} is an archive"))?;
    unconvert::entry(&ctx.plugins, &a.read(&ctx.exe, &e)?, &ctx.name(&e), e.virt, g)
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
            match contents(ctx, game, t, g).and_then(|b| write_in_place(ctx, out, t, &b)) {
                Ok(()) => println!("updated {t}"),
                Err(e) => eprintln!("{t}: {e:#}"),
            }
        }
    }
}
