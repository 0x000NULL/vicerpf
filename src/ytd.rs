//! GTA V's texture dictionary (`.ytd`) turned into GTA VI's (`.ztd`): `vicerpf gta5 textures`. Code of our own.
//!
//! A `.ytd` is an `RSC7` resource of version 13: the 16-byte header (src/gta5.rs), then deflated data, which is the
//! virtual block and then the physical block. Pointers are 0x50000000 + an offset into the first, or 0x60000000 +
//! one into the second. The root has a pointer to the texture pointers at +0x30 and their count (u16) at +0x38. A
//! texture: +0x28 pointer to its name (text ending in 0), +0x50 width u16, +0x52 height u16, +0x54 depth u16, +0x56
//! bytes a row of level 0 u16, +0x58 format (D3DFORMAT: four letters or a number), +0x5D levels u8, +0x70 pointer
//! to the pixels: every level row by row, one after another, level 0 first.
//!
//! The `.ztd` is laid out as the game's own are (docs/FORMAT.md, Texture dictionaries).

use crate::gta5::{flags_size, u32_at, RSC7};
use crate::texture::{self, Texture};
use anyhow::{bail, ensure, Context, Result};
use std::io::Read;
use std::path::Path;
use vicerpf_core::hash::joaat;
use vicerpf_core::platform::XBOX_SERIES;

/// The version of a GTA V `.ytd`. The 2025 Enhanced edition's has another and another layout.
const YTD: u32 = 13;

/// GTA V's formats GTA VI has too: D3DFORMAT, the name it goes by, the DXGI number.
const FORMATS: &[(u32, &str, u8)] = &[
    (u32::from_le_bytes(*b"DXT1"), "DXT1", 71),
    (u32::from_le_bytes(*b"DXT3"), "DXT3", 74),
    (u32::from_le_bytes(*b"DXT5"), "DXT5", 77),
    (u32::from_le_bytes(*b"BC7 "), "BC7", 98),
    (21, "A8R8G8B8", 87),
];

/// A texture of a `.ytd` in a format GTA VI has, its levels as they are stored: linear, row by row.
struct Source {
    name: String,
    width: u16,
    height: u16,
    format: &'static str,
    dxgi: u8,
    /// the levels the file says it has
    said: usize,
    levels: Vec<Vec<u8>>,
}

/// One texture that was converted.
#[derive(Debug, PartialEq)]
pub struct Done {
    pub name: String,
    pub width: u16,
    pub height: u16,
    pub format: &'static str,
    /// levels written, and levels the `.ytd` has
    pub levels: usize,
    pub had: usize,
}

/// What `convert` made: a sized resource file (`VRES`) of the `.ztd`, and the textures left out with why.
pub struct Converted {
    pub file: Vec<u8>,
    pub done: Vec<Done>,
    pub left: Vec<(String, String)>,
}

fn u16_at(d: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(d.get(o..o + 2).context("cut short")?.try_into().unwrap()))
}

fn u64_at(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(d.get(o..o + 8).context("cut short")?.try_into().unwrap()))
}

/// The virtual and the physical block of a `.ytd`.
fn blocks(d: &[u8]) -> Result<(Vec<u8>, Vec<u8>)> {
    ensure!(d.len() >= 16 && u32_at(d, 0)? == RSC7, "not a GTA V resource (no RSC7 header)");
    let version = u32_at(d, 4)?;
    ensure!(version == YTD, "a resource of version {version}: vicerpf reads .ytd files of version {YTD}, not those of GTA V Enhanced or other kinds of file");
    let (virt, phys) = (flags_size(u32_at(d, 8)?), flags_size(u32_at(d, 12)?));
    let mut all = Vec::new();
    flate2::read::DeflateDecoder::new(&d[16..]).take(virt + phys).read_to_end(&mut all).context("it does not inflate: cut short or damaged")?;
    ensure!(all.len() as u64 == virt + phys, "it inflates to {} bytes, and its header says {}: cut short", all.len(), virt + phys);
    let physical = all.split_off(virt as usize);
    Ok((all, physical))
}

/// A `.ytd`'s textures, and the ones not read with why.
fn read(d: &[u8]) -> Result<(Vec<Source>, Vec<(String, String)>)> {
    let (v, p) = blocks(d)?;
    let at = |ptr: u64| -> Result<usize> {
        ensure!((0x5000_0000..0x5000_0000 + v.len() as u64).contains(&ptr), "pointer 0x{ptr:x} is not in the virtual block");
        Ok((ptr - 0x5000_0000) as usize)
    };
    let count = u16_at(&v, 0x38)? as usize;
    ensure!(count > 0, "a dictionary of no textures");
    let list = at(u64_at(&v, 0x30)?)?;
    let (mut out, mut left) = (Vec::<Source>::new(), Vec::new());
    for i in 0..count {
        let t = at(u64_at(&v, list + 8 * i)?).with_context(|| format!("texture {i}"))?;
        let n = &v[at(u64_at(&v, t + 0x28)?).with_context(|| format!("texture {i}'s name"))?..];
        let name = String::from_utf8_lossy(&n[..n.iter().position(|&b| b == 0).unwrap_or(n.len())]).into_owned();
        let taken = out.iter().any(|o| joaat(&o.name) == joaat(&name));
        let read = if name.is_empty() {
            Err(anyhow::anyhow!("it has no name"))
        } else if taken {
            Err(anyhow::anyhow!("another texture has its name"))
        } else {
            source(&v, &p, t, &name)
        };
        match read {
            Ok(s) => out.push(s),
            Err(e) => left.push((if name.is_empty() { format!("texture {i}") } else { name }, format!("{e:#}"))),
        }
    }
    Ok((out, left))
}

/// The texture whose header is at `t` of the virtual block `v`, its pixels from the physical block `p`.
fn source(v: &[u8], p: &[u8], t: usize, name: &str) -> Result<Source> {
    let (width, height, depth, row) = (u16_at(v, t + 0x50)?, u16_at(v, t + 0x52)?, u16_at(v, t + 0x54)?, u16_at(v, t + 0x56)?);
    let code = u32_at(v, t + 0x58)?;
    let said = *v.get(t + 0x5D).context("cut short")? as usize;
    let Some(&(_, format, dxgi)) = FORMATS.iter().find(|f| f.0 == code) else {
        let letters = code.to_le_bytes();
        let shown = if letters.iter().all(|b| b.is_ascii_graphic() || *b == b' ') { String::from_utf8_lossy(&letters).trim().to_string() } else { code.to_string() };
        bail!("format {shown} is not converted yet");
    };
    ensure!(width > 0 && height > 0, "its size is {width} x {height}");
    ensure!(depth <= 1, "it has {depth} slices, and only flat textures are converted");
    let f = (XBOX_SERIES.format)(dxgi);
    let elem = f.bytes.unwrap();
    let wide = |px: u16, l: usize| (px as usize >> l).max(1).div_ceil(if f.block { 4 } else { 1 });
    // a row with padding would shift every line after it
    ensure!(f.block || row as usize == width as usize * elem, "its rows are {row} bytes, not {}", width as usize * elem);
    let ptr = u64_at(v, t + 0x70)?;
    ensure!((0x6000_0000..0x6000_0000 + p.len() as u64).contains(&ptr), "its pixels are not in the physical block");
    let mut from = (ptr - 0x6000_0000) as usize;
    let mut levels = Vec::new();
    // no level comes after the 1 x 1 one
    for l in 0..said.clamp(1, 16 - width.max(height).leading_zeros() as usize) {
        let len = wide(width, l) * wide(height, l) * elem;
        let Some(b) = p.get(from..from + len) else { break };
        levels.push(b.to_vec());
        from += len;
    }
    ensure!(!levels.is_empty(), "its pixels are cut short");
    Ok(Source { name: name.to_string(), width, height, format, dxgi, said: said.max(1), levels })
}

/// How many memory blocks the game makes of a resource block of `size` bytes: one of the whole 64 KiB part, one
/// of the rest (docs/FORMAT.md, Memory map of a resource).
fn map_blocks(size: usize) -> usize {
    (size >= 0x1_0000) as usize + (size & 0xFFF0 != 0) as usize
}

/// A `.ztd`'s virtual and physical block with `textures` in it, laid out as the game's own.
fn write(mut textures: Vec<Source>) -> Result<(Vec<u8>, Vec<u8>, Vec<Done>)> {
    textures.sort_by_key(|t| joaat(&t.name));
    let mut done = Vec::new();
    // each texture's levels kept, elements stored and place in the physical block
    let mut laid = Vec::new();
    let mut phys = 0usize;
    for t in &textures {
        let f = (XBOX_SERIES.format)(t.dxgi);
        let elem = f.bytes.unwrap();
        let tiling = (XBOX_SERIES.tiling)(5).unwrap();
        let pat = (tiling.pattern)(elem, f.block).unwrap();
        let fits = |n: usize| (tiling.mips)(pat, elem as u64, if f.block { 4 } else { 1 }, t.width as u32, t.height as u32, n as u32).map(|m| (n, m.1 as usize));
        let (levels, bytes) = (1..=t.levels.len()).rev().find_map(fits).with_context(|| format!("{}: {} x {} has no layout in GTA VI", t.name, t.width, t.height))?;
        laid.push((levels, bytes / elem, phys));
        done.push(Done { name: t.name.clone(), width: t.width, height: t.height, format: t.format, levels, had: t.said });
        phys = (phys + bytes).next_multiple_of(0x1000);
    }
    ensure!(phys <= 0x7FFF_FFF0, "its pixels take more than 2 GB");
    let n = textures.len();
    ensure!(n <= u16::MAX as usize, "{n} textures in one dictionary");
    // root, page map, hashes, pointers, headers, names. The page map has room for the most blocks there are, four
    let hashes = 0x40 + 0x10 + 4 * 8;
    let pointers = (hashes + 4 * n).next_multiple_of(16);
    let headers = (pointers + 8 * n).next_multiple_of(16);
    let mut names = headers + 0x70 * n;
    let mut v = vec![0u8; names];
    let put = |v: &mut Vec<u8>, o: usize, b: &[u8]| v[o..o + b.len()].copy_from_slice(b);
    let ptr = |o: usize| (0x5000_0000 + o as u64).to_le_bytes();
    let counts = [(n as u16).to_le_bytes(), (n as u16).to_le_bytes()].concat();
    put(&mut v, 0x08, &ptr(0x40));
    put(&mut v, 0x18, &1u64.to_le_bytes());
    put(&mut v, 0x20, &ptr(hashes));
    put(&mut v, 0x28, &counts);
    put(&mut v, 0x30, &ptr(pointers));
    put(&mut v, 0x38, &counts);
    for (i, (t, &(levels, elements, at))) in textures.iter().zip(&laid).enumerate() {
        let h = headers + 0x70 * i;
        put(&mut v, hashes + 4 * i, &joaat(&t.name).to_le_bytes());
        put(&mut v, pointers + 8 * i, &ptr(h));
        put(&mut v, h + 0x08, &(elements as u32).to_le_bytes());
        put(&mut v, h + 0x0C, &((XBOX_SERIES.format)(t.dxgi).bytes.unwrap() as u16).to_le_bytes());
        // the fields without a known meaning have the value nearly every texture of the game has
        put(&mut v, h + 0x0E, &8u16.to_le_bytes());
        put(&mut v, h + 0x10, &0x980u64.to_le_bytes());
        put(&mut v, h + 0x18, &(0x6000_0000 + at as u64).to_le_bytes());
        put(&mut v, h + 0x28, &ptr(h + 0x50));
        put(&mut v, h + 0x30, &ptr(names));
        put(&mut v, h + 0x38, &t.width.to_le_bytes());
        put(&mut v, h + 0x3A, &t.height.to_le_bytes());
        put(&mut v, h + 0x3C, &[1, 0, 1, t.dxgi, 5, 0, levels as u8]);
        put(&mut v, h + 0x46, &[1]);
        put(&mut v, h + 0x4B, &[2]);
        put(&mut v, h + 0x60, &[0x41, 0x02, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF]);
        names = (names + 8 + t.name.len() + 1).next_multiple_of(8);
        v.extend([0; 8]);
        v.extend(t.name.as_bytes());
        v.resize(names, 0);
    }
    v.resize(v.len().next_multiple_of(16), 0);
    let maps = [map_blocks(v.len()) as u8, map_blocks(phys) as u8];
    put(&mut v, 0x48, &maps);
    // the pixels go in through the same code that writes a DDS into a game's texture
    let virt = v.len();
    v.resize(virt + phys, 0);
    let made: Vec<Texture> = texture::dictionary(&XBOX_SERIES, &v, virt)?;
    for ((t, m), &(levels, _, _)) in textures.iter().zip(&made).zip(&laid) {
        texture::replace_dds(&mut v, m, &t.levels[..levels]).with_context(|| t.name.clone())?;
    }
    let p = v.split_off(virt);
    Ok((v, p, done))
}

/// GTA V's `.ytd` `d` as a GTA VI `.ztd`.
pub fn convert(d: &[u8]) -> Result<Converted> {
    let (textures, left) = read(d)?;
    if textures.is_empty() {
        bail!("no texture in it can be converted: {}", left.iter().map(|(n, why)| format!("{n}: {why}")).collect::<Vec<_>>().join("; "));
    }
    let (v, p, done) = write(textures)?;
    let mut file = b"VRES".to_vec();
    for n in [1, v.len() as u32, p.len() as u32] {
        file.extend(n.to_le_bytes());
    }
    file.extend(v);
    file.extend(p);
    Ok(Converted { file, done, left })
}

/// `vicerpf gta5 textures`: writes the `.ztd` to `out`, and says what was left out.
pub fn print(ytd: &Path, out: &Path, json: bool) -> Result<()> {
    let bytes = std::fs::read(ytd).with_context(|| ytd.display().to_string())?;
    let c = convert(&bytes).with_context(|| ytd.display().to_string())?;
    ensure!(out.extension().is_some_and(|e| e.eq_ignore_ascii_case("ztd")), "{}: give the .ztd file to write", out.display());
    ensure!(!out.exists(), "{} is there already: give another name", out.display());
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
    }
    std::fs::write(out, &c.file).with_context(|| out.display().to_string())?;
    if json {
        println!("{}", serde_json::json!({ "file": out, "textures": c.done.iter().map(|t| serde_json::json!({ "name": t.name, "width": t.width, "height": t.height, "format": t.format, "levels": t.levels, "levels_in_ytd": t.had })).collect::<Vec<_>>(), "left_out": c.left.iter().map(|(n, why)| serde_json::json!({ "name": n, "why": why })).collect::<Vec<_>>() }));
        return Ok(());
    }
    println!("{}, textures: {}", out.display(), c.done.len());
    for t in &c.done {
        let of = if t.had > t.levels { format!(" of {}", t.had) } else { String::new() };
        println!("  {}  {} x {}  {}  {}{of} levels", t.name, t.width, t.height, t.format, t.levels);
    }
    if !c.left.is_empty() {
        println!("left out: {}", c.left.len());
        for (n, why) in &c.left {
            println!("  {n}: {why}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// A texture for `ytd`: name, width, height, D3DFORMAT, the levels it says it has, its pixel bytes.
    type Made<'a> = (&'a str, u16, u16, &'a [u8; 4], u8, Vec<u8>);

    /// The bytes of `levels` levels, no two elements of a level alike.
    fn chain(w: usize, h: usize, elem: usize, block: bool, levels: usize) -> Vec<Vec<u8>> {
        let side = |n: usize, l: usize| (n >> l).max(1).div_ceil(if block { 4 } else { 1 });
        (0..levels).map(|l| (0..side(w, l) * side(h, l)).flat_map(|i| ((i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ l as u64).to_le_bytes().repeat(2)[..elem].to_vec()).collect()).collect()
    }

    /// A `.ytd` made here, as GTA V lays one out: one page of 0x2000 << n bytes for each block.
    fn ytd(textures: &[Made]) -> Vec<u8> {
        let (mut v, mut p) = (vec![0u8; 0x40 + 8 * textures.len() + 0x90 * textures.len()], Vec::new());
        let ptr = |o: usize| (0x5000_0000 + o as u64).to_le_bytes();
        v[0x30..0x38].copy_from_slice(&ptr(0x40));
        v[0x38..0x3A].copy_from_slice(&(textures.len() as u16).to_le_bytes());
        for (i, (name, w, h, format, levels, pixels)) in textures.iter().enumerate() {
            let t = 0x40 + 8 * textures.len() + 0x90 * i;
            let name_at = v.len();
            v.extend(name.as_bytes());
            v.push(0);
            v[0x40 + 8 * i..0x48 + 8 * i].copy_from_slice(&ptr(t));
            v[t + 0x28..t + 0x30].copy_from_slice(&ptr(name_at));
            let row = if format[3] == 0 { w * 4 } else { w.div_ceil(4) * if *format == b"DXT1" { 8 } else { 16 } };
            for (k, x) in [*w, *h, 1, row].iter().enumerate() {
                v[t + 0x50 + 2 * k..t + 0x52 + 2 * k].copy_from_slice(&x.to_le_bytes());
            }
            v[t + 0x58..t + 0x5C].copy_from_slice(*format);
            v[t + 0x5D] = *levels;
            v[t + 0x70..t + 0x78].copy_from_slice(&(0x6000_0000 + p.len() as u64).to_le_bytes());
            p.extend(pixels);
        }
        // shift n: the base page is 0x200 << n, and bit 27 counts one
        let mut flags = Vec::new();
        for b in [&mut v, &mut p] {
            let n = (0..15).find(|n| 0x200usize << n >= b.len()).unwrap();
            b.resize(0x200 << n, 0);
            flags.extend((n as u32 | 1 << 27).to_le_bytes());
        }
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&v).unwrap();
        z.write_all(&p).unwrap();
        [&RSC7.to_le_bytes()[..], &YTD.to_le_bytes(), &flags, &z.finish().unwrap()].concat()
    }

    /// The textures of a converted file, read back as `mod pack` and `convert` read one.
    fn back(file: &[u8]) -> Vec<Texture> {
        let (virt, d) = crate::modpack::sized(file).expect("a sized resource file");
        texture::dictionary(&XBOX_SERIES, d, virt as usize).unwrap()
    }

    /// One texture of each format, with every level: the `.ztd` gives back the same names, sizes, formats and
    /// level bytes, in the order of their hashes.
    #[test]
    fn a_ytd_of_every_format_becomes_a_ztd() {
        let cases: [(&str, u16, u16, &[u8; 4], usize, bool, usize, u32); 5] = [
            ("body_d1", 256, 128, b"DXT1", 8, true, 7, 71),
            ("Body_D3", 64, 64, b"DXT3", 16, true, 5, 74),
            ("body_d5", 512, 512, b"DXT5", 16, true, 8, 77),
            ("body_bc7", 128, 256, b"BC7 ", 16, true, 7, 98),
            ("sign_argb", 64, 32, &21u32.to_le_bytes(), 4, false, 6, 87),
        ];
        let made: Vec<Made> = cases.iter().map(|&(n, w, h, f, elem, block, levels, _)| (n, w, h, f, levels as u8, chain(w as usize, h as usize, elem, block, levels).concat())).collect();
        let c = convert(&ytd(&made)).unwrap();
        assert!(c.left.is_empty(), "{:?}", c.left);
        let got = back(&c.file);
        assert_eq!(got.len(), 5);
        assert!(got.windows(2).all(|p| joaat(&p[0].name) < joaat(&p[1].name)));
        for (name, w, h, _, elem, block, levels, dxgi) in cases {
            let t = got.iter().find(|t| t.name == name).unwrap();
            assert_eq!((t.width, t.height, t.format.dxgi, t.levels, t.depth, t.kind, t.tile_mode), (w as u32, h as u32, dxgi, levels as u32, 1, 1, 5), "{name}");
            assert!(texture::levels(t).unwrap() == chain(w as usize, h as usize, elem, block, levels), "{name}: its levels");
        }
        // the page map counts one block for the virtual part and has room for each physical one
        let (virt, d) = crate::modpack::sized(&c.file).unwrap();
        assert_eq!(d[0x48..0x4A], [1, map_blocks(d.len() - virt as usize) as u8]);
        assert_eq!([0x41000, 0x40000, 0xC000, 0x14000].map(map_blocks), [2, 1, 1, 2]);
    }

    /// Colours, not only bytes: a red A8R8G8B8 and a red DXT1 and DXT5 are red as vicerpf decodes them.
    #[test]
    fn a_converted_texture_keeps_its_colours() {
        let red1 = [0x00, 0xF8, 0x00, 0xF8, 0, 0, 0, 0];
        let red5 = [&[255, 255, 0, 0, 0, 0, 0, 0][..], &red1].concat();
        let c = convert(&ytd(&[("a", 8, 8, &21u32.to_le_bytes(), 1, [0, 0, 255, 255].repeat(64)), ("b", 8, 8, b"DXT1", 1, red1.repeat(4)), ("c", 8, 8, b"DXT5", 1, red5.repeat(4))])).unwrap();
        for t in back(&c.file) {
            let img = texture::pixels(&t, &texture::level0(&t).unwrap()).unwrap();
            assert!(img.px.chunks_exact(4).all(|p| p == [255, 0, 0, 255]), "{}: {:?}", t.name, &img.px[..4]);
        }
    }

    /// A whole chain carries over down to 1 x 1, and levels past the file's end are dropped and counted.
    #[test]
    fn every_level_is_kept_unless_the_file_is_cut_short() {
        let deep = chain(512, 512, 16, true, 10);
        let c = convert(&ytd(&[("deep", 512, 512, b"DXT5", 10, deep.concat())])).unwrap();
        let t = &back(&c.file)[0];
        assert_eq!((c.done[0].levels, c.done[0].had, t.levels), (10, 10, 10));
        assert!(texture::levels(t).unwrap() == deep);
        // 256 x 256 DXT1 is 0x8000 bytes: with a page of just that, the second level is past the end
        let c = convert(&ytd(&[("short", 256, 256, b"DXT1", 5, chain(256, 256, 8, true, 1).concat())])).unwrap();
        assert_eq!((c.done[0].levels, c.done[0].had), (1, 5));
    }

    /// What can't be converted is named with why, and the rest still is.
    #[test]
    fn a_texture_that_cannot_be_converted_is_named() {
        let px = || chain(16, 16, 16, true, 1).concat();
        let c = convert(&ytd(&[("good", 16, 16, b"DXT5", 1, px()), ("GOOD", 16, 16, b"DXT5", 1, px()), ("odd", 16, 16, b"ATI2", 1, px()), ("grey", 16, 16, &50u32.to_le_bytes(), 1, px())])).unwrap();
        assert_eq!(c.done.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["good"]);
        assert_eq!(c.left, [("GOOD", "another texture has its name"), ("odd", "format ATI2 is not converted yet"), ("grey", "format 50 is not converted yet")].map(|(a, b)| (a.to_string(), b.to_string())));
        let none = convert(&ytd(&[("odd", 16, 16, b"ATI2", 1, px())])).err().unwrap().to_string();
        assert!(none.contains("odd: format ATI2"), "{none}");
    }

    /// Bad files stop with a plain error and never a panic.
    #[test]
    fn a_bad_ytd_is_refused() {
        let good = ytd(&[("a", 16, 16, b"DXT5", 1, chain(16, 16, 16, true, 1).concat())]);
        let says = |d: &[u8], what: &str| {
            let e = format!("{:#}", convert(d).err().unwrap());
            assert!(e.contains(what), "{e}");
        };
        says(b"hello", "no RSC7 header");
        says(&good[..good.len() / 2], "cut short");
        let mut other = good.clone();
        other[4] = 5;
        says(&other, "version 5");
        // each byte of the inflated blocks' first part changed, one at a time
        let (v, p) = blocks(&good).unwrap();
        for i in 0..0x110 {
            let mut v = v.clone();
            v[i] ^= 0xFF;
            let mut z = flate2::write::DeflateEncoder::new(good[..16].to_vec(), flate2::Compression::fast());
            z.write_all(&[&v[..], &p].concat()).unwrap();
            let _ = convert(&z.finish().unwrap());
        }
    }

    /// The command writes the file once, and doesn't write over one.
    #[test]
    fn the_command_does_not_write_over_a_file() {
        let dir = std::env::temp_dir().join(format!("vicerpf-ytd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("car.ytd"), dir.join("mod").join("car.ztd"));
        std::fs::write(&from, ytd(&[("a", 16, 16, b"DXT5", 1, chain(16, 16, 16, true, 1).concat())])).unwrap();
        assert!(print(&from, &dir.join("car.dds"), false).is_err());
        print(&from, &to, true).unwrap();
        assert_eq!(back(&std::fs::read(&to).unwrap())[0].name, "a");
        assert!(print(&from, &to, false).unwrap_err().to_string().contains("there already"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
