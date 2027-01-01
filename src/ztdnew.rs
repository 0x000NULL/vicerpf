//! A new texture in a texture dictionary (`.ztd`): a PNG or a DDS in the dictionary's folder whose name it doesn't have.
//!
//! What the dictionary holds stays where it is, byte for byte: headers, names and pixels. The new pixels come after its
//! physical block, each at a multiple of 4 KiB as all of the game's are. The new headers and names come after its virtual
//! block, and with them the two lists, the names' hashes and the header pointers, written again with the new ones in
//! their place: the game keeps both in the order of the hashes. The root then points to those, and the page map has the
//! new numbers of memory blocks (docs/FORMAT.md, Texture dictionaries).
//!
//! The game loads a new texture with the others, but nothing uses it until a model or a menu names it.

use crate::texture::{self, Image, Px, Texture};
use crate::ytd::map_blocks;
use anyhow::{ensure, Context, Result};
use vicerpf_core::hash::joaat;
use vicerpf_core::platform::{Platform, XBOX_SERIES};
use vicerpf_core::write::grown;

/// The biggest side a texture of the game's dictionaries has.
const MOST_SIDE: u32 = 4096;
/// The most bytes a dictionary may come to.
const MOST: usize = 512 << 20;
/// The longest name. No name of the game's comes near it.
const LONGEST_NAME: usize = 255;
/// Pixels start at a multiple of this.
const PAGE: usize = 0x1000;
/// BC7_UNORM, the picture format most of the game's dictionaries use: for a dictionary that gives none.
const BC7: u32 = 98;

/// A texture to add.
pub struct New {
    pub name: String,
    pub pixels: Pixels,
}

/// What its file holds.
pub enum Pixels {
    Png(Image),
    Dds(Vec<u8>),
}

/// The dictionary with the new textures in it.
pub struct Grown {
    pub bytes: Vec<u8>,
    /// the size of its virtual block, which is the first part of `bytes`
    pub virt: usize,
    /// a line for each new texture: its size, format and levels, and why that format
    pub notes: Vec<String>,
}

/// The format a PNG gets: the one most of the plain pictures in the dictionary have (of two as common, the one that
/// comes first), so sRGB if they are. Only formats a PNG can be written in count.
fn format_of(texs: &[Texture]) -> (u32, &'static str) {
    let fits = |t: &&Texture| t.kind == 1 && t.depth == 1 && matches!(t.format.dxgi, 24 | 28 | 29 | 34 | 49 | 54 | 56 | 61 | 65 | 71 | 72 | 77 | 78 | 80 | 83 | 87 | 91 | 98 | 99);
    let mut counts: Vec<(u32, usize)> = Vec::new();
    for t in texs.iter().filter(fits) {
        match counts.iter_mut().find(|c| c.0 == t.format.dxgi) {
            Some(c) => c.1 += 1,
            None => counts.push((t.format.dxgi, 1)),
        }
    }
    // `max_by_key` takes the last of equals
    match counts.iter().rev().max_by_key(|c| c.1) {
        Some(c) => (c.0, "the format most of this dictionary's pictures have"),
        None => (BC7, "as this dictionary has no picture to go by"),
    }
}

/// What a PNG loses in DXGI format `dxgi`, to say so.
fn loses(dxgi: u32) -> &'static str {
    match dxgi {
        54 | 56 | 61 | 65 | 80 => ", which keeps only the red of a picture",
        34 | 49 | 83 => ", which keeps only the red and green of a picture",
        _ => "",
    }
}

/// `d` (a `.ztd` of `virt` bytes of virtual block) with `news` added.
pub fn add(platform: &'static Platform, d: &[u8], virt: usize, news: Vec<New>) -> Result<Grown> {
    if news.is_empty() {
        return Ok(Grown { bytes: d.to_vec(), virt, notes: Vec::new() });
    }
    ensure!(std::ptr::eq(platform, &XBOX_SERIES), "{} is not a texture of this dictionary. It could be added to an {} one only, and this is one of the {}", news.iter().map(|n| n.name.as_str()).collect::<Vec<_>>().join(", "), XBOX_SERIES.name, platform.name);
    let texs = texture::dictionary(platform, d, virt)?;
    ensure!(!texs.is_empty() || texture::empty_dictionary(d, virt), "a dictionary that is not laid out as the game's, so no texture can be added to it");
    let total = texs.len() + news.len();
    ensure!(total <= u16::MAX as usize, "{total} textures, and a dictionary holds {} at most", u16::MAX);

    // (hash, pointer): the old ones as they are listed, then the new ones
    let mut list: Vec<(u32, u64)> = Vec::with_capacity(total);
    if !texs.is_empty() {
        let (hashes, pointers) = (at(d, 0x20, virt)?, at(d, 0x30, virt)?);
        for i in 0..texs.len() {
            let h = d[..virt].get(hashes + 4 * i..hashes + 4 * i + 4).context("a list of hashes that ends outside the dictionary")?;
            list.push((u32::from_le_bytes(h.try_into()?), u64::from_le_bytes(d[pointers + 8 * i..][..8].try_into()?)));
        }
    }

    // the virtual block's end and the physical block's, as they grow
    let mut v = d[..virt].to_vec();
    v.resize(virt.next_multiple_of(16), 0);
    let old_phys = d.len() - virt;
    let mut phys = old_phys.next_multiple_of(PAGE);
    // what may not lie across two memory blocks: start and end
    let (mut parts, mut pixels) = (Vec::new(), Vec::new());
    let mut notes = Vec::new();
    for (i, n) in news.iter().enumerate() {
        let name = &n.name;
        check_name(name)?;
        for (other, new) in texs.iter().map(|t| (&t.name, false)).chain(news[..i].iter().map(|n| (&n.name, true))) {
            ensure!(!new || other != name, "texture {name} is there twice");
            ensure!(!other.eq_ignore_ascii_case(name), "textures {other} and {name} differ only in upper and lower case, which is one name to the game: rename one");
            ensure!(joaat(other) != joaat(name), "texture {name} has the same hash as {other}, so the game cannot tell them apart: rename it");
        }
        let (w, h, dxgi, most, why) = match &n.pixels {
            Pixels::Png(img) => {
                let (dxgi, why) = format_of(&texs);
                ensure!(img.kind != Px::Grey16 || matches!(dxgi, 54 | 56), "{name} is a 16-bit grey picture, and this dictionary's format is {}: save it as 8-bit RGB, or as a DDS in the format you want", texture::dxgi_name(dxgi));
                let block = (platform.format)(dxgi as u8).block;
                // the game's own go down to 4 pixels on the shorter side in a block format
                let last = if block { (img.width.min(img.height) / 4).max(1).ilog2() } else { img.width.max(img.height).max(1).ilog2() };
                (img.width, img.height, dxgi, last + 1, format!("{why}{}{}", loses(dxgi), if matches!(dxgi, 71 | 72) && img.half_clear() { ", which cannot keep its half see-through parts (give a DDS in BC7_UNORM for those)" } else { "" }))
            }
            Pixels::Dds(file) => {
                let f = texture::dds_form(file, "").with_context(|| name.clone())?;
                (f.width, f.height, f.dxgi, f.mips.min(f.width.max(f.height).max(1).ilog2() + 1), "as the DDS has it".to_string())
            }
        };
        let form = texture::dxgi_name(dxgi);
        ensure!(w > 0 && h > 0, "{name} is {w} x {h}: a texture needs at least one pixel");
        ensure!(w <= MOST_SIDE && h <= MOST_SIDE, "{name} is {w} x {h}, and the biggest texture in the game's dictionaries is {MOST_SIDE} x {MOST_SIDE}: make it smaller");
        let f = (platform.format)(u8::try_from(dxgi).unwrap_or(0));
        let known = f.bytes.filter(|_| !texture::dxgi_name(dxgi).contains(' ') && !matches!(dxgi, 27 | 53));
        let elem = known.with_context(|| format!("{name} is in DXGI format {dxgi}, which cannot be put into a dictionary: save it as BC7_UNORM, or give a PNG"))?;
        ensure!(!f.block || w % 4 == 0 && h % 4 == 0, "{name} is {w} x {h}, and in {form} both sides have to be a multiple of 4: resize it");
        let tiling = (platform.tiling)(5).context("no tiling 5")?;
        let pat = (tiling.pattern)(elem, f.block).with_context(|| format!("{name}: {form} has no layout in a dictionary"))?;
        let fits = |n: u32| (tiling.mips)(pat, elem as u64, if f.block { 4 } else { 1 }, w, h, n).map(|m| (n, m.1 as usize));
        let (levels, bytes) = (1..=most).rev().find_map(fits).with_context(|| format!("{name}: {w} x {h} has no layout in a dictionary"))?;

        // the header and the name's record
        let head = v.len();
        let record = head + 0x70;
        v.resize(record + 8, 0);
        v.extend(name.as_bytes());
        v.push(0);
        parts.push((head, record));
        parts.push((record, v.len()));
        v.resize(v.len().next_multiple_of(16), 0);
        put(&mut v, head + 0x08, &((bytes / elem) as u32).to_le_bytes());
        put(&mut v, head + 0x0C, &(elem as u16).to_le_bytes());
        // the fields without a known meaning have the value nearly every texture of the game has
        put(&mut v, head + 0x0E, &8u16.to_le_bytes());
        put(&mut v, head + 0x10, &0x980u64.to_le_bytes());
        put(&mut v, head + 0x18, &(0x6000_0000 + phys as u64).to_le_bytes());
        put(&mut v, head + 0x28, &ptr(head + 0x50));
        put(&mut v, head + 0x30, &ptr(record));
        put(&mut v, head + 0x38, &(w as u16).to_le_bytes());
        put(&mut v, head + 0x3A, &(h as u16).to_le_bytes());
        put(&mut v, head + 0x3C, &[1, 0, 1, dxgi as u8, 5, 0, levels as u8]);
        put(&mut v, head + 0x46, &[1]);
        put(&mut v, head + 0x4C, &[2]);
        put(&mut v, head + 0x60, &[0x41, 0x02, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);

        list.push((joaat(name), 0x5000_0000 + head as u64));
        pixels.push((phys, phys + bytes));
        phys = (phys + bytes).next_multiple_of(PAGE);
        ensure!(v.len() + phys <= MOST, "with {name} the dictionary comes to more than {} MB: use smaller pictures, or fewer", MOST >> 20);
        notes.push(format!("adds texture {name}: {w} x {h}, {form}, {why}, {levels} level{}; the game uses it only where a model or a menu names it", if levels == 1 { "" } else { "s" }));
    }

    // the lists, in the order of the hashes. The old ones stay behind, unused
    list.sort_by_key(|l| l.0);
    let hashes = v.len();
    v.extend(list.iter().flat_map(|l| l.0.to_le_bytes()));
    parts.push((hashes, v.len()));
    v.resize(v.len().next_multiple_of(16), 0);
    let pointers = v.len();
    v.extend(list.iter().flat_map(|l| l.1.to_le_bytes()));
    parts.push((pointers, v.len()));
    v.resize(v.len().next_multiple_of(16), 0);
    // an empty dictionary has no physical block, so its page map gets one more memory block than it has room for: a
    // new page map, with room for the most there are, four
    if old_phys == 0 {
        let map = v.len();
        v.resize(map + 0x10 + 4 * 8, 0);
        parts.push((map, v.len()));
        put(&mut v, 0x08, &ptr(map));
    }
    let len = grown(virt, v.len(), &parts);
    v.resize(len, 0);
    let phys = grown(old_phys, phys, &pixels);
    let counts = [(total as u16).to_le_bytes(), (total as u16).to_le_bytes()].concat();
    put(&mut v, 0x18, &1u64.to_le_bytes());
    put(&mut v, 0x20, &ptr(hashes));
    put(&mut v, 0x28, &counts);
    put(&mut v, 0x30, &ptr(pointers));
    put(&mut v, 0x38, &counts);
    if let Ok(map) = at(&v, 0x08, len - 0x10) {
        put(&mut v, map + 8, &[map_blocks(len) as u8, map_blocks(phys) as u8]);
    }
    v.reserve_exact(phys);
    v.extend(&d[virt..]);
    v.resize(len + phys, 0);

    // the pixels go in through the code that replaces a texture's
    let made = texture::dictionary(platform, &v, len)?;
    for n in &news {
        let t = made.iter().find(|t| t.name == n.name).with_context(|| format!("{} was not added", n.name))?;
        match &n.pixels {
            Pixels::Png(img) => texture::replace(&mut v, t, img),
            Pixels::Dds(file) => texture::read_dds(t, file).and_then(|l| texture::replace_dds(&mut v, t, &l)),
        }
        .with_context(|| n.name.clone())?;
    }
    Ok(Grown { bytes: v, virt: len, notes })
}

fn put(v: &mut [u8], o: usize, b: &[u8]) {
    v[o..o + b.len()].copy_from_slice(b)
}

/// The pointer to offset `o` of the virtual block.
fn ptr(o: usize) -> [u8; 8] {
    (0x5000_0000 + o as u64).to_le_bytes()
}

/// The offset the pointer at `o` of `d` has, when it is one into the first `virt` bytes.
fn at(d: &[u8], o: usize, virt: usize) -> Result<usize> {
    let p = u64::from_le_bytes(d.get(o..o + 8).context("a dictionary shorter than its header")?.try_into()?);
    ensure!((0x5000_0040..0x5000_0000 + virt as u64).contains(&p), "pointer 0x{p:x} is not in the virtual block");
    Ok((p - 0x5000_0000) as usize)
}

/// The game's own names have only these characters.
fn check_name(name: &str) -> Result<()> {
    ensure!(!name.is_empty() && name.len() <= LONGEST_NAME, "a texture's name has 1 to {LONGEST_NAME} characters, and this one has {}", name.len());
    ensure!(name.bytes().all(|c| c.is_ascii_alphanumeric() || b"_- ".contains(&c)), "{name} cannot be a new texture's name: use only the letters a to z, digits, _, - and spaces");
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::unconvert;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use vicerpf_core::platform::PS5;

    /// A dictionary laid out as the game's, of textures (name, width, height, DXGI format) of one level and whole
    /// pages, each full of bytes of its own; and the size of its virtual block.
    pub(crate) fn dict(of: &[(&str, u32, u32, u32)]) -> (Vec<u8>, usize) {
        let mut of = of.to_vec();
        of.sort_by_key(|t| joaat(t.0));
        let mut v = vec![0; 0x40];
        let map = v.len();
        v.resize(map + 0x20, 0);
        put(&mut v, 0x08, &ptr(map));
        let mut phys = Vec::new();
        if !of.is_empty() {
            let n = (of.len() as u16).to_le_bytes();
            put(&mut v, 0x18, &1u64.to_le_bytes());
            let hashes = v.len();
            put(&mut v, 0x20, &ptr(hashes));
            put(&mut v, 0x28, &[n, n].concat());
            put(&mut v, 0x38, &[n, n].concat());
            v.extend(of.iter().flat_map(|t| joaat(t.0).to_le_bytes()));
            v.resize(v.len().next_multiple_of(16), 0);
            let list = v.len();
            put(&mut v, 0x30, &ptr(list));
            v.resize((list + 8 * of.len()).next_multiple_of(16), 0);
            for (i, &(name, w, h, dxgi)) in of.iter().enumerate() {
                let f = (XBOX_SERIES.format)(dxgi as u8);
                let (elem, side) = (f.bytes.unwrap(), if f.block { 4 } else { 1 });
                let n = (w / side) as usize * (h / side) as usize;
                assert_eq!(n * elem as usize % PAGE, 0);
                let head = v.len();
                put(&mut v, list + 8 * i, &ptr(head));
                v.resize(head + 0x78, 0);
                v.extend(name.as_bytes());
                v.push(0);
                v.resize(v.len().next_multiple_of(16), 0);
                put(&mut v, head + 0x08, &(n as u32).to_le_bytes());
                put(&mut v, head + 0x0C, &(elem as u16).to_le_bytes());
                put(&mut v, head + 0x18, &(0x6000_0000 + phys.len() as u64).to_le_bytes());
                put(&mut v, head + 0x30, &ptr(head + 0x70));
                put(&mut v, head + 0x38, &[w as u16, h as u16].map(u16::to_le_bytes).concat());
                put(&mut v, head + 0x3C, &[1, 0, 1, dxgi as u8, 5, 0, 1]);
                phys.extend((0..n * elem as usize).map(|b| (b * 7 + b / 251 + i * 31) as u8));
            }
        }
        let virt = v.len();
        put(&mut v, map + 8, &[map_blocks(virt) as u8, map_blocks(phys.len()) as u8]);
        v.extend(phys);
        (v, virt)
    }

    /// A picture whose every pixel has its place in it.
    pub(crate) fn picture(w: u32, h: u32) -> Image {
        Image { width: w, height: h, kind: Px::Rgba8, px: (0..h).flat_map(|y| (0..w).flat_map(move |x| [x as u8, y as u8, (x / 8 * 40) as u8, 255])).collect() }
    }

    fn png(name: &str, w: u32, h: u32) -> New {
        New { name: name.into(), pixels: Pixels::Png(picture(w, h)) }
    }

    /// All that is told of `new` (`v` bytes of virtual block), made of `old` (`virt`) by adding textures `names`.
    pub(crate) fn whole(old: &[u8], virt: usize, new: &[u8], v: usize, names: &[&str]) -> Result<Vec<Texture>> {
        let (was, is) = (texture::dictionary(&XBOX_SERIES, old, virt)?, texture::dictionary(&XBOX_SERIES, new, v)?);
        ensure!(is.len() == was.len() + names.len(), "{} textures and {} new, and now {}", was.len(), names.len(), is.len());
        // the old bytes: the header but its lists, the rest of the virtual block but the page map's two counts, the pixels
        let (map, now) = (at(old, 8, virt)?, at(new, 8, v)?);
        ensure!(map == now || old.len() == virt, "a new page map without need");
        for o in (0..virt).filter(|o| !(0x18..0x3C).contains(o) && (*o != map + 8 && *o != map + 9) && !(map != now && (8..16).contains(o))) {
            ensure!(old[o] == new[o], "byte 0x{o:x} of the virtual block changed");
        }
        ensure!(new[v..].starts_with(&old[virt..]), "old pixels changed");
        ensure!(v % 16 == 0 && (new.len() - v) % PAGE == 0, "blocks of 0x{v:x} and 0x{:x} bytes", new.len() - v);
        ensure!(new[now + 8..now + 10] == [map_blocks(v) as u8, map_blocks(new.len() - v) as u8], "page map with wrong counts");
        // the lists
        let n = is.len();
        let u16s = |o: usize| u16::from_le_bytes([new[o], new[o + 1]]) as usize;
        ensure!([0x28, 0x2A, 0x38, 0x3A].iter().all(|&o| u16s(o) == n) && new[0x18..0x20] == 1u64.to_le_bytes(), "wrong counts");
        let (hashes, heads) = (at(new, 0x20, v)?, at(new, 0x30, v)?);
        let hash = |i: usize| u32::from_le_bytes(new[hashes + 4 * i..][..4].try_into().unwrap());
        let head = |d: &[u8], list: usize, i: usize, virt: usize| at(d, list + 8 * i, virt);
        // no header, name or list lies across two memory blocks. The pixels are asked by `unreadable` below
        let mut parts = vec![(hashes, 4 * n), (heads, 8 * n)];
        for i in 0..n {
            let h = head(new, heads, i, v)?;
            let name = at(new, h + 0x30, v)?;
            parts.extend([(h, 0x70), (name, 8 + is[i].name.len() + 1)]);
        }
        if let Some((i, c)) = vicerpf_core::write::cut_part(v, new.len() - v, parts.iter().copied()) {
            anyhow::bail!("0x{:x} bytes at 0x{:x} lie across two memory blocks, cut at 0x{c:x}", parts[i].1, parts[i].0);
        }
        // the page map's slots end before whatever comes after it: a list, a header, a name's record or the block's end
        let mut next = vec![hashes, heads, v];
        for i in 0..n {
            let h = head(new, heads, i, v)?;
            next.extend([Some(h), at(new, h + 0x28, v).ok(), at(new, h + 0x30, v).ok()].into_iter().flatten());
        }
        let next = next.into_iter().filter(|&o| o > now).min().unwrap_or(v);
        ensure!(now + 0x10 + 8 * (map_blocks(v) + map_blocks(new.len() - v)) <= next, "the page map runs into what comes after it");
        for (i, t) in is.iter().enumerate() {
            ensure!(hash(i) == joaat(&t.name) && (i == 0 || hash(i - 1) < hash(i)), "{} is out of order", t.name);
            ensure!((t.at - v) % PAGE == 0, "{} starts at 0x{:x}", t.name, t.at - v);
            match was.iter().position(|w| w.name == t.name) {
                Some(w) => ensure!(
                    head(old, at(old, 0x30, virt)?, w, virt)? == head(new, heads, i, v)? && was[w].at - virt == t.at - v && was[w].data == t.data,
                    "{} moved or changed", t.name
                ),
                None => ensure!(names.contains(&t.name.as_str()), "{} is new", t.name),
            }
        }
        let mut order: Vec<_> = is.iter().map(|t| (t.at, t.at + t.data.len())).collect();
        order.sort();
        ensure!(order.last().is_none_or(|o| o.1 <= new.len()), "pixels past the end");
        // (a few of the game's own textures share their pixels)
        for t in is.iter().filter(|t| names.contains(&t.name.as_str())) {
            ensure!(is.iter().all(|o| o.name == t.name || o.at + o.data.len() <= t.at || t.at + t.data.len() <= o.at), "{} lies in another's pixels", t.name);
        }
        if let Some(cut) = crate::modpack::unreadable(&XBOX_SERIES, new, "x.ztd", v as u64) {
            anyhow::bail!("{cut}");
        }
        Ok(is)
    }

    fn named<'a>(texs: &'a [Texture], name: &str) -> &'a Texture {
        texs.iter().find(|t| t.name == name).unwrap()
    }

    #[test]
    fn a_new_png_and_a_new_dds_go_into_a_dictionary_beside_what_it_has() {
        let (d, virt) = dict(&[("bolt", 64, 64, 98), ("axe", 32, 32, 28), ("crate", 32, 64, 28)]);
        let dds = {
            let (o, v) = dict(&[("any", 64, 64, 98)]);
            let t = &texture::dictionary(&XBOX_SERIES, &o, v).unwrap()[0];
            texture::dds(t, &texture::levels(t).unwrap())
        };
        // through the files of a mod
        let dir = std::env::temp_dir().join(format!("vicerpf-ztdnew-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |n: &str, b: &[u8]| {
            std::fs::write(dir.join(n), b).unwrap();
            (n.to_string(), dir.join(n))
        };
        let pic = |w, h| crate::pedpicture::png(&picture(w, h)).unwrap();
        let files = [file("Door sign.png", &pic(96, 40)), file("wheel.dds", &dds), file("axe.png", &pic(32, 32))];
        let made = unconvert::entry_sized(&[], &XBOX_SERIES, &d, "x.ztd", virt as u64, &files, false).unwrap();
        // what is replaced is replaced as without the new ones
        let replaced = unconvert::entry_sized(&[], &XBOX_SERIES, &d, "x.ztd", virt as u64, &files[2..], false).unwrap();
        assert!(replaced.virt == virt as u64 && replaced.notes.is_empty() && replaced.bytes.len() == d.len() && replaced.bytes != d);
        let texs = whole(&replaced.bytes, virt, &made.bytes, made.virt as usize, &["Door sign", "wheel"]).unwrap();
        let (sign, wheel) = (named(&texs, "Door sign"), named(&texs, "wheel"));
        // RGBA8 as two of the three are, down to 1 x 1; every pixel of it
        assert_eq!((sign.width, sign.height, sign.levels, sign.format.dxgi, sign.kind), (96, 40, 7, 28, 1));
        assert!(texture::pixels(sign, &texture::levels(sign).unwrap()[0]).unwrap().px == picture(96, 40).px);
        assert_eq!((wheel.width, wheel.height, wheel.levels, wheel.format.dxgi), (64, 64, 1, 98));
        assert!(texture::dds(wheel, &texture::levels(wheel).unwrap()) == dds);
        assert_eq!(made.notes[0], "adds texture Door sign: 96 x 40, R8G8B8A8_UNORM, the format most of this dictionary's pictures have, 7 levels; the game uses it only where a model or a menu names it");
        assert_eq!(made.notes[1], "adds texture wheel: 64 x 64, BC7_UNORM, as the DDS has it, 1 level; the game uses it only where a model or a menu names it");
        // nothing to put in: the entry as it was
        let same = unconvert::entry_sized(&[], &XBOX_SERIES, &d, "x.ztd", virt as u64, &[], false).unwrap();
        assert!(same.bytes == d && same.virt == virt as u64);
        assert!(add(&XBOX_SERIES, &d, virt, Vec::new()).unwrap().bytes == d);
        // of two mods' new textures of one name the later one is taken
        std::fs::create_dir_all(dir.join("later")).unwrap();
        std::fs::write(dir.join("later/wheel.png"), pic(32, 32)).unwrap();
        let two = [files[1].clone(), ("wheel.png".into(), dir.join("later/wheel.png"))];
        let made = unconvert::entry_sized(&[], &XBOX_SERIES, &d, "x.ztd", virt as u64, &two, false).unwrap();
        let texs = whole(&d, virt, &made.bytes, made.virt as usize, &["wheel"]).unwrap();
        assert_eq!(named(&texs, "wheel").width, 32);
        // a name that differs only in its case is a mistake as before
        let err = format!("{:#}", unconvert::entry(&[], &XBOX_SERIES, &d, "x.ztd", virt as u64, &[file("Bolt.png", &pic(64, 64))]).unwrap_err());
        assert!(err.contains("x.ztd has no texture Bolt, but has bolt"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_empty_dictionary_takes_a_texture() {
        let (d, virt) = dict(&[]);
        assert_eq!((d.len(), virt), (96, 96));
        let g = add(&XBOX_SERIES, &d, virt, vec![png("logo", 256, 128), png("back", 512, 512)]).unwrap();
        let texs = whole(&d, virt, &g.bytes, g.virt, &["logo", "back"]).unwrap();
        // BC7, down to 4 on the shorter side
        assert_eq!((named(&texs, "logo").format.dxgi, named(&texs, "logo").levels), (98, 6));
        let px = texture::pixels(named(&texs, "logo"), &texture::levels(named(&texs, "logo")).unwrap()[0]).unwrap().px;
        let off = px.iter().zip(&picture(256, 128).px).map(|(a, b)| a.abs_diff(*b) as usize).sum::<usize>();
        assert!(off / px.len() < 4, "{off}");
        assert!(g.notes[0].contains("BC7_UNORM, as this dictionary has no picture to go by, 6 levels"), "{}", g.notes[0]);
    }

    #[test]
    fn the_format_is_the_one_most_pictures_have() {
        let of = |t: &[(&str, u32, u32, u32)]| {
            let (d, virt) = dict(t);
            let g = add(&XBOX_SERIES, &d, virt, vec![png("new", 64, 64)]).unwrap();
            let dxgi = named(&whole(&d, virt, &g.bytes, g.virt, &["new"]).unwrap(), "new").format.dxgi;
            (dxgi, g.notes[0].clone())
        };
        assert_eq!(of(&[("a", 64, 64, 99), ("b", 64, 64, 99), ("c", 64, 64, 98)]).0, 99);
        // two as common: the first one in the list, so the one with the lower hash
        let first = if joaat("a") < joaat("b") { 99 } else { 98 };
        assert_eq!(of(&[("a", 64, 64, 99), ("b", 64, 64, 98)]).0, first);
        // BC6H, which no PNG can be written in, does not count
        assert_eq!(of(&[("a", 64, 64, 95)]).0, 98);
        let (dxgi, note) = of(&[("a", 128, 64, 80)]);
        assert!(dxgi == 80 && note.contains("keeps only the red of a picture"), "{note}");
    }

    #[test]
    fn a_grown_dictionary_has_no_part_across_two_memory_blocks() {
        // names long enough that the virtual block passes 64 KiB, and pixels of all kinds of sizes
        let (d, virt) = dict(&[("bolt", 64, 64, 98), ("axe", 32, 32, 28)]);
        let names: Vec<String> = (0..260).map(|i| format!("{:a<120}{i}", "n")).collect();
        for n in [1, 14, 15, 16, 17, 30, 31, 254, 260] {
            let news = names[..n].iter().map(|n| png(n, 32, 32)).collect();
            let g = add(&XBOX_SERIES, &d, virt, news).unwrap();
            whole(&d, virt, &g.bytes, g.virt, &names[..n].iter().map(String::as_str).collect::<Vec<_>>()).unwrap_or_else(|e| panic!("{n}: {e:#}"));
        }
        // and one more into what was grown
        let g = add(&XBOX_SERIES, &d, virt, vec![png("one", 128, 128)]).unwrap();
        let h = add(&XBOX_SERIES, &g.bytes, g.virt, vec![png("two", 256, 128)]).unwrap();
        whole(&g.bytes, g.virt, &h.bytes, h.virt, &["two"]).unwrap();
    }

    #[test]
    fn what_cannot_be_added_is_told_in_one_sentence() {
        let (d, virt) = dict(&[("bolt", 64, 64, 98)]);
        let err = |news: Vec<New>| {
            let e = format!("{:#}", add(&XBOX_SERIES, &d, virt, news).map(|_| ()).unwrap_err());
            assert!(!e.contains(['\n', ';']), "{e}");
            e
        };
        let flat = |w: u32, h: u32| New { name: "x".into(), pixels: Pixels::Png(Image { width: w, height: h, kind: Px::Rgba8, px: Vec::new() }) };
        assert_eq!(err(vec![flat(8192, 64)]), "x is 8192 x 64, and the biggest texture in the game's dictionaries is 4096 x 4096: make it smaller");
        assert_eq!(err(vec![flat(64, 50)]), "x is 64 x 50, and in BC7_UNORM both sides have to be a multiple of 4: resize it");
        assert_eq!(err(vec![png("x", 64, 64), png("x", 64, 64)]), "texture x is there twice");
        assert_eq!(err(vec![png("BOLT", 64, 64)]), "textures bolt and BOLT differ only in upper and lower case, which is one name to the game: rename one");
        assert_eq!(err(vec![png("x", 64, 64), png("X", 64, 64)]), "textures x and X differ only in upper and lower case, which is one name to the game: rename one");
        assert!(err(vec![png("caf\u{e9}", 64, 64)]).contains("cannot be a new texture's name"));
        assert!(err(vec![png(&"n".repeat(256), 64, 64)]).contains("1 to 255 characters"));
        assert!(err(vec![New { name: "x".into(), pixels: Pixels::Png(Image { width: 64, height: 64, kind: Px::Grey16, px: vec![0; 8192] }) }]).contains("16-bit grey"));
        // not a power of two is fine, as in the game's own
        let g = add(&XBOX_SERIES, &d, virt, vec![png("x", 960, 540)]).unwrap();
        assert_eq!(named(&whole(&d, virt, &g.bytes, g.virt, &["x"]).unwrap(), "x").levels, 8);
        let ps5 = format!("{:#}", add(&PS5, &d, virt, vec![png("bolt_typo", 64, 64)]).map(|_| ()).unwrap_err());
        assert!(ps5.contains("PS5") && ps5.contains("bolt_typo"), "{ps5}");
    }

    /// With VICERPF_GAME_DIR: every dictionary of the game takes a PNG, and with it all it had is as it was and the
    /// new texture has its pixels. One it takes nothing into is counted with its reason.
    #[test]
    #[ignore = "reads every texture dictionary: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_dictionary_takes_a_texture() {
        let (textured, empty, formats) = (AtomicUsize::new(0), AtomicUsize::new(0), std::sync::Mutex::new(std::collections::BTreeMap::<u32, usize>::new()));
        crate::tests::every(&["td"], |_, d, virt| {
            // nothing added: the entry as it was
            let same = unconvert::entry_sized(&[], &XBOX_SERIES, d, "x.ztd", virt as u64, &[], false)?;
            ensure!(same.bytes == d && same.virt == virt as u64, "changed with nothing added");
            const NAME: &str = "vicerpf_new_texture";
            let news = vec![png(NAME, 256, 128)];
            let Grown { bytes, virt: v, .. } = add(&XBOX_SERIES, d, virt, news)?;
            let texs = whole(d, virt, &bytes, v, &[NAME])?;
            let t = named(&texs, NAME);
            let (dxgi, _) = format_of(&texs[..]);
            *formats.lock().unwrap().entry(t.format.dxgi).or_default() += 1;
            // the pixels: what a DDS of it holds goes in and out as it is, and in RGBA8 they are the picture's
            let levels = texture::levels(t)?;
            ensure!((t.width, t.height) == (256, 128) && levels.len() == t.levels as usize && dxgi != 0);
            let mut plain = add(&XBOX_SERIES, d, virt, vec![New { name: NAME.into(), pixels: Pixels::Dds(texture::dds(t, &levels)) }])?;
            ensure!(plain.bytes == bytes && plain.virt == v, "its own DDS gives another dictionary");
            plain.bytes.clear();
            let was = picture(256, 128).px;
            let now = texture::pixels(t, &levels[0])?;
            // the channels the format keeps
            let keeps = match t.format.dxgi {
                54 | 56 | 61 | 65 | 80 => 1,
                34 | 49 | 83 => 2,
                _ => 4,
            };
            if now.kind == Px::Rgba8 {
                let off: usize = now.px.chunks_exact(4).zip(was.chunks_exact(4)).map(|(a, b)| (0..keeps).map(|c| a[c].abs_diff(b[c]) as usize).sum::<usize>()).sum();
                ensure!(t.format.dxgi == 65 || off / (now.px.len() / 4 * keeps) < 8, "DXGI {}: {off} off", t.format.dxgi);
            }
            if texture::empty_dictionary(d, virt) { &empty } else { &textured }.fetch_add(1, Relaxed);
            Ok(())
        });
        println!("{} with textures, {} empty; the new one's formats: {:?}", textured.into_inner(), empty.into_inner(), formats.into_inner().unwrap());
    }
}
