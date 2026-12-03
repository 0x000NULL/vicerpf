//! `vicerpf search`: a full-text index (tantivy) of the entries' decoded text, and the entries whose
//! text or path holds words or a phrase, each with the line that matched.
//!
//! `search <game> build` reads every entry once (up to a size limit, as `refs build` does; the types
//! that hold no text, models, collision and vertex buffers, are not read) and indexes each entry's path
//! and its text:
//!
//! - PSIN files: the XML `convert` writes;
//! - text tables: label and text, one a line (the lines of `convert`'s JSON);
//! - texture dictionaries: the names of their textures, each with its name64 in hex (the hash a
//!   model names a texture by), one a line;
//! - entries that are text already: UTF-8 without control bytes other than tab and line ends.
//!
//! The index is a folder beside the refs index (`index/<key>.text` in the name list's folder).
//! Queries go through tantivy's query parser: all words must be there, "quoted words" are a phrase;
//! a word matches whole words of the text, which are split at every character that is not a letter or
//! a digit and compared without case.

use crate::psin::Dict;
use crate::{convert, refs, texttable, texture, Ctx};
use anyhow::Result;
use rayon::prelude::*;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use vicerpf_core::hash;
use tantivy::collector::DocSetCollector;
use tantivy::query::QueryParser;
use tantivy::indexer::NoMergePolicy;
use tantivy::schema::{Schema, Value, STORED, TEXT};
use tantivy::{Index, IndexWriter, ReloadPolicy, TantivyDocument};

fn index_path(names: Option<&Path>, dir: &Path) -> Result<PathBuf> {
    Ok(refs::index_path(names, dir)?.with_extension("text"))
}

/// The text of an entry, when it has one (see the module comment).
fn text_of(data: &[u8], name: &str, virt: u64, dict: &Dict) -> Option<String> {
    if data.starts_with(b"PSIN") {
        return convert::psin_xml(data, dict).ok();
    }
    if texttable::is_table(data) {
        let lines: Vec<String> = texttable::entries(data).ok()??.into_iter().map(|(k, v)| format!("{}: {}", (dict.0)(k).unwrap_or_else(|| format!("0x{k:08X}")), serde_json::Value::from(v))).collect();
        return Some(lines.join("\n"));
    }
    if name.ends_with(".ztd") && virt > 0 {
        let names: Vec<String> = texture::dictionary(data, virt as usize).ok()?.into_iter().map(|t| format!("{} {:016x}", t.name, hash::name64(&t.name))).collect();
        return (!names.is_empty()).then(|| names.join("\n"));
    }
    let s = std::str::from_utf8(data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data)).ok()?;
    (!s.is_empty() && !s.bytes().any(|b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r'))).then(|| s.to_string())
}

fn schema() -> Schema {
    let mut b = Schema::builder();
    b.add_text_field("path", TEXT | STORED);
    b.add_text_field("text", TEXT | STORED);
    b.build()
}

/// Indexes `docs` (path, text) into a new index at `path`.
fn write_index(path: &Path, docs: impl ParallelIterator<Item = (String, Option<String>)>) -> Result<()> {
    let schema = schema();
    let (pf, tf) = (schema.get_field("path")?, schema.get_field("text")?);
    std::fs::create_dir_all(path)?;
    let index = Index::create_in_dir(path, schema)?;
    let mut w: IndexWriter = index.writer(512 << 20)?;
    w.set_merge_policy(Box::new(NoMergePolicy));
    docs.try_for_each(|(p, t)| -> Result<()> {
        let mut d = TantivyDocument::default();
        d.add_text(pf, &p);
        if let Some(t) = t {
            d.add_text(tf, &t);
        }
        w.add_document(d)?;
        Ok(())
    })?;
    w.commit()?;
    // one segment: opening the 13 the package's index is written as took 0.6 s from a cold cache
    w.merge(&index.searchable_segment_ids()?).wait()?;
    w.wait_merging_threads()?;
    Ok(())
}

pub fn build(ctx: &Ctx, exe: &Path, dir: &Path, max_mb: u64) -> Result<()> {
    let t0 = std::time::Instant::now();
    let archives = ctx.archives(dir)?;
    let jobs: Vec<_> = archives.iter().flat_map(|a| a.entries.iter().filter(|e| !a.is_archive(e)).map(move |e| (a, e))).collect();
    let names = convert::joaat_names(exe)?;
    let lookup = |h: u32| names.get(&h).cloned();
    eprintln!("{} entries; reading ...", jobs.len());
    // what each entry was indexed as: name only, PSIN, text table, texture dictionary, text
    let kinds: [AtomicUsize; 5] = Default::default();
    let docs = jobs.par_iter().map(|(a, e)| {
        let name = ctx.name(e);
        // zdr, zft, zdd, zbn, zbdr, zbdd, zbft, zvert: models, collision and vertex buffers hold no text
        let text = if e.size > max_mb << 20 || matches!(e.ty, Some(2 | 3 | 4 | 6 | 15 | 16 | 17 | 18)) {
            None
        } else {
            a.read(&ctx.exe, e).ok().and_then(|d| text_of(&d, &name, e.virt, &Dict(&lookup)).map(|t| (t, d)))
        };
        let kind = text.as_ref().map_or(0, |(_, d)| if d.starts_with(b"PSIN") { 1 } else if texttable::is_table(d) { 2 } else if e.virt > 0 { 3 } else { 4 });
        kinds[kind].fetch_add(1, Ordering::Relaxed);
        (format!("{}/{name}", a.label), text.map(|t| t.0))
    });
    let path = index_path(ctx.names.path.as_deref(), dir)?;
    let tmp = path.with_extension("text.partial");
    let _ = std::fs::remove_dir_all(&tmp);
    write_index(&tmp, docs)?;
    let _ = std::fs::remove_dir_all(&path);
    crate::mods::patiently(|| std::fs::rename(&tmp, &path))?;
    let [none, psin, table, ztd, text] = kinds.map(AtomicUsize::into_inner);
    println!("{} entries in {:.0?}: {psin} PSIN, {table} text tables, {ztd} texture dictionaries, {text} text files, {none} by path only: {}", jobs.len(), t0.elapsed(), path.display());
    Ok(())
}

/// The line of `text` holding the most of `words` (the first such), at most 200 characters; empty
/// when none holds one.
fn best_line(text: &str, words: &[String]) -> String {
    let score = |l: &str| words.iter().filter(|w| l.split(|c: char| !c.is_alphanumeric()).any(|t| t.eq_ignore_ascii_case(w))).count();
    let (n, line) = text.lines().map(|l| (score(l), l)).fold((0, ""), |best, x| if x.0 > best.0 { x } else { best });
    let line = if n == 0 { "" } else { line.trim() };
    line.char_indices().nth(200).map_or(line, |(i, _)| &line[..i]).to_string()
}

/// The entries whose path or text match `query`, sorted by path, each with its best line.
fn find(path: &Path, query: &str) -> Result<Vec<(String, String)>> {
    let index = Index::open_in_dir(path)?;
    let schema = index.schema();
    let (pf, tf) = (schema.get_field("path")?, schema.get_field("text")?);
    let searcher = index.reader_builder().reload_policy(ReloadPolicy::Manual).try_into()?.searcher();
    let mut parser = QueryParser::for_index(&index, vec![pf, tf]);
    parser.set_conjunction_by_default();
    let words: Vec<String> = query.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    let mut rows = Vec::new();
    for at in searcher.search(&parser.parse_query_lenient(query).0, &DocSetCollector)? {
        let d: TantivyDocument = searcher.doc(at)?;
        let p = d.get_first(pf).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        rows.push((p, best_line(d.get_first(tf).and_then(|v| v.as_str()).unwrap_or_default(), &words)));
    }
    rows.sort();
    Ok(rows)
}

/// The texture dictionaries that hold a texture whose name has the name64 `hash`; an error when there
/// is no index.
pub fn dictionaries(names: Option<&Path>, dir: &Path, hash: u64) -> Result<Vec<String>> {
    Ok(find(&index_path(names, dir)?, &format!("{hash:016x}"))?.into_iter().map(|r| r.0).filter(|p| p.ends_with(".ztd")).collect())
}

/// `vicerpf search <dir> <query>`: prints the entries that match, and returns how many.
pub fn search(names: Option<&Path>, dir: &Path, query: &str, json: bool, out: &mut dyn Write) -> Result<usize> {
    let path = index_path(names, dir)?;
    anyhow::ensure!(path.is_dir(), "no full-text index for {}: run `vicerpf search {} build`", dir.display(), dir.display());
    let rows = find(&path, query)?;
    for (p, line) in &rows {
        if json {
            writeln!(out, "{}", serde_json::json!({ "path": p, "line": line }))?;
        } else if line.is_empty() {
            writeln!(out, "{p}")?;
        } else {
            writeln!(out, "{p}: {line}")?;
        }
    }
    Ok(rows.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small index in a temp folder: words, a phrase, a path, and the line each match shows.
    #[test]
    fn an_index_answers_words_phrases_and_paths() {
        let game = std::env::temp_dir().join(format!("vicerpf-search-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&game);
        std::fs::create_dir_all(&game).unwrap();
        let names = game.join("names.txt");
        let mut out = Vec::new();
        assert!(search(Some(&names), &game, "x", false, &mut out).unwrap_err().to_string().contains("search"));
        let dir = index_path(Some(&names), &game).unwrap();
        let docs = vec![
            ("a.rpf/cars.xml".to_string(), Some("<cars>\n  <car name=\"picador\" colour=\"red\" />\n  <car name=\"other\" />\n</cars>".to_string())),
            ("a.rpf/lang/table".to_string(), Some("0x00000001: \"The red picador\"\n0x00000002: \"Blue sky\"".to_string())),
            ("b.rpf/picador_hi.zft".to_string(), None),
            ("c.rpf/t.ztd".to_string(), Some("blank_black 3fb347dace547ef9".to_string())),
        ];
        write_index(&dir, docs.into_par_iter()).unwrap();
        let q = |s: &str| find(&dir, s).unwrap();
        assert_eq!(q("picador"), [
            ("a.rpf/cars.xml".to_string(), "<car name=\"picador\" colour=\"red\" />".to_string()),
            ("a.rpf/lang/table".to_string(), "0x00000001: \"The red picador\"".to_string()),
            ("b.rpf/picador_hi.zft".to_string(), String::new()),
        ]);
        assert_eq!(q("picador red").len(), 2); // all words
        assert_eq!(q("\"red picador\"")[0].0, "a.rpf/lang/table"); // a phrase
        assert_eq!(q("\"red picador\"").len(), 1);
        assert_eq!(q("SKY")[0].1, "0x00000002: \"Blue sky\"");
        assert!(q("nothing").is_empty());
        assert_eq!(dictionaries(Some(&names), &game, 0x3FB3_47DA_CE54_7EF9).unwrap(), ["c.rpf/t.ztd"]);
        assert_eq!(search(Some(&names), &game, "blue", false, &mut out).unwrap(), 1);
        assert_eq!(search(Some(&names), &game, "zft", true, &mut out).unwrap(), 1);
        assert_eq!(String::from_utf8(out).unwrap(), "a.rpf/lang/table: 0x00000002: \"Blue sky\"\n{\"line\":\"\",\"path\":\"b.rpf/picador_hi.zft\"}\n");
        std::fs::remove_dir_all(&game).unwrap();
    }

    /// Which entries have text, and what it is.
    #[test]
    fn text_of_entries() {
        let none = |_| None;
        let dict = Dict(&none);
        assert_eq!(text_of(b"\xEF\xBB\xBFkey = value\r\n", "a.ini", 0, &dict).as_deref(), Some("key = value\r\n"));
        assert_eq!(text_of(b"abc\0def", "a.bin", 0, &dict), None);
        assert_eq!(text_of(&[0xFF, 0xFE, b'a', 0], "a.txt", 0, &dict), None);
        let table = crate::texttable::tests::table();
        assert_eq!(text_of(&table, "t", table.len() as u64, &dict).as_deref(), Some("0x7C407083: \"Cash\""));
        assert_eq!(text_of(&[0u8; 0x40], "t.ztd", 0x40, &dict), None); // a dictionary of no textures: path only
        // a dictionary of one texture (no pixels) named blank_black: its name and name64
        let mut d = vec![0u8; 0x100];
        let put = |d: &mut Vec<u8>, o: usize, b: &[u8]| d[o..o + b.len()].copy_from_slice(b);
        let v = |o: u64| (0x5000_0000 + o).to_le_bytes();
        put(&mut d, 0x28, &1u16.to_le_bytes());
        put(&mut d, 0x38, &1u16.to_le_bytes());
        put(&mut d, 0x30, &v(0x40));
        put(&mut d, 0x40, &v(0x60));
        put(&mut d, 0x60 + 0x18, &0x6000_0000u64.to_le_bytes());
        put(&mut d, 0x60 + 0x30, &v(0xB0));
        put(&mut d, 0xB8, b"blank_black ");
        assert_eq!(text_of(&d, "t.ztd", 0x100, &dict).as_deref(), Some("blank_black 3fb347dace547ef9"));
    }
}
