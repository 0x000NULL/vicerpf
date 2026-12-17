//! The world map: every entity of the game's map files (`.zmap`, PSO resources) as one index, `map.bin` in the
//! vicerpf data folder, which `vicerpf map build` writes and the desktop window's map draws.
//!
//! An entity is an item of a map file's entity array with a `<position>`; its archetype is the joaat in
//! `_0xA023A02C` (in ss_07_hd_11_104_154.zmap, 0xEA2C0718 is ss_07_coastal_01_dtl). Its layer comes from the map
//! file's name: `_slod` (super low detail), `_lod`, `_hd`, else other.
//!
//! map.bin: "VRMAP1\0\0", u32 file count, each file as u16 length and its path (UTF-8), u32 entity count, then
//! 20 bytes an entity: f32 x, y, z, u32 archetype, u32 file (index; the top byte is the layer: 0 hd, 1 lod,
//! 2 slod, 3 other).

use crate::psin::Dict;
use crate::Ctx;
use anyhow::{ensure, Context, Result};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

pub const MAGIC: &[u8; 8] = b"VRMAP1\0\0";

/// One entity: position, archetype (joaat of its name).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Entity {
    pub pos: [f32; 3],
    pub archetype: u32,
}

/// The layer of a map file by its name: 0 hd, 1 lod, 2 slod, 3 other.
pub fn layer(name: &str) -> u8 {
    let n = name.to_ascii_lowercase();
    if n.contains("_slod") {
        2
    } else if n.contains("_lod") {
        1
    } else if n.contains("_hd") {
        0
    } else {
        3
    }
}

/// The entities of a map file's XML (`pso::to_xml`): each `<Item>` that has a `<position>`.
pub fn entities(xml: &str) -> Vec<Entity> {
    let mut out = Vec::new();
    for item in xml.split("<Item type=").skip(1) {
        let Some(p) = tag(item, "position") else { continue };
        let v: Vec<f32> = p.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if v.len() != 3 || v.iter().any(|x| !x.is_finite()) {
            continue;
        }
        let archetype = tag(item, "_0xA023A02C").and_then(|h| u32::from_str_radix(h.trim().trim_start_matches("0x"), 16).ok()).unwrap_or(0);
        out.push(Entity { pos: [v[0], v[1], v[2]], archetype });
    }
    out
}

/// The text of the first `<name>...</name>` in `s`.
fn tag<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let a = s.find(&open)? + open.len();
    Some(&s[a..a + s[a..].find("</")?])
}

/// Where map.bin lives.
pub fn index_path() -> Option<PathBuf> {
    vicerpf_core::names::Names::data_dir().map(|d| d.join("map.bin"))
}

/// map.bin's bytes for `files` (path, layer, entities).
pub fn encode(files: &[(String, u8, Vec<Entity>)]) -> Result<Vec<u8>> {
    ensure!(files.len() < 1 << 24, "more map files than map.bin holds");
    let mut out = MAGIC.to_vec();
    out.extend((files.len() as u32).to_le_bytes());
    for (p, _, _) in files {
        out.extend((p.len() as u16).to_le_bytes());
        out.extend(p.as_bytes());
    }
    let n: usize = files.iter().map(|f| f.2.len()).sum();
    out.extend((n as u32).to_le_bytes());
    for (i, (_, l, es)) in files.iter().enumerate() {
        for e in es {
            for v in e.pos {
                out.extend(v.to_le_bytes());
            }
            out.extend(e.archetype.to_le_bytes());
            out.extend((i as u32 | (*l as u32) << 24).to_le_bytes());
        }
    }
    Ok(out)
}

/// The files and entities of map.bin's bytes: (files, [(entity, file, layer)]).
#[cfg(test)]
pub fn decode(b: &[u8]) -> Result<(Vec<String>, Vec<(Entity, u32, u8)>)> {
    ensure!(b.starts_with(MAGIC), "not a vicerpf map index");
    let mut at = 8;
    let u32_at = |at: &mut usize| -> Result<u32> {
        let v = u32::from_le_bytes(b.get(*at..*at + 4).context("map.bin ends early")?.try_into()?);
        *at += 4;
        Ok(v)
    };
    let nf = u32_at(&mut at)? as usize;
    let mut files = Vec::with_capacity(nf);
    for _ in 0..nf {
        let l = u16::from_le_bytes(b.get(at..at + 2).context("map.bin ends early")?.try_into()?) as usize;
        files.push(String::from_utf8(b.get(at + 2..at + 2 + l).context("map.bin ends early")?.to_vec())?);
        at += 2 + l;
    }
    let n = u32_at(&mut at)? as usize;
    let mut es = Vec::with_capacity(n);
    for r in b.get(at..at + 20 * n).context("map.bin ends early")?.chunks_exact(20) {
        let f = |i: usize| f32::from_le_bytes(r[i..i + 4].try_into().unwrap());
        let w = u32::from_le_bytes(r[16..20].try_into().unwrap());
        es.push((Entity { pos: [f(0), f(4), f(8)], archetype: u32::from_le_bytes(r[12..16].try_into().unwrap()) }, w & 0xFF_FFFF, (w >> 24) as u8));
    }
    Ok((files, es))
}

/// `vicerpf map build <game>`: every map file of the package read once into map.bin (or `out`).
pub fn build(ctx: &Ctx, exe: &Path, game: &Path, out: Option<&Path>) -> Result<()> {
    // the fields' names (position among them) come from the executable's strings
    let names = crate::convert::joaat_names(exe)?;
    let mut files = Vec::new();
    let mut failed = 0;
    for a in ctx.archives(game)? {
        let maps: Vec<_> = a.entries.iter().filter(|e| e.virt > 0 && ctx.name(e).ends_with(".zmap")).collect();
        if maps.is_empty() {
            continue;
        }
        let done: Vec<_> = maps
            .par_iter()
            .map(|e| {
                let lookup = |h: u32| names.get(&h).cloned();
                let dict = Dict(&lookup);
                let name = ctx.name(e);
                let es = a.read(&ctx.exe, e).and_then(|d| crate::pso::to_xml(&d, e.virt, &dict)).map(|x| x.map(|x| entities(&x)).unwrap_or_default());
                (format!("{}/{name}", a.label), layer(&name), es)
            })
            .collect();
        for (p, l, es) in done {
            match es {
                Ok(es) if !es.is_empty() => files.push((p, l, es)),
                Ok(_) => {}
                Err(e) => {
                    eprintln!("{p}: {e:#}");
                    failed += 1;
                }
            }
        }
    }
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let bytes = encode(&files)?;
    let path = match out {
        Some(p) => p.to_path_buf(),
        None => index_path().context("no vicerpf data folder")?,
    };
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(&path, &bytes)?;
    let n: usize = files.iter().map(|f| f.2.len()).sum();
    let per = |l: u8| files.iter().filter(|f| f.1 == l).map(|f| f.2.len()).sum::<usize>();
    println!("{} map files, {n} entities (hd {}, lod {}, slod {}, other {}), {failed} map files not read -> {} ({} MB)", files.len(), per(0), per(1), per(2), per(3), path.display(), bytes.len() >> 20);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entities come from the items with a position, their archetype from _0xA023A02C; map.bin goes out and back.
    #[test]
    fn a_map_file_gives_its_entities_and_the_index_comes_back() {
        let xml = r#"<x><_0xCCAB9307 n="2"><Item type="_0xCE501483"><position>-1485.451, 101.749695, 1.334652</position><_0xA023A02C>0xEA2C0718</_0xA023A02C></Item><Item type="_0xCE501483"><rotation>0, 0, 0, 1</rotation></Item><Item type="_0xCE501483"><position>1, 2, 3</position></Item></_0xCCAB9307></x>"#;
        let es = entities(xml);
        assert_eq!(es, vec![Entity { pos: [-1485.451, 101.749695, 1.334652], archetype: 0xEA2C0718 }, Entity { pos: [1.0, 2.0, 3.0], archetype: 0 }]);
        assert_eq!([layer("ss_07_hd_11_104_154.zmap"), layer("ss_09_slod1_24_1026_1529.zmap"), layer("ss_09_lod_1.zmap"), layer("x.zmap")], [0, 2, 1, 3]);
        let files = vec![("a.rpf/m_hd.zmap".to_string(), 0u8, es.clone()), ("b.rpf/m_slod1.zmap".to_string(), 2, vec![es[1]])];
        let (names, back) = decode(&encode(&files).unwrap()).unwrap();
        assert_eq!(names, ["a.rpf/m_hd.zmap", "b.rpf/m_slod1.zmap"]);
        assert_eq!(back, vec![(es[0], 0, 0), (es[1], 0, 0), (es[1], 1, 2)]);
        assert!(decode(b"nope").is_err());
    }
}
