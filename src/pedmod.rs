//! Finds the ped in a GTA V mod as it was downloaded: a `.ydd`, a folder, an archive (`dlc.rpf`), an `.oiv` package or a
//! `.zip`. GTA V has two forms of a ped. One is a single `man.ydd` with `man.yft` (its bones) and `man.ytd` (its textures)
//! next to it. The other is a folder `man` with a `.ydd` for each piece of clothing (`uppr_000_u.ydd`) and a `.ytd` for
//! each of its textures (`uppr_diff_000_a_uni.ytd`), and `man.yft` next to the folder. `man_p` has the hats and glasses.

use crate::gta5::{self, Item, Kind};
use crate::ydr::YDR;
use anyhow::{bail, ensure, Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The most `.ydd` files of one ped. The ones of the game have up to some dozens.
const MOST_PIECES: usize = 512;
/// The most peds an error lists.
const MOST_LISTED: usize = 20;

/// A ped of a mod, its files by the paths `gta5::take` takes.
#[derive(Debug, PartialEq)]
pub(crate) struct Found {
    /// Its name, in lower case.
    pub name: String,
    /// Where it is in the mod.
    folder: String,
    /// Its models, one or a file for each piece.
    pub ydds: Vec<String>,
    pub pieces: bool,
    /// It has more than hair, hats and glasses.
    body: bool,
    pub yft: Option<String>,
    pub ytds: Vec<String>,
}

/// The folder a file of a mod is in, and its name. A package's file has its source after its path.
fn split(path: &str) -> (&str, &str) {
    let path = path.strip_suffix(')').and_then(|p| p.rfind(" (content/")).map_or(path, |i| &path[..i]);
    path.rfind(['/', '\\']).map_or(("", path), |i| (&path[..i], &path[i + 1..]))
}

/// A file's name without its ending, in lower case, when it ends in `end`.
pub(crate) fn stem(path: &str, end: &str) -> Option<String> {
    split(path).1.to_ascii_lowercase().strip_suffix(end).map(str::to_string)
}

/// The peds in the files `items` of the mod `mod_name`.
fn peds(items: &[Item], mod_name: &str) -> Vec<Found> {
    let with = |folder: &str, end: &str| -> Vec<(String, String)> {
        items.iter().filter(|i| split(&i.path).0 == folder).filter_map(|i| Some((stem(&i.path, end)?, i.path.clone()))).collect()
    };
    let mut folders: BTreeMap<&str, BTreeMap<String, &str>> = BTreeMap::new();
    for i in items {
        if let (Some(s), true) = (stem(&i.path, ".ydd"), matches!(i.kind, Kind::File(_) | Kind::Resource { version: YDR, .. })) {
            folders.entry(split(&i.path).0).or_default().entry(s).or_insert(&i.path);
        }
    }
    let mut out = Vec::new();
    for (folder, ydds) in folders {
        // the hats and glasses of a ped of many pieces: `man_p/p_head_000.ydd`
        let ydds = ydds.into_iter().filter(|(s, _)| !(s.starts_with("p_") && split(folder).1.to_ascii_lowercase().ends_with("_p")));
        let (pieces, single): (Vec<_>, Vec<_>) = ydds.partition(|(s, _)| crate::ydd::component(s).is_some());
        if !pieces.is_empty() {
            let (above, own) = split(folder);
            let name = if own.is_empty() { mod_name.to_ascii_lowercase() } else { own.to_ascii_lowercase() };
            let named = |f: &str| with(f, ".yft").into_iter().find(|y| y.0 == name).map(|y| y.1);
            let inside = with(folder, ".yft");
            let yft = named(folder).or_else(|| if own.is_empty() { None } else { named(above) }).or_else(|| if let [one] = &inside[..] { Some(one.1.clone()) } else { None });
            // the chest or the legs: a mod can have only new hair for a ped of GTA V
            let body = pieces.iter().any(|(s, _)| crate::ydd::component(s).is_some_and(|c| c.0 == 3 || c.0 == 4));
            out.push(Found { name, folder: folder.into(), ydds: pieces.into_iter().map(|p| p.1.to_string()).collect(), pieces: true, body, yft, ytds: with(folder, ".ytd").into_iter().map(|t| t.1).collect() });
        }
        for (name, path) in single {
            let file = |end| with(folder, end).into_iter().find(|f| f.0 == name).map(|f| f.1);
            out.push(Found { folder: folder.into(), ydds: vec![path.into()], pieces: false, body: !name.ends_with("_p"), yft: file(".yft"), ytds: file(".ytd").into_iter().collect(), name });
        }
    }
    let names: BTreeSet<String> = out.iter().map(|f| f.name.clone()).collect();
    out.retain(|f| f.pieces || !f.name.strip_suffix("_p").is_some_and(|n| names.contains(n)));
    out
}

/// The ped of the mod `path`, which has one, or the one called `pick`.
pub(crate) fn find(path: &Path, pick: Option<&str>) -> Result<Found> {
    let shown = path.display();
    let items = gta5::ls(path)?;
    // the last name of a path like `.` is not there: any will do, and --name gives a better one
    let mod_name = path.file_name().map_or("ped".into(), |n| n.to_string_lossy());
    let mut all = peds(&items, &mod_name);
    let (hats, bodies): (Vec<_>, Vec<_>) = all.drain(..).partition(|f| !f.body);
    all = bodies;
    if let Some(pick) = pick {
        // they can still be asked for: a ped's own name can end in _p
        all.extend(hats);
        let names = list(&all);
        let pick = pick.replace('\\', "/").to_ascii_lowercase();
        all.retain(|f| f.name == pick || at(f) == pick);
        ensure!(!all.is_empty(), "{shown} has no ped {pick}: it has {names}");
    } else if all.is_empty() {
        ensure!(hats.is_empty(), "{shown} has only hair, hats or glasses of a ped ({}) and not its body. A mod like that changes a ped of GTA V, and can't be made into one of its own", list(&hats));
        let enhanced = items.iter().any(|i| stem(&i.path, ".ydd").is_some());
        ensure!(!enhanced, "{shown} has .ydd files, but none of GTA V Legacy (resource version {YDR}): give the mod's version for Legacy, not the one for Enhanced");
        bail!("{shown} has no .ydd, so there is no ped in it");
    }
    match all.len() {
        1 => Ok(all.remove(0)),
        n => bail!("{shown} has {n} peds, name one of them with --pick: {}", list(&all)),
    }
}

/// Where a ped is, in lower case with `/`.
fn at(f: &Found) -> String {
    let folder = f.folder.replace('\\', "/").to_ascii_lowercase();
    match () {
        _ if folder.is_empty() => f.name.clone(),
        _ if f.pieces => folder,
        _ => format!("{folder}/{}", f.name),
    }
}

/// The names of some peds, with where they are when two have the same name.
fn list(all: &[Found]) -> String {
    let names: BTreeSet<&str> = all.iter().map(|f| f.name.as_str()).collect();
    let mut out: Vec<String> = all.iter().take(MOST_LISTED).map(|f| if names.len() == all.len() { f.name.clone() } else { at(f) }).collect();
    if all.len() > MOST_LISTED {
        out.push(format!("and {} more", all.len() - MOST_LISTED));
    }
    if out.is_empty() { "none".into() } else { out.join(", ") }
}

/// The files of a ped: read from the mod, or from the disk when the ped is a `.ydd` there.
pub(crate) struct Source {
    pub ped: Found,
    from: Option<PathBuf>,
}

impl Source {
    pub fn new(path: &Path, pick: Option<&str>) -> Result<Self> {
        let is = |p: &Path, end: &str| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(end));
        if !path.is_file() || !is(path, "ydd") {
            ensure!(path.exists(), "{} is not there", path.display());
            let mut ped = find(path, pick)?;
            ensure!(ped.ydds.len() <= MOST_PIECES, "{} has {} .ydd files, more than {MOST_PIECES}", ped.name, ped.ydds.len());
            let mut from = Some(path.to_path_buf());
            // the folder of a ped of many pieces was given: its bones are next to that folder
            if ped.pieces && ped.folder.is_empty() && ped.yft.is_none() && path.is_dir() {
                let whole = std::path::absolute(path)?;
                let near = whole.with_file_name(format!("{}.yft", ped.name));
                if near.is_file() {
                    let full = |p: &String| whole.join(p).to_string_lossy().into_owned();
                    (ped.ydds, ped.ytds) = (ped.ydds.iter().map(full).collect(), ped.ytds.iter().map(full).collect());
                    ped.yft = Some(near.to_string_lossy().into_owned());
                    from = None;
                }
            }
            return Ok(Self { ped, from });
        }
        ensure!(pick.is_none(), "--pick names a ped of a mod with more than one, and {} is one ped", path.display());
        let near = |end| Some(path.with_extension(end)).filter(|p| p.exists()).map(|p| p.to_string_lossy().into_owned());
        let name = path.file_stem().context("the .ydd has no name")?.to_string_lossy().to_ascii_lowercase();
        let ped = Found { name, folder: String::new(), ydds: vec![path.to_string_lossy().into()], pieces: false, body: true, yft: near("yft"), ytds: near("ytd").into_iter().collect() };
        Ok(Self { ped, from: None })
    }

    pub fn load(&self, files: &[String]) -> Result<Vec<Vec<u8>>> {
        match &self.from {
            Some(from) => gta5::take(from, files),
            None => files.iter().map(|p| std::fs::read(p).with_context(|| p.clone())).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(paths: &[&str]) -> Vec<Item> {
        paths.iter().map(|p| Item { path: p.to_string(), kind: Kind::Resource { version: if p.contains("enhanced") { 159 } else { YDR }, virt: 0, phys: 0 } }).collect()
    }

    #[test]
    fn a_ped_is_one_ydd_or_a_folder_of_pieces() {
        let found = peds(&items(&[
            "a/dlc.rpf (content/a/dlc.rpf)/p.rpf/Man.ydd", "a/dlc.rpf (content/a/dlc.rpf)/p.rpf/man.yft", "a/dlc.rpf (content/a/dlc.rpf)/p.rpf/man.ytd",
            "a/dlc.rpf (content/a/dlc.rpf)/p.rpf/man_p.ydd", "x\\cop.ydd (content/cop.ydd)", "x\\cop.ytd (content/tex/cop.ytd)",
            "s.rpf/guy.yft", "s.rpf/guy/uppr_000_u.ydd", "s.rpf/guy/head_000_r.ydd", "s.rpf/guy/uppr_diff_000_a_uni.ytd", "s.rpf/guy_p/p_head_000.ydd", "s.rpf/star/hair_000_r.ydd", "enhanced/new.ydd",
        ]), "mod");
        let of = |name: &str| found.iter().find(|f| f.name == name).unwrap();
        assert_eq!(found.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["man", "guy", "star", "cop"]);
        assert_eq!(found.iter().map(|f| f.body).collect::<Vec<_>>(), [true, true, false, true], "a mod can have only hair for a ped");
        assert_eq!((of("man").pieces, of("man").yft.as_deref()), (false, Some("a/dlc.rpf (content/a/dlc.rpf)/p.rpf/man.yft")));
        assert_eq!(of("cop").ytds, ["x\\cop.ytd (content/tex/cop.ytd)"]);
        let guy = of("guy");
        assert_eq!((guy.pieces, guy.yft.as_deref(), guy.ydds.len(), guy.ytds.len()), (true, Some("s.rpf/guy.yft"), 2, 1));
        assert_eq!((at(guy), at(of("cop"))), ("s.rpf/guy".into(), "x/cop".into()));
        // the folder of the pieces itself was given
        let own = peds(&items(&["head_000_r.ydd", "bones.yft"]), "Guy");
        assert_eq!((own[0].name.as_str(), own[0].yft.as_deref()), ("guy", Some("bones.yft")));
    }
}
