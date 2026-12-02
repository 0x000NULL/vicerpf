//! `vicerpf mod pack`: loose files laid out like the package (`common.rpf/data/version.txt`,
//! `data.rpf/data/credits/credits.rpf/scroll_final/writing.zmt`) into rebuilt archives, for the mod
//! loader (tools/modloader) to give the game in place of its own. Each archive is rebuilt once, with
//! every file meant for it and for the archives nested in it.

use crate::{unconvert, Ctx};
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

/// `a` with `files` (paths relative to it) put in, as bytes or into `out`.
fn rebuild(ctx: &Ctx, a: &Archive, files: Vec<(Vec<String>, PathBuf)>, out: &mut dyn std::io::Write) -> Result<usize> {
    // each file names an entry of `a` (the longest run of its parts that does), or one inside a nested archive
    let mut changes = Vec::new();
    let mut nested: BTreeMap<usize, Vec<(Vec<String>, PathBuf)>> = BTreeMap::new();
    // converted forms (unconvert.rs): `<entry>.json`, or files in a folder named after the entry
    let mut converted: BTreeMap<usize, Vec<(String, PathBuf)>> = BTreeMap::new();
    let find = |s: &str| a.entries.iter().position(|e| ctx.names_entry(s, e));
    for (parts, file) in files {
        let found = (1..=parts.len()).rev().find_map(|j| find(&parts[..j].join("/")).map(|i| (j, i)));
        match found {
            Some((j, i)) if j < parts.len() && a.is_archive(&a.entries[i]) => nested.entry(i).or_default().push((parts[j..].to_vec(), file)),
            Some((j, i)) if j == parts.len() => {
                let e = &a.entries[i];
                changes.push(write::Change { name: e.name, hash32: e.hash32, ty: e.ty, bytes: std::fs::read(&file)?, raw: e.ty == Some(0) });
            }
            Some((j, i)) => converted.entry(i).or_default().push((parts[j..].join("/"), file)),
            None => {
                let path = parts.join("/");
                let whole = path.rsplit_once('.').filter(|(_, ext)| unconvert::WHOLE.contains(ext)).and_then(|(stem, ext)| Some((find(stem)?, ext)));
                if let Some((i, ext)) = whole {
                    converted.entry(i).or_default().push((format!(".{ext}"), file));
                    continue;
                }
                let (name, ty, hash32) = write::naming(&ctx.exe, &path);
                changes.push(write::Change { name, hash32, ty, bytes: std::fs::read(&file)?, raw: ty == Some(0) });
            }
        }
    }
    for (i, files) in converted {
        let e = &a.entries[i];
        let name = ctx.name(e);
        let bytes = unconvert::entry(&a.read(&ctx.exe, e)?, &name, e.virt, &files).with_context(|| format!("{}/{name}", a.label))?;
        changes.push(write::Change { name: e.name, hash32: e.hash32, ty: e.ty, bytes, raw: false });
    }
    let mut n = changes.len();
    for (i, files) in nested {
        let e = &a.entries[i];
        let inner = a.nested(&ctx.exe, e, &ctx.name(e))?;
        let mut bytes = Vec::new();
        n += rebuild(ctx, &inner, files, &mut bytes)?;
        changes.push(write::Change { name: e.name, hash32: e.hash32, ty: e.ty, bytes, raw: true });
    }
    write::rebuild(&ctx.exe, a, changes, out)?;
    Ok(n)
}

pub fn pack(ctx: &Ctx, game: &Path, src: &Path, out: &Path) -> Result<()> {
    let list = files(src)?;
    if list.is_empty() {
        bail!("{} holds no files", src.display());
    }
    pack_files(ctx, game, list, out).map(|_| ())
}

/// Rebuilds the archives `files` (path in the package, file) go into, under `out`; returns the paths
/// of the archives written, relative to `out`. Files of the same path are all used, in order: a later
/// one replaces an earlier one, or for converted forms is merged with it (unconvert.rs).
pub fn pack_files(ctx: &Ctx, game: &Path, files: Vec<(String, PathBuf)>, out: &Path) -> Result<Vec<String>> {
    // group the files by the archive on disk they go into: the longest leading path that is a file of the package
    let mut by: BTreeMap<PathBuf, (String, Vec<(Vec<String>, PathBuf)>)> = BTreeMap::new();
    for (rel, file) in files {
        let parts: Vec<&str> = rel.split('/').collect();
        let Some(k) = (1..parts.len()).rev().find(|&k| game.join(parts[..k].join("/")).is_file()) else {
            bail!("{rel}: no archive of {} at the start of this path", game.display());
        };
        let slot = by.entry(game.join(parts[..k].join("/"))).or_insert_with(|| (parts[..k].join("/"), Vec::new()));
        slot.1.push((parts[k..].iter().map(|s| s.to_string()).collect(), file));
    }
    let mut written = Vec::new();
    for (archive, (rel, files)) in by {
        let a = Archive::open(&ctx.exe, &archive)?;
        let dest = out.join(&rel);
        std::fs::create_dir_all(dest.parent().unwrap())?;
        // written beside, then renamed: the mod loader never sees half an archive
        let tmp = dest.with_extension("rpf.partial");
        let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp).with_context(|| format!("creating {}", tmp.display()))?);
        let n = rebuild(ctx, &a, files, &mut f)?;
        f.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        Archive::open(&ctx.exe, &tmp).context("reading back the archive written")?;
        std::fs::rename(&tmp, &dest).with_context(|| format!("replacing {}", dest.display()))?;
        if ctx.json {
            println!("{}", serde_json::json!({ "archive": rel, "written": dest, "files": n }));
        } else {
            println!("{rel}: {n} files -> {}", dest.display());
        }
        written.push(rel);
    }
    Ok(written)
}
