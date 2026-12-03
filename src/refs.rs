//! `vicerpf refs`: which entries mention a name, and which names an entry mentions.
//!
//! `refs build` reads every entry once (resources: their virtual block, where references live; AWC
//! audio and entries over the size limit are skipped) and records each known name it finds, keyed by
//! the name's name64 (the hash entries are named by):
//!
//! - text: a string (`names::tokens`, with each of its `names::variants`) whose name64 is a known name;
//! - joaat: an aligned u32 equal to the joaat of a name in the name list;
//! - name64: an aligned u64 equal to an entry's name, named or not.
//!
//! A u32 matches some name of a million by chance about once in 4,000 values, so joaat hits are
//! listed for `refs <name>` (one name: chance hits are rare) but left out of an entry's own list
//! unless asked for. The index is one file beside the name list: the entry paths, then
//! (name64, entry, kind) records sorted by name64, read through a memory map.

use crate::{model, Ctx};
use anyhow::{bail, ensure, Context, Result};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use vicerpf_core::{hash, names};

const MAGIC: &[u8; 8] = b"VRPFREF1";
const KINDS: [&str; 3] = ["text", "joaat", "name64"];

/// The refs index of the game folder `dir`, in the folder of the name list `names`.
pub fn index_path(names: Option<&Path>, dir: &Path) -> Result<PathBuf> {
    let base = names.and_then(|p| p.parent()).context("no data folder: pass --names")?;
    let key = std::fs::canonicalize(dir).with_context(|| dir.display().to_string())?.to_string_lossy().to_ascii_lowercase();
    Ok(base.join("index").join(format!("{:016x}.refs", hash::name64(&key))))
}

/// The name64 of a name as entries are named: lowercase, without the extension.
fn key_of(name: &str) -> u64 {
    let n = name.rsplit('/').next().unwrap_or(name);
    hash::name64(n.rsplit_once('.').map_or(n, |(stem, _)| stem))
}

pub fn build(ctx: &Ctx, dir: &Path, max_mb: u64) -> Result<()> {
    let t0 = std::time::Instant::now();
    let archives = ctx.archives(dir)?;
    let jobs: Vec<_> = archives.iter().flat_map(|a| a.entries.iter().filter(|e| !a.is_archive(e)).map(move |e| (a, e))).collect();
    let paths: Vec<String> = jobs.iter().map(|(a, e)| format!("{}/{}", a.label, ctx.name(e))).collect();
    // the known names: name64 of every entry (named or not) and every listed name, joaat of listed names
    let mut known64: HashSet<u64> = jobs.iter().map(|(_, e)| e.name).collect();
    let mut joaats: HashMap<u32, u64> = HashMap::new();
    for n in ctx.names.all() {
        let k = key_of(n);
        known64.insert(k);
        joaats.entry(hash::joaat(n.rsplit('/').next().unwrap_or(n).rsplit_once('.').map_or(n, |s| s.0))).or_insert(k);
    }
    eprintln!("{} entries, {} known names; reading ...", jobs.len(), known64.len());
    let mut recs: Vec<(u64, u32, u8)> = jobs
        .par_iter()
        .enumerate()
        .flat_map_iter(|(id, (a, e))| {
            let mut found: HashSet<(u64, u8)> = HashSet::new();
            if e.size <= max_mb << 20 {
                if let Ok(d) = a.read(&ctx.exe, e) {
                    if !d.starts_with(b"ADAT") {
                        let d = if e.virt > 0 { &d[..(e.virt as usize).min(d.len())] } else { &d[..] };
                        names::tokens(d, |t| {
                            names::variants(t, |v| {
                                let k = hash::name64(v);
                                if known64.contains(&k) {
                                    found.insert((k, 0));
                                }
                            })
                        });
                        for w in d.chunks_exact(4) {
                            if let Some(&k) = joaats.get(&u32::from_le_bytes(w.try_into().unwrap())) {
                                found.insert((k, 1));
                            }
                        }
                        for w in d.chunks_exact(8) {
                            let v = u64::from_le_bytes(w.try_into().unwrap());
                            if known64.contains(&v) {
                                found.insert((v, 2));
                            }
                        }
                    }
                }
            }
            // an entry does not refer to itself
            found.into_iter().filter(move |&(k, _)| k != e.name).map(move |(k, kind)| (k, id as u32, kind))
        })
        .collect();
    recs.par_sort_unstable();
    let path = index_path(ctx.names.path.as_deref(), dir)?;
    std::fs::create_dir_all(path.parent().unwrap())?;
    let tmp = path.with_extension("refs.partial");
    let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
    let names_blob = paths.join("\n");
    f.write_all(MAGIC)?;
    f.write_all(&(paths.len() as u64).to_le_bytes())?;
    f.write_all(&(names_blob.len() as u64).to_le_bytes())?;
    f.write_all(&(recs.len() as u64).to_le_bytes())?;
    f.write_all(names_blob.as_bytes())?;
    for (k, id, kind) in &recs {
        f.write_all(&k.to_le_bytes())?;
        f.write_all(&(*id | (*kind as u32) << 30).to_le_bytes())?;
    }
    f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    crate::mods::patiently(|| std::fs::rename(&tmp, &path))?;
    println!("{} references from {} entries in {:.0?}: {}", recs.len(), jobs.len(), t0.elapsed(), path.display());
    Ok(())
}

struct Index {
    map: memmap2::Mmap,
    paths: Vec<String>,
    recs: usize,
    at: usize,
}

impl Index {
    fn open(ctx: &Ctx, dir: &Path) -> Result<Index> {
        let path = index_path(ctx.names.path.as_deref(), dir)?;
        let f = std::fs::File::open(&path).with_context(|| format!("no reference index for {}: run `vicerpf refs build`", dir.display()))?;
        // SAFETY: the file is only replaced by renaming a new one over it, never written in place
        let map = unsafe { memmap2::Mmap::map(&f)? };
        ensure!(map.starts_with(MAGIC), "{} is not a reference index", path.display());
        let rd = |o: usize| u64::from_le_bytes(map[o..o + 8].try_into().unwrap()) as usize;
        let (n, blob, recs) = (rd(8), rd(16), rd(24));
        let paths: Vec<String> = std::str::from_utf8(&map[32..32 + blob])?.split('\n').map(String::from).collect();
        ensure!(paths.len() == n && map.len() == 32 + blob + recs * 12, "the reference index is damaged: run `vicerpf refs build`");
        Ok(Index { at: 32 + blob, map, paths, recs })
    }
    fn rec(&self, i: usize) -> (u64, usize, u8) {
        let o = self.at + i * 12;
        let v = u32::from_le_bytes(self.map[o + 8..o + 12].try_into().unwrap());
        (u64::from_le_bytes(self.map[o..o + 8].try_into().unwrap()), (v & 0x3FFF_FFFF) as usize, (v >> 30) as u8)
    }
    /// The records for `key` (binary search).
    fn by_key(&self, key: u64) -> Vec<(usize, u8)> {
        let (mut lo, mut hi) = (0, self.recs);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.rec(mid).0 < key { lo = mid + 1 } else { hi = mid }
        }
        (lo..self.recs).map(|i| self.rec(i)).take_while(|r| r.0 == key).map(|r| (r.1, r.2)).collect()
    }
}

/// `vicerpf refs <dir> <what>`: entries that mention `what` (a name, or an entry's path), and when it
/// is an entry, the entries it mentions.
pub fn query(ctx: &Ctx, dir: &Path, what: &str, all: bool, out: &mut dyn Write) -> Result<()> {
    let ix = Index::open(ctx, dir)?;
    let entry = ix.paths.iter().position(|p| p.eq_ignore_ascii_case(what.trim_start_matches('/')));
    let key = match entry {
        Some(_) => key_of(what),
        None => match what.strip_prefix("0x").and_then(|h| u64::from_str_radix(h, 16).ok()) {
            Some(h) => h,
            None => key_of(what),
        },
    };
    let mut users = ix.by_key(key);
    users.sort_by(|a, b| ix.paths[a.0].cmp(&ix.paths[b.0]).then(a.1.cmp(&b.1)));
    users.dedup_by_key(|u| u.0);
    for (id, kind) in &users {
        if ctx.json {
            writeln!(out, "{}", serde_json::json!({ "used_by": ix.paths[*id], "as": KINDS[*kind as usize] }))?;
        } else {
            writeln!(out, "used by  {}  ({})", ix.paths[*id], KINDS[*kind as usize])?;
        }
    }
    let mut uses = 0;
    if let Some(id) = entry {
        // names this entry mentions that are entries: a scan of the records (sorted by name, not entry)
        let by_name: HashMap<u64, Vec<usize>> = ix.paths.iter().enumerate().fold(HashMap::new(), |mut m, (i, p)| {
            m.entry(key_of(p)).or_default().push(i);
            m
        });
        let mut seen = HashSet::new();
        for i in 0..ix.recs {
            let (k, e, kind) = ix.rec(i);
            if e != id || (kind == 1 && !all) || !seen.insert(k) {
                continue;
            }
            for &t in by_name.get(&k).into_iter().flatten() {
                uses += 1;
                if ctx.json {
                    writeln!(out, "{}", serde_json::json!({ "uses": ix.paths[t], "as": KINDS[kind as usize] }))?;
                } else {
                    writeln!(out, "uses     {}  ({})", ix.paths[t], KINDS[kind as usize])?;
                }
            }
        }
    }
    // a model: the textures its shaders name, and where each is held
    let mut textures = None;
    if let Some(id) = entry.filter(|&id| ["dr", "dd", "ft"].iter().any(|x| ix.paths[id].ends_with(&ctx.exe.platform.ext(x)))) {
        let ds = ctx.open(&format!("{}/{}", dir.display(), ix.paths[id])).and_then(|(a, e)| {
            let e = e.context("not an entry")?;
            model::drawables(&a.read(&ctx.exe, &e)?, e.virt as usize)
        });
        // a model that does not decode keeps the lists above, and says so
        let decoded = ds.is_ok();
        let ds = ds.unwrap_or_else(|err| {
            eprintln!("{}: its textures cannot be listed: {err:#}", ix.paths[id]);
            Vec::new()
        });
        let stores = model::Stores::open(dir);
        // dictionaries come from the full-text index (`search`), which has their textures' hashes; None without it
        let dicts = |h: u64| crate::search::dictionaries(ctx.exe.platform, ctx.names.path.as_deref(), dir, h).ok();
        let list = model_textures(&ds, |h| stores.file(h), dicts);
        for (h, store, dicts) in &list {
            let name = ctx.names.get(*h);
            let store = store.map(|p| p.strip_prefix(dir).unwrap_or(p).to_string_lossy().replace('\\', "/"));
            if ctx.json {
                writeln!(out, "{}", serde_json::json!({ "texture": format!("{h:016x}"), "name": name, "store": store, "dictionaries": dicts }))?;
            } else {
                let at: Vec<String> = store.map(|s| format!("store {s}")).into_iter().chain(dicts.iter().flatten().map(|d| format!("dictionary {d}"))).collect();
                let name = name.map_or(format!("{h:016x}"), |n| format!("{n} ({h:016x})"));
                let none = if dicts.is_some() { "in no store or dictionary".to_string() } else { format!("in no store (for dictionaries: `vicerpf search {} build`)", dir.display()) };
                writeln!(out, "texture  {name}  {}", if at.is_empty() { none } else { at.join(", ") })?;
            }
        }
        textures = decoded.then_some(list.len());
    }
    if !ctx.json {
        let tex = textures.map_or(String::new(), |n| format!("; its shaders name {n} texture{}", if n == 1 { "" } else { "s" }));
        writeln!(out, "{} entries use it{}{tex}", users.len(), if entry.is_some() { format!("; it uses {uses}{}", if all { "" } else { " (--all adds joaat matches)" }) } else { String::new() })?;
    }
    if users.is_empty() && uses == 0 && entry.is_none() && !ix.paths.iter().any(|p| key_of(p) == key) {
        bail!("{what}: no entry mentions it");
    }
    Ok(())
}

/// The hash a model's texture reference holds for "no texture" (docs/FORMAT.md, Models).
const NO_TEXTURE: u64 = 0x5D7A_3A87_CC19_967D;

/// The textures the drawables' shaders name, each once in the order met, with the store file and the
/// dictionaries that hold it.
/// shortcut: only the diffuse maps, the one texture of a shader that model.rs reads; the other
/// textures (bump, specular) need that reader to return them.
fn model_textures<'a, D>(ds: &[model::Drawable], store: impl Fn(u64) -> Option<&'a Path>, dicts: impl Fn(u64) -> D) -> Vec<(u64, Option<&'a Path>, D)> {
    let mut seen = HashSet::new();
    ds.iter().flat_map(|d| d.diffuse.iter().flatten()).filter(|&&h| h != NO_TEXTURE && seen.insert(h)).map(|&h| (h, store(h), dicts(h))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A model with one texture (named twice, and "no texture" once): one row, with its store and
    /// its dictionary.
    #[test]
    fn a_models_texture_and_where_it_is() {
        let d = model::Drawable { geometries: Vec::new(), diffuse: vec![Some(0xAB), None, Some(NO_TEXTURE), Some(0xAB)], bones: Vec::new(), name: String::new() };
        let store = PathBuf::from("data/ttdb/a.ttpf");
        let got = model_textures(&[d], |h| (h == 0xAB).then_some(store.as_path()), |h| if h == 0xAB { vec!["x.rpf/t.ztd".into()] } else { Vec::new() });
        assert_eq!(got, [(0xAB, Some(store.as_path()), vec!["x.rpf/t.ztd".to_string()])]);
    }
}
