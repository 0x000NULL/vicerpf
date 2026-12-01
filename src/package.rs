//! Package-wide queries: an index of every entry (so `find` does not open 4,000 archives), `grep`
//! through decoded contents, and `diff` between two builds.

use crate::Ctx;
use anyhow::{Context, Result};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

/// One entry of a package or archive.
#[derive(Clone, PartialEq)]
pub struct Row {
    pub path: String,
    pub size: u64,
    pub stored: u64,
    pub digest: Option<u64>,
}

/// Every entry under `root` (a folder or one archive), labelled from there; one archive's entries are
/// labelled `label/...` (default: its file name).
pub fn rows(ctx: &Ctx, root: &Path, label: Option<&str>) -> Result<Vec<Row>> {
    let archives = if root.is_dir() {
        ctx.archives(root)?
    } else {
        let mut a = crate::rpf::Archive::open(&ctx.exe, root)?;
        a.label = label.map_or_else(|| root.file_name().unwrap_or_default().to_string_lossy().into_owned(), str::to_string);
        let mut all = Vec::new();
        ctx.nested_all(a, &mut all);
        all
    };
    Ok(archives
        .iter()
        .flat_map(|a| a.entries.iter().map(move |e| Row { path: format!("{}/{}", a.label, ctx.name(e)), size: e.size, stored: e.stored, digest: e.digest }))
        .collect())
}

fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

// ---- index ----

/// Where the index of the package at `dir` is kept: beside the name list, one file per package.
fn index_path(ctx: &Ctx, dir: &Path) -> Result<PathBuf> {
    let base = ctx.names.path.as_ref().and_then(|p| p.parent()).context("no data folder: pass --names")?;
    let key = std::fs::canonicalize(dir)?.to_string_lossy().to_ascii_lowercase();
    Ok(base.join("index").join(format!("{:016x}.tsv", crate::hash::name64(&key))))
}

/// What an index was built from: each archive file's size and modification time, and the name list's.
fn stamps(ctx: &Ctx, dir: &Path) -> Result<Vec<String>> {
    let mtime = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for f in std::fs::read_dir(&d)? {
            let p = f?.path();
            if p.is_dir() { stack.push(p) } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("rpf")) { files.push(p) }
        }
    }
    files.sort();
    let mut out: Vec<String> = files.iter().map(|f| format!("#file\t{}\t{}\t{}", f.strip_prefix(dir).unwrap_or(f).display(), std::fs::metadata(f).map_or(0, |m| m.len()), mtime(f))).collect();
    out.push(format!("#names\t{}", ctx.names.path.as_deref().map_or(0, mtime)));
    Ok(out)
}

pub fn build_index(ctx: &Ctx, dir: &Path) -> Result<PathBuf> {
    let path = index_path(ctx, dir)?;
    let rows = rows(ctx, dir, None)?;
    let mut text = String::from("#vicerpf index 1\n");
    for s in stamps(ctx, dir)? {
        text.push_str(&s);
        text.push('\n');
    }
    for r in &rows {
        text.push_str(&format!("{}\t{}\t{}\t{}\n", r.path, r.size, r.stored, r.digest.map_or(String::from("-"), |d| format!("{d:016x}"))));
    }
    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, text)?;
    println!("{} entries indexed in {}", rows.len(), path.display());
    Ok(path)
}

/// The text of the index of `dir` (after its header: one `path<TAB>size<TAB>stored<TAB>digest` line
/// per entry), if there is one and nothing changed since it was built.
pub fn indexed(ctx: &Ctx, dir: &Path) -> Result<Option<String>> {
    let Ok(text) = std::fs::read_to_string(index_path(ctx, dir)?) else { return Ok(None) };
    let now = stamps(ctx, dir)?;
    let then: Vec<&str> = text.lines().skip(1).take_while(|l| l.starts_with('#')).collect();
    Ok((then == now).then_some(text))
}

// ---- grep ----

/// Entries under `root` whose decoded contents hold `needle` (ASCII case-insensitive with `ignore_case`).
pub fn grep(ctx: &Ctx, root: &Path, needle: &str, ignore_case: bool, max_mb: u64) -> Result<usize> {
    let archives = if root.is_dir() { ctx.archives(root)? } else {
        let mut all = Vec::new();
        ctx.nested_all(crate::rpf::Archive::open(&ctx.exe, root)?, &mut all);
        all
    };
    let fold = |b: &[u8]| if ignore_case { b.to_ascii_lowercase() } else { b.to_vec() };
    let n = fold(needle.as_bytes());
    let jobs: Vec<_> = archives.iter().flat_map(|a| a.entries.iter().filter(|e| e.ty != Some(0) && e.size <= max_mb << 20).map(move |e| (a, e))).collect();
    let mut hits: Vec<String> = jobs
        .par_iter()
        .filter_map(|(a, e)| {
            let d = a.read(&ctx.exe, e).ok()?;
            let d = if ignore_case { d.to_ascii_lowercase() } else { d };
            d.windows(n.len()).any(|w| w == n.as_slice()).then(|| format!("{}/{}", a.label, ctx.name(e)))
        })
        .collect();
    hits.sort();
    let out = &mut std::io::stdout().lock();
    for h in &hits {
        writeln!(out, "{h}")?;
    }
    Ok(hits.len())
}

// ---- diff ----

pub struct Diff {
    pub added: Vec<Row>,
    pub removed: Vec<Row>,
    pub changed: Vec<(Row, Row)>,
}

/// What differs between two listings: by path; changed when the digest (or, without one, the sizes) differ.
pub fn diff(old: Vec<Row>, new: Vec<Row>) -> Diff {
    let old: BTreeMap<String, Row> = old.into_iter().map(|r| (r.path.clone(), r)).collect();
    let mut new: BTreeMap<String, Row> = new.into_iter().map(|r| (r.path.clone(), r)).collect();
    let mut d = Diff { added: Vec::new(), removed: Vec::new(), changed: Vec::new() };
    for (p, o) in old {
        match new.remove(&p) {
            None => d.removed.push(o),
            Some(n) => {
                let same = match (o.digest, n.digest) {
                    (Some(a), Some(b)) => a == b && o.size == n.size,
                    _ => o.size == n.size && o.stored == n.stored,
                };
                if !same {
                    d.changed.push((o, n));
                }
            }
        }
    }
    d.added = new.into_values().collect();
    d
}

pub fn print_diff(d: &Diff, json: bool) -> Result<()> {
    let out = &mut std::io::stdout().lock();
    if json {
        let list = |rows: &[Row]| rows.iter().map(|r| format!("{{\"path\":{},\"size\":{}}}", json_str(&r.path), r.size)).collect::<Vec<_>>().join(",");
        let changed = d.changed.iter().map(|(o, n)| format!("{{\"path\":{},\"old_size\":{},\"new_size\":{}}}", json_str(&o.path), o.size, n.size)).collect::<Vec<_>>().join(",");
        writeln!(out, "{{\"added\":[{}],\"removed\":[{}],\"changed\":[{changed}]}}", list(&d.added), list(&d.removed))?;
        return Ok(());
    }
    for r in &d.added { writeln!(out, "+ {}", r.path)?; }
    for r in &d.removed { writeln!(out, "- {}", r.path)?; }
    for (o, n) in &d.changed { writeln!(out, "~ {} ({} -> {} bytes)", o.path, o.size, n.size)?; }
    writeln!(out, "{} added, {} removed, {} changed", d.added.len(), d.removed.len(), d.changed.len())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(p: &str, size: u64, digest: Option<u64>) -> Row {
        Row { path: p.into(), size, stored: size, digest }
    }

    #[test]
    fn diffs_by_path_and_digest() {
        let old = vec![row("a.rpf/x", 1, Some(1)), row("a.rpf/y", 2, Some(2)), row("a.rpf/z", 3, None)];
        let new = vec![row("a.rpf/x", 1, Some(1)), row("a.rpf/y", 2, Some(9)), row("a.rpf/w", 4, None)];
        let d = diff(old, new);
        assert_eq!((d.added.len(), d.removed.len(), d.changed.len()), (1, 1, 1));
        assert_eq!((d.added[0].path.as_str(), d.removed[0].path.as_str(), d.changed[0].0.path.as_str()), ("a.rpf/w", "a.rpf/z", "a.rpf/y"));
        assert_eq!(json_str("a\"b\\c\n"), "\"a\\\"b\\\\c\\u000a\"");
    }
}
