//! `vicerpf mod pack`: loose files laid out like the package (`common.rpf/data/version.txt`,
//! `data.rpf/data/credits/credits.rpf/scroll_final/writing.zmt`) into rebuilt archives, for the mod
//! loader (tools/modloader) to give the game in place of its own. Each archive is rebuilt once, with
//! every file meant for it and for the archives nested in it. `vicerpf mod check` does the same work
//! without writing, and lists every problem instead of stopping at the first.

use crate::{texttable, unconvert, Ctx};
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use vicerpf_core::{rpf::Archive, write};

/// The files under `dir`, by their path relative to it (with '/').
pub fn files(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for f in std::fs::read_dir(&d).with_context(|| format!("reading {}", d.display()))? {
            let p = f?.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push((p.strip_prefix(dir).unwrap().to_string_lossy().replace('\\', "/"), p));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// What a pack or a check found: errors stop a pack, warnings do not.
#[derive(Default)]
pub struct Report {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
    /// store new contents uncompressed (`mod live`: an edit of the same size can then be written in place)
    pub stored: bool,
}

/// What kind of contents `d` is, by its magic, for the ones a raw replacement must keep.
fn kind(d: &[u8]) -> Option<&'static str> {
    Some(match () {
        _ if d.starts_with(b"PSIN") => "a PSIN file",
        _ if d.starts_with(b"ADAT") => "an AWC file",
        _ if d.starts_with(b"9FPR") => "an RPF9 archive",
        _ if texttable::is_table(d) => "a text table",
        _ => return None,
    })
}

/// A raw replacement's problems: contents of another kind than the entry's, or a resource whose
/// physical block (pixels, vertices) would not keep its size.
fn check_raw(ctx: &Ctx, a: &Archive, e: &vicerpf_core::rpf::Entry, bytes: &[u8], path: &str, r: &mut Report) {
    let Ok(old) = a.read(&ctx.exe, e) else { return };
    if let Some(k) = kind(&old) {
        if kind(bytes) != Some(k) {
            r.errors.push(format!("{path}: the entry is {k}, the file is not"));
        }
    }
    if e.virt > 0 {
        let phys = e.size - e.virt;
        if (bytes.len() as u64) < phys + 16 || (bytes.len() as u64 - phys) % 16 != 0 {
            r.errors.push(format!("{path}: a resource whose physical block is {phys} bytes; this file ({} bytes) does not keep it", bytes.len()));
        }
        if path.ends_with(".ztd") {
            r.warnings.push(format!("{path}: a whole texture dictionary replaced; PNGs in {path}/ replace single textures, in the game's own format"));
        }
    }
}

/// `a` with `files` (paths relative to it) put in, into `out` (none: only checked).
fn rebuild(ctx: &Ctx, a: &Archive, files: Vec<(Vec<String>, PathBuf)>, out: Option<&mut dyn std::io::Write>, r: &mut Report) -> Result<usize> {
    // each file names an entry of `a` (the longest run of its parts that does), or one inside a nested archive
    let mut changes = Vec::new();
    let mut nested: BTreeMap<usize, Vec<(Vec<String>, PathBuf)>> = BTreeMap::new();
    // converted forms (unconvert.rs): `<entry>.json`, or files in a folder named after the entry
    let mut converted: BTreeMap<usize, Vec<(String, PathBuf)>> = BTreeMap::new();
    let find = |s: &str| a.entries.iter().position(|e| ctx.names_entry(s, e));
    let read = |p: &PathBuf| std::fs::read(p).with_context(|| format!("reading {}", p.display()));
    for (parts, file) in files {
        let found = (1..=parts.len()).rev().find_map(|j| find(&parts[..j].join("/")).map(|i| (j, i)));
        let path = format!("{}/{}", a.label, parts.join("/"));
        match found {
            Some((j, i)) if j < parts.len() && a.is_archive(&a.entries[i]) => nested.entry(i).or_default().push((parts[j..].to_vec(), file)),
            Some((j, i)) if j == parts.len() => {
                let e = &a.entries[i];
                let bytes = read(&file)?;
                check_raw(ctx, a, e, &bytes, &path, r);
                changes.push(write::Change { name: e.name, hash32: e.hash32, ty: e.ty, bytes, raw: e.ty == Some(0) || r.stored });
            }
            Some((j, i)) => converted.entry(i).or_default().push((parts[j..].join("/"), file)),
            None => {
                let plugin_ext = |x: &str| ctx.plugins.iter().any(|p| vicerpf_core::plugin::Converter::ext(p) == x);
                let whole = path.rsplit_once('.').filter(|(_, ext)| unconvert::WHOLE.contains(ext) || plugin_ext(ext)).and_then(|_| {
                    let rel = parts.join("/");
                    let (stem, ext) = rel.rsplit_once('.')?;
                    Some((find(stem)?, ext.to_string()))
                });
                if let Some((i, ext)) = whole {
                    converted.entry(i).or_default().push((format!(".{ext}"), file));
                    continue;
                }
                r.warnings.push(format!("{path}: no such entry, so it is added; the game reads it only where something names it"));
                let (name, ty, hash32) = write::naming(&ctx.exe, &parts.join("/"));
                changes.push(write::Change { name, hash32, ty, bytes: read(&file)?, raw: ty == Some(0) || r.stored });
            }
        }
    }
    for (i, files) in converted {
        let e = &a.entries[i];
        let name = ctx.name(e);
        match unconvert::entry(&ctx.plugins, &a.read(&ctx.exe, e)?, &name, e.virt, &files) {
            Ok(bytes) => changes.push(write::Change { name: e.name, hash32: e.hash32, ty: e.ty, bytes, raw: r.stored }),
            Err(err) => r.errors.push(format!("{}/{name}: {err:#}", a.label)),
        }
    }
    let mut n = changes.len();
    for (i, files) in nested {
        let e = &a.entries[i];
        let inner = a.nested(&ctx.exe, e, &ctx.name(e))?;
        let mut bytes = Vec::new();
        n += rebuild(ctx, &inner, files, out.is_some().then_some(&mut bytes as &mut dyn std::io::Write), r)?;
        changes.push(write::Change { name: e.name, hash32: e.hash32, ty: e.ty, bytes, raw: true });
    }
    if let Some(out) = out {
        if r.errors.is_empty() {
            write::rebuild(&ctx.exe, a, changes, out)?;
        }
    }
    Ok(n)
}

pub fn pack(ctx: &Ctx, game: &Path, src: &Path, out: &Path) -> Result<()> {
    let list: Vec<_> = files(src)?.into_iter().filter(|f| f.0 != crate::mods::MANIFEST).collect();
    if list.is_empty() {
        bail!("{} holds no files", src.display());
    }
    pack_files(ctx, game, list, out).map(|_| ())
}

/// The files by the archive on disk they go into (the longest leading path that is a file of the
/// package): archive -> (its path in the package, [(path inside it, file)]).
type Plan = BTreeMap<PathBuf, (String, Vec<(Vec<String>, PathBuf)>)>;

fn plan(game: &Path, files: Vec<(String, PathBuf)>) -> Result<Plan> {
    let mut by = Plan::new();
    for (rel, file) in files {
        let parts: Vec<&str> = rel.split('/').collect();
        let Some(k) = (1..parts.len()).rev().find(|&k| game.join(parts[..k].join("/")).is_file()) else {
            bail!("{rel}: no archive of {} at the start of this path", game.display());
        };
        let slot = by.entry(game.join(parts[..k].join("/"))).or_insert_with(|| (parts[..k].join("/"), Vec::new()));
        slot.1.push((parts[k..].iter().map(|s| s.to_string()).collect(), file));
    }
    Ok(by)
}

fn print_warnings(r: &Report) {
    for w in &r.warnings {
        eprintln!("warning: {w}");
    }
}

/// Rebuilds the archives `files` (path in the package, file) go into, under `out`; returns the paths
/// of the archives written, relative to `out`. Files of the same path are all used, in order: a later
/// one replaces an earlier one, or for converted forms is merged with it (unconvert.rs).
pub fn pack_files(ctx: &Ctx, game: &Path, files: Vec<(String, PathBuf)>, out: &Path) -> Result<Vec<String>> {
    pack_files_with(ctx, game, files, out, false)
}

/// `pack_files`, new contents uncompressed when `stored`.
pub fn pack_files_with(ctx: &Ctx, game: &Path, files: Vec<(String, PathBuf)>, out: &Path, stored: bool) -> Result<Vec<String>> {
    let mut written = Vec::new();
    for (archive, (rel, files)) in plan(game, files)? {
        let a = Archive::open(&ctx.exe, &archive)?;
        let dest = out.join(&rel);
        std::fs::create_dir_all(dest.parent().unwrap())?;
        // written beside, then renamed: the mod loader never sees half an archive
        let tmp = dest.with_extension("rpf.partial");
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?);
        let mut r = Report { stored, ..Report::default() };
        let n = rebuild(ctx, &a, files, Some(&mut f), &mut r);
        print_warnings(&r);
        if n.is_err() || !r.errors.is_empty() {
            drop(f);
            let _ = std::fs::remove_file(&tmp);
            n?;
            bail!("{}", r.errors.join("\n"));
        }
        f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        Archive::open(&ctx.exe, &tmp).context("reading back the archive written")?;
        std::fs::rename(&tmp, &dest).with_context(|| format!("replacing {}", dest.display()))?;
        if ctx.json {
            println!("{}", serde_json::json!({ "archive": rel, "written": dest, "files": n? }));
        } else {
            println!("{rel}: {} files -> {}", n?, dest.display());
        }
        written.push(rel);
    }
    Ok(written)
}

/// `vicerpf mod check`: every problem `mod pack` would meet, without writing. Fails when there are errors.
pub fn check(ctx: &Ctx, game: &Path, src: &Path) -> Result<()> {
    let list: Vec<_> = files(src)?.into_iter().filter(|f| f.0 != crate::mods::MANIFEST).collect();
    if list.is_empty() {
        bail!("{} holds no files", src.display());
    }
    let mut r = Report::default();
    if let Ok(m) = std::fs::read(src.join(crate::mods::MANIFEST)) {
        let m: serde_json::Value = serde_json::from_slice(&m).unwrap_or_default();
        let (want, have) = (m["build"].as_str().unwrap_or_default().to_string(), crate::mods::game_build(game)?);
        if want != have {
            r.warnings.push(format!("the manifest says game version {want:?}, the game is {have}"));
        }
    }
    if let Some(w) = crate::mods::default_root().ok().and_then(|r| crate::mods::loader_missing(&r)) {
        r.warnings.push(w);
    }
    let n = list.len();
    match plan(game, list) {
        Ok(p) => {
            for (archive, (_, files)) in p {
                let a = Archive::open(&ctx.exe, &archive)?;
                rebuild(ctx, &a, files, None, &mut r)?;
            }
        }
        Err(e) => r.errors.push(format!("{e:#}")),
    }
    if ctx.json {
        println!("{}", serde_json::json!({ "files": n, "errors": r.errors, "warnings": r.warnings }));
    } else {
        print_warnings(&r);
        for e in &r.errors {
            eprintln!("error: {e}");
        }
        println!("{n} files: {} errors, {} warnings", r.errors.len(), r.warnings.len());
    }
    if !r.errors.is_empty() {
        std::process::exit(1);
    }
    Ok(())
}
