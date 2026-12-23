//! Files of GTA V that the player exported (`--gta5 <folder>`), for what a mod uses and does not have itself. They are
//! plain files, found by name: GTA V's own archives are encrypted and are not read.
//!
//! Most things in a mod are named by a 32-bit hash, so a file is found by the hash of its name. The folder can hold far
//! more than a mod needs. Its `.ytyp` files and its gtxd.meta are read whole, any other file only when it is asked for.

use crate::modpack;
use crate::ymap::{self, Archetype};
use anyhow::{Context, Result, bail, ensure};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use vicerpf_core::hash::joaat;

/// The kinds of file that are looked at. All others in the folder are passed over.
const KINDS: [&str; 6] = ["ydr", "ydd", "yft", "ytd", "ybn", "ytyp"];

pub struct Files {
    found: HashMap<(u32, &'static str), Vec<PathBuf>>,
    /// each archetype of the `.ytyp` files, with the file it is from
    types: HashMap<u32, Vec<(Archetype, PathBuf)>>,
    /// the `.ytd` that a `.ytd` goes on in, by gtxd.meta
    parents: HashMap<u32, Vec<u32>>,
    /// files that do not read, with why
    pub broken: Vec<String>,
}

impl Files {
    pub fn open(dir: &Path) -> Result<Files> {
        ensure!(dir.is_dir(), "--gta5 {}: that is not a folder", dir.display());
        let mut all = modpack::files(dir)?;
        all.sort();
        let mut f = Files { found: HashMap::new(), types: HashMap::new(), parents: HashMap::new(), broken: Vec::new() };
        for (rel, path) in all {
            let low = rel.to_lowercase();
            let Some((stem, ext)) = low.rsplit('/').next().and_then(|n| n.rsplit_once('.')) else { continue };
            let Some(kind) = KINDS.iter().copied().find(|k| *k == ext).or((stem == "gtxd" && ext == "meta").then_some("meta")) else { continue };
            if matches!(kind, "ytyp" | "meta") {
                if let Err(e) = f.add(kind, &path) {
                    f.broken.push(format!("{}: {e:#}", path.display()));
                }
            }
            f.found.entry((joaat(stem), kind)).or_default().push(path);
        }
        ensure!(!f.found.is_empty(), "--gta5 {}: it has none of the files this looks for (.{} and gtxd.meta). Give the folder with the files you exported, not GTA V's own", dir.display(), KINDS.join(", ."));
        Ok(f)
    }

    /// Reads a `.ytyp` or gtxd.meta.
    fn add(&mut self, kind: &str, path: &Path) -> Result<()> {
        let d = std::fs::read(path)?;
        if kind == "meta" {
            for (child, parent) in parents(std::str::from_utf8(&d).context("it is not text: export it as XML")?)? {
                let l = self.parents.entry(child).or_default();
                if !l.contains(&parent) {
                    l.push(parent);
                }
            }
            return Ok(());
        }
        let ymap::File::Types(t) = ymap::read(&d)? else { bail!("it is a .ymap by another name") };
        for a in t.archetypes {
            self.types.entry(a.name).or_default().push((a, path.to_path_buf()));
        }
        Ok(())
    }

    /// The file of this kind with that name. Two of one name have to be the same: nothing here says which one the game uses.
    pub fn find(&self, name: u32, kind: &'static str) -> Result<Option<&Path>> {
        let Some((first, more)) = self.found.get(&(name, kind)).and_then(|l| l.split_first()) else { return Ok(None) };
        if !more.is_empty() {
            let read = |p: &PathBuf| std::fs::read(p).with_context(|| p.display().to_string());
            let bytes = read(first)?;
            for p in more {
                ensure!(read(p)? == bytes, "{} and {}", first.display(), p.display());
            }
        }
        Ok(Some(first))
    }

    /// The archetype with that name, which has to be the same in each `.ytyp` that has it.
    pub fn archetype(&self, name: u32) -> Result<Option<&Archetype>> {
        let Some(((first, from), more)) = self.types.get(&name).and_then(|l| l.split_first()) else { return Ok(None) };
        if !more.is_empty() {
            let text = format!("{first:?}");
            for (a, path) in more {
                ensure!(format!("{a:?}") == text, "{} and {}", from.display(), path.display());
            }
        }
        Ok(Some(first))
    }

    /// The `.ytd` files a model that names `textures` can have its pictures from, by their names' joaat: that one, then the ones it goes on in.
    pub fn line(&self, textures: u32) -> Vec<u32> {
        let mut out = vec![textures];
        let mut i = 0;
        while i < out.len() {
            for p in self.parents.get(&out[i]).into_iter().flatten() {
                if !out.contains(p) {
                    out.push(*p);
                }
            }
            i += 1;
        }
        out
    }
}

/// Each child and its parent in a gtxd.meta, by the joaat of their names.
fn parents(xml: &str) -> Result<Vec<(u32, u32)>> {
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}'))?;
    let text = |n: &roxmltree::Node, tag: &str| n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text()).map(|t| joaat(&t.trim().to_lowercase()));
    Ok(doc.descendants().filter_map(|n| Some((text(&n, "child")?, text(&n, "parent")?))).filter(|(c, p)| *c != 0 && *p != 0).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exported_files_are_found_by_the_hash_of_their_name() {
        let dir = std::env::temp_dir().join(format!("vicerpf-gta5files-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a/b")).unwrap();
        let why = |d: &Path| Files::open(d).err().unwrap().to_string();
        assert!(why(&dir.join("no")).contains("not a folder"));
        std::fs::write(dir.join("x64a.rpf"), "RPF7").unwrap();
        assert!(why(&dir).contains("not GTA V's own"));
        for (at, text) in [("Bench.YDR", "one"), ("a/same.ytd", "x"), ("a/b/same.ytd", "x"), ("a/two.ytd", "old"), ("a/b/two.ytd", "new"), ("a/bad.ytyp", "-")] {
            std::fs::write(dir.join(at), text).unwrap();
        }
        let xml = "\u{feff}<?xml version=\"1.0\"?><CMapParentTxds><txdRelationships><Item><parent>Wood</parent><child>bench</child></Item>\
            <Item><parent>all</parent><child>wood</child></Item><Item><parent>bench</parent><child>all</child></Item></txdRelationships></CMapParentTxds>";
        std::fs::write(dir.join("a/gtxd.meta"), xml).unwrap();
        let f = Files::open(&dir).unwrap();
        assert_eq!(f.find(joaat("bench"), "ydr").unwrap(), Some(dir.join("Bench.YDR").as_path()), "whatever the case of its name");
        assert_eq!(f.find(joaat("bench"), "ytd").unwrap(), None);
        assert!(f.find(joaat("same"), "ytd").unwrap().is_some());
        let e = f.find(joaat("two"), "ytd").unwrap_err().to_string();
        assert_eq!(e.matches("two.ytd").count(), 2, "{e}");
        assert!(f.broken.len() == 1 && f.broken[0].contains("bad.ytyp"), "{:?}", f.broken);
        assert_eq!(f.line(joaat("bench")), ["bench", "wood", "all"].map(joaat), "each one once, also when they go round");
        assert_eq!(f.line(5), [5]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
