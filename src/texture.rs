//! Textures: texture dictionaries (`.ztd` resources) and RDS5 texture stores (`.ttpf`) to PNG or DDS.
//!
//! The Gfx10 mip chain and detiling below are from bcpack-rs by Ahmet Dedeler
//! (https://github.com/Ahmet-Dedeler/bcpack-rs, src/ttpf.rs, MIT OR Apache-2.0), which keeps them
//! private for formats other than BC1; here they also take 1x1 elements (uncompressed pixels).
//! BCn blocks are decoded to pixels, and BCPack stores read, by bcpack-rs itself.
//!
//! A dictionary (resource type `ztd`) is a pgDictionary in the virtual block (pointers 0x50000000 +
//! offset) of grcTexture headers whose pixels sit in the physical block (0x60000000 + offset), the
//! layout ViceViewerVI documents for the PS5 build. On Xbox every texture seen uses tile mode 5:
//! Gfx10 4 KiB tiles. The 2- and 4-byte element patterns were found from the data: of every way to
//! assign the tile's address bits to x and y, they are the ones that give smooth images (heightmaps,
//! shore-wave data), with their sizes matching the stored ones.

use anyhow::{bail, ensure, Context, Result};
use bcpack::format::Mode;
use bcpack::pixels;

/// Tile mode of every Xbox dictionary texture: 4 KiB Gfx10 tiles.
pub const TILE_4K: u8 = 5;

/// One texture of a dictionary.
pub struct Texture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub levels: u32,
    pub dxgi: u32,
    pub tile_mode: u8,
    /// The texture's stored bytes (all levels), from the physical block.
    pub data: Vec<u8>,
}

fn u16_(d: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(d.get(o..o + 2).context("texture dictionary: read past the end")?.try_into()?))
}
fn u32_(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("texture dictionary: read past the end")?.try_into()?))
}
fn u64_(d: &[u8], o: usize) -> Result<u64> {
    Ok(u64::from_le_bytes(d.get(o..o + 8).context("texture dictionary: read past the end")?.try_into()?))
}

/// The textures of a decoded `.ztd` entry whose virtual block is `virt` bytes.
pub fn dictionary(d: &[u8], virt: usize) -> Result<Vec<Texture>> {
    let v = |p: u64| -> Result<usize> {
        ensure!((0x5000_0000..0x5000_0000 + virt as u64).contains(&p), "pointer 0x{p:x} is not in the virtual block");
        Ok((p - 0x5000_0000) as usize)
    };
    let n = u16_(d, 0x38)? as usize;
    if n == 0 {
        return Ok(Vec::new());
    }
    ensure!(u16_(d, 0x28)? as usize == n, "hash and texture counts differ");
    let texs = v(u64_(d, 0x30)?)?;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let t = v(u64_(d, texs + 8 * i)?)?;
        let (width, height) = (u16_(d, t + 0x38)? as u32, u16_(d, t + 0x3A)? as u32);
        let dxgi = *d.get(t + 0x3F).context("short texture header")? as u32;
        let elems = u32_(d, t + 8)? as usize;
        let size = elems.checked_mul(element_bytes(dxgi).unwrap_or(16)).context("texture size overflow")?;
        let data = u64_(d, t + 0x18)?;
        ensure!(data >= 0x6000_0000, "texture {i}: pixels not in the physical block");
        let at = virt + (data - 0x6000_0000) as usize;
        let np = u64_(d, t + 0x30)?;
        let name = if np == 0 {
            String::new()
        } else {
            let o = v(np)? + 8;
            let end = d[o..].iter().position(|&b| b == 0).map_or(d.len(), |e| o + e);
            String::from_utf8_lossy(&d[o..end]).into_owned()
        };
        out.push(Texture {
            name: if name.is_empty() { format!("0x{:08x}", u32_(d, v(u64_(d, 0x20)?)? + 4 * i)?) } else { name },
            width,
            height,
            depth: (u16_(d, t + 0x3C)? as u32).max(1),
            levels: (d[t + 0x42] & 0x1F).max(1) as u32,
            dxgi,
            tile_mode: d[t + 0x40],
            data: d.get(at..at + size).with_context(|| format!("texture {i}: pixels past the end"))?.to_vec(),
        });
    }
    Ok(out)
}

/// Bytes of one element (a 4x4 block, or a pixel) of the formats handled.
fn element_bytes(dxgi: u32) -> Option<usize> {
    Some(match dxgi {
        70..=72 | 79..=81 => 8,                    // BC1, BC4
        73..=78 | 82..=84 | 94..=99 => 16,         // BC2, BC3, BC5, BC6H, BC7
        27..=32 | 87..=93 => 4,                     // R8G8B8A8, B8G8R8A8/X8
        53..=57 => 2,                               // R16
        _ => return None,
    })
}

fn bc(dxgi: u32) -> bool {
    matches!(dxgi, 70..=84 | 94..=99)
}

/// The 4 KiB tile's address bits (lowest first) for elements of `bytes`: the BCn ones from bcpack-rs,
/// the pixel ones found from the data (module docs).
fn pattern(bytes: usize, block: bool) -> Option<&'static str> {
    Some(match (bytes, block) {
        (16, true) => "yyxxyxyx",
        (8, true) => "xyyxxyxyx",
        (4, false) => "xxyyyxyxyx",
        (2, false) => "xxxyyyxyxyx",
        _ => return None,
    })
}

fn tile_dims(pat: &str) -> (u32, u32) {
    let xs = pat.bytes().filter(|&c| c == b'x').count() as u32;
    (1 << xs, 1 << (pat.len() as u32 - xs))
}

/// Placement of one level in the texture's bytes, in elements.
struct Place {
    w: u32,
    h: u32,
    off: u64,
    len: u64,
    pw: u32,
    ph: u32,
    ox: u32,
    oy: u32,
}

/// The Gfx10 4 KiB mip chain (bcpack-rs `mip_chain`, levels in elements of `bd` pixels square).
fn mip_chain(pat: &str, elem: u64, bd: u32, w: u32, h: u32, mips: u32) -> Option<(Vec<Place>, u64)> {
    if w == 0 || h == 0 || mips == 0 || mips > 32 {
        return None;
    }
    let (bw, bh) = tile_dims(pat);
    let tile_bytes = bw as u64 * bh as u64 * elem;
    let max_in_tail = 8;
    let px = |i: u32| ((w >> i).max(1), (h >> i).max(1));
    let el = |i: u32| (px(i).0.div_ceil(bd), px(i).1.div_ceil(bd));
    let mut tail = mips;
    if mips > 1 {
        for i in 0..mips {
            if el(i).0 <= bw / 2 && el(i).1 <= bh && mips - i <= max_in_tail {
                tail = i;
                break;
            }
        }
    }
    let (mw, mh) = (64 / elem as u32, 4); // a 256-byte micro block
    let mut levels: Vec<Option<Place>> = (0..mips).map(|_| None).collect();
    let mut pos = 0;
    if tail < mips {
        pos = tile_bytes;
        for i in tail..mips {
            let slot = max_in_tail - 1 - (i - tail);
            let at: u32 = if slot > 6 { 16 << slot } else { slot << 8 };
            let morton = at >> 8;
            let (mut mx, mut my) = (0u32, 0u32);
            for bit in 0..8 {
                my |= ((morton >> (2 * bit)) & 1) << bit;
                mx |= ((morton >> (2 * bit + 1)) & 1) << bit;
            }
            let (ox, oy) = (mx * mw, my * mh);
            if ox + el(i).0 > bw || oy + el(i).1 > bh {
                return None;
            }
            levels[i as usize] = Some(Place { w: el(i).0, h: el(i).1, off: 0, len: tile_bytes, pw: bw, ph: bh, ox, oy });
        }
    }
    for i in (0..tail).rev() {
        let (ew, eh) = el(i);
        let (nx, ny) = (ew.div_ceil(bw), eh.div_ceil(bh));
        let len = (nx as u64).checked_mul(ny as u64)?.checked_mul(tile_bytes)?;
        levels[i as usize] = Some(Place { w: ew, h: eh, off: pos, len, pw: nx * bw, ph: ny * bh, ox: 0, oy: 0 });
        pos = pos.checked_add(len)?;
    }
    Some((levels.into_iter().map(Option::unwrap).collect(), pos))
}

/// Stored level bytes -> its elements, row-major and cropped (bcpack-rs `detile`).
fn detile(data: &[u8], p: &Place, pat: &str, elem: usize) -> Vec<u8> {
    let (pw, ph) = (p.pw as usize, p.ph as usize);
    let order = bcpack::ttpf::untile_order(data.len() / elem, pw, ph, pat);
    let mut lin = vec![0u8; pw * ph * elem];
    for (i, d) in order.iter().enumerate() {
        if let Some(d) = d {
            lin[d * elem..d * elem + elem].copy_from_slice(&data[i * elem..i * elem + elem]);
        }
    }
    let (w, h, ox, oy) = (p.w as usize, p.h as usize, p.ox as usize, p.oy as usize);
    let mut out = Vec::with_capacity(w * h * elem);
    for y in oy..oy + h {
        out.extend_from_slice(&lin[(y * pw + ox) * elem..(y * pw + ox + w) * elem]);
    }
    out
}

/// Level 0 of `t`, detiled: its elements row-major. The level layout must account for exactly the
/// stored bytes, which checks the tile pattern and mip rules against the data.
pub fn level0(t: &Texture) -> Result<Vec<u8>> {
    ensure!(t.tile_mode == TILE_4K, "tile mode {} is not supported", t.tile_mode);
    ensure!(t.depth == 1, "arrays and volumes ({} slices) are not supported", t.depth);
    let elem = element_bytes(t.dxgi).with_context(|| format!("DXGI format {} is not supported", t.dxgi))?;
    let block = bc(t.dxgi);
    let pat = pattern(elem, block).with_context(|| format!("no tile pattern for DXGI format {}", t.dxgi))?;
    let (levels, total) = mip_chain(pat, elem as u64, if block { 4 } else { 1 }, t.width, t.height, t.levels)
        .context("unsupported mip layout")?;
    ensure!(total == t.data.len() as u64, "mip layout ({total} bytes) does not match the stored {} bytes", t.data.len());
    let p = &levels[0];
    Ok(detile(&t.data[p.off as usize..(p.off + p.len) as usize], p, pat, elem))
}

/// Level 0 as PNG, when its format decodes to 8-bit RGBA or 16-bit grey (not BC6H).
pub fn png(t: &Texture, lv0: &[u8]) -> Result<Vec<u8>> {
    let (w, h) = (t.width, t.height);
    let (rgba, grey16) = match t.dxgi {
        53..=57 => (None, Some(lv0.chunks_exact(2).flat_map(|p| [p[1], p[0]]).collect::<Vec<u8>>())),
        27..=32 => (Some(lv0.to_vec()), None),
        87..=93 => (Some(lv0.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], if matches!(t.dxgi, 88 | 92 | 93) { 255 } else { p[3] }]).collect()), None),
        d => {
            let (mode, signed) = pixels::mode_from_dxgi(d).with_context(|| format!("DXGI format {d} has no PNG form (written as DDS)"))?;
            let (bw, bh) = (w.div_ceil(4) as usize, h.div_ceil(4) as usize);
            (Some(pixels::blocks_to_rgba(mode, signed, lv0, bw, bh, w as usize, h as usize)?), None)
        }
    };
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        match (&rgba, &grey16) {
            (Some(_), _) => {
                enc.set_color(png::ColorType::Rgba);
                enc.set_depth(png::BitDepth::Eight);
            }
            _ => {
                enc.set_color(png::ColorType::Grayscale);
                enc.set_depth(png::BitDepth::Sixteen);
            }
        }
        let mut wr = enc.write_header()?;
        wr.write_image_data(rgba.as_ref().or(grey16.as_ref()).unwrap())?;
    }
    Ok(out)
}

/// Level 0 as a DDS file (DX10 header, the texture's own DXGI format).
pub fn dds(t: &Texture, lv0: &[u8]) -> Vec<u8> {
    let mut d = Vec::with_capacity(148 + lv0.len());
    let mut put = |v: u32| d.extend_from_slice(&v.to_le_bytes());
    put(0x2053_4444); // "DDS "
    put(124);
    put(0x1 | 0x2 | 0x4 | 0x1000 | if bc(t.dxgi) { 0x80000 } else { 0x8 }); // CAPS HEIGHT WIDTH PIXELFORMAT LINEARSIZE|PITCH
    put(t.height);
    put(t.width);
    put(if bc(t.dxgi) { lv0.len() as u32 } else { lv0.len() as u32 / t.height.max(1) });
    put(0);
    put(1);
    for _ in 0..11 {
        put(0);
    }
    put(32);
    put(0x4); // DDPF_FOURCC
    put(u32::from_le_bytes(*b"DX10"));
    for _ in 0..5 {
        put(0);
    }
    put(0x1000); // DDSCAPS_TEXTURE
    for _ in 0..4 {
        put(0);
    }
    put(t.dxgi);
    put(3); // TEXTURE2D
    put(0);
    put(1);
    put(0);
    d.extend_from_slice(lv0);
    d
}

/// Level 0 of a texture of a `.ttpf` store as PNG: BCPack and zlib chunks decoded by bcpack-rs.
pub fn store_png(store: &bcpack::ttpf::Store, tex: &bcpack::ttpf::Texture) -> Result<Vec<u8>> {
    let (window, quads) = (bcpack::bc1::Window::default_table(), bcpack::bc1::QuadTable::default_table());
    let mip = bcpack::texture_mip0(store, tex, &window, &quads)?;
    let Some((mode, signed)) = pixels::mode_from_dxgi(tex.dxgi) else { bail!("DXGI format {} is not decoded", tex.dxgi) };
    if mode == Mode::Bc6h {
        bail!("BC6H pixels are not decoded");
    }
    let rgba = pixels::blocks_to_rgba(mode, signed, &mip.blocks, mip.bw, mip.bh, mip.width as usize, mip.height as usize)?;
    Ok(bcpack::ttpf::png_rgba(&rgba, mip.width, mip.height)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 128x64 BC1 texture (32x16 blocks: one 4 KiB tile) detiles to the blocks the tile mapping put in.
    #[test]
    fn detiling_inverts_the_tile_pattern() {
        let pat = pattern(8, true).unwrap();
        let (levels, total) = mip_chain(pat, 8, 4, 128, 64, 1).unwrap();
        assert_eq!(total, 4096);
        let p = &levels[0];
        let n = (total / 8) as usize;
        let order = bcpack::ttpf::untile_order(n, p.pw as usize, p.ph as usize, pat);
        let mut tiled = vec![0u8; total as usize];
        for (i, d) in order.iter().enumerate() {
            let d = d.unwrap();
            tiled[i * 8..i * 8 + 8].copy_from_slice(&(d as u64).to_le_bytes());
        }
        let lin = detile(&tiled, p, pat, 8);
        for (k, b) in lin.chunks_exact(8).enumerate() {
            assert_eq!(u64::from_le_bytes(b.try_into().unwrap()), k as u64);
        }
    }
}
