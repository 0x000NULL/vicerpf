//! Textures: texture dictionaries (`.ztd` resources) and RDS5 texture stores (`.ttpf`) to PNG or DDS.
//!
//! The detiling below and the Gfx10 mip chain (in `vicerpf_core::platform`) are from bcpack-rs by
//! Ahmet Dedeler (https://github.com/Ahmet-Dedeler/bcpack-rs, src/ttpf.rs, MIT OR Apache-2.0), which keeps them
//! private for formats other than BC1; here they also take 1x1 elements (uncompressed pixels).
//! BCn blocks are decoded to pixels, and BCPack stores read, by bcpack-rs itself.
//!
//! A dictionary (resource type `ztd`) is a pgDictionary in the virtual block (pointers 0x50000000 +
//! offset) of grcTexture headers whose pixels sit in the physical block (0x60000000 + offset), the
//! layout ViceViewerVI documents for the PS5 build. On Xbox every texture seen uses tile mode 5:
//! Gfx10 4 KiB tiles. The 2- and 4-byte element patterns were found from the data: of every way to
//! assign the tile's address bits to x and y, they are the ones that give smooth images (heightmaps,
//! shore-wave data), with their sizes matching the stored ones. The tile modes, their patterns and mip
//! chain, and the format codes are the platform's (`vicerpf_core::platform`).

use anyhow::{bail, ensure, Context, Result};
use bcpack::format::Mode;
use bcpack::pixels;
use vicerpf_core::platform::{Format, Place, Platform};

/// One texture of a dictionary.
pub struct Texture {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub levels: u32,
    /// What the format code (+0x3F) stands for on `platform`.
    pub format: Format,
    pub tile_mode: u8,
    pub platform: &'static Platform,
    /// The texture's stored bytes (all levels), from the physical block.
    pub data: Vec<u8>,
    /// Where `data` starts in the entry.
    pub at: usize,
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

/// The textures of a decoded `.ztd` entry of `platform` whose virtual block is `virt` bytes.
pub fn dictionary(platform: &'static Platform, d: &[u8], virt: usize) -> Result<Vec<Texture>> {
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
        let code = *d.get(t + 0x3F).context("short texture header")?;
        let elems = u32_(d, t + 8)? as usize;
        let size = elems.checked_mul(u16_(d, t + 0xC)? as usize & 0xFFF).context("texture size overflow")?;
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
            levels: d[t + 0x42].max(1) as u32,
            format: (platform.format)(code),
            tile_mode: d[t + 0x40],
            platform,
            data: d.get(at..at + size).with_context(|| format!("texture {i}: pixels past the end"))?.to_vec(),
            at,
        });
    }
    Ok(out)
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
    let tiling = (t.platform.tiling)(t.tile_mode).with_context(|| format!("tile mode {} is not supported", t.tile_mode))?;
    ensure!(t.depth == 1, "arrays and volumes ({} slices) are not supported", t.depth);
    let elem = t.format.bytes.with_context(|| format!("DXGI format {} is not supported", t.format.dxgi))?;
    let block = t.format.block;
    let pat = (tiling.pattern)(elem, block).with_context(|| format!("no tile pattern for DXGI format {}", t.format.dxgi))?;
    let (levels, total) = (tiling.mips)(pat, elem as u64, if block { 4 } else { 1 }, t.width, t.height, t.levels)
        .context("unsupported mip layout")?;
    ensure!(total == t.data.len() as u64, "mip layout ({total} bytes) does not match the stored {} bytes", t.data.len());
    let p = &levels[0];
    Ok(detile(&t.data[p.off as usize..(p.off + p.len) as usize], p, pat, elem))
}

//// Pixels of a level: 8-bit RGBA, or 16-bit grey (native byte order) for the R16 formats.
#[derive(PartialEq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub grey16: bool,
    pub px: Vec<u8>,
}

/// Level 0 as pixels, when its format decodes to 8-bit RGBA or 16-bit grey (not BC6H).
pub fn pixels(t: &Texture, lv0: &[u8]) -> Result<Image> {
    let (w, h) = (t.width, t.height);
    let (px, grey16) = match t.format.dxgi {
        53..=57 => (lv0.to_vec(), true),
        27..=32 => (lv0.to_vec(), false),
        87..=93 => (lv0.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], if matches!(t.format.dxgi, 88 | 92 | 93) { 255 } else { p[3] }]).collect(), false),
        d => {
            let (mode, signed) = pixels::mode_from_dxgi(d).with_context(|| format!("DXGI format {d} has no PNG form (written as DDS)"))?;
            let (bw, bh) = (w.div_ceil(4) as usize, h.div_ceil(4) as usize);
            (pixels::blocks_to_rgba(mode, signed, lv0, bw, bh, w as usize, h as usize)?, false)
        }
    };
    Ok(Image { width: w, height: h, grey16, px })
}

/// Level 0 as PNG, when its format decodes to 8-bit RGBA or 16-bit grey (not BC6H).
pub fn png(t: &Texture, lv0: &[u8]) -> Result<Vec<u8>> {
    let img = pixels(t, lv0)?;
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, img.width, img.height);
        if img.grey16 {
            enc.set_color(png::ColorType::Grayscale);
            enc.set_depth(png::BitDepth::Sixteen);
        } else {
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
        }
        let mut wr = enc.write_header()?;
        if img.grey16 {
            wr.write_image_data(&img.px.chunks_exact(2).flat_map(|p| [p[1], p[0]]).collect::<Vec<u8>>())?;
        } else {
            wr.write_image_data(&img.px)?;
        }
    }
    Ok(out)
}

/// A PNG as `Image`: 16-bit grey stays 16-bit, everything else becomes 8-bit RGBA.
pub fn read_png(bytes: &[u8]) -> Result<Image> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND);
    let mut r = dec.read_info()?;
    let mut buf = vec![0; r.output_buffer_size().context("PNG too large")?];
    let info = r.next_frame(&mut buf)?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width, info.height);
    let sixteen = info.bit_depth == png::BitDepth::Sixteen;
    if sixteen && info.color_type == png::ColorType::Grayscale {
        return Ok(Image { width: w, height: h, grey16: true, px: buf.chunks_exact(2).flat_map(|p| [p[1], p[0]]).collect() });
    }
    // samples to 8 bits (the high byte of 16-bit ones), then channels to RGBA
    let s: Vec<u8> = if sixteen { buf.chunks_exact(2).map(|p| p[0]).collect() } else { buf };
    let px = match info.color_type {
        png::ColorType::Rgba => s,
        png::ColorType::Rgb => s.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => s.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => s.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        c => bail!("PNG colour type {c:?} is not supported"),
    };
    Ok(Image { width: w, height: h, grey16: false, px })
}

/// `img` halved (box filter; an odd size repeats its last row or column).
fn half(img: &Image) -> Image {
    let (w, h) = ((img.width / 2).max(1), (img.height / 2).max(1));
    let (bpp, ch) = if img.grey16 { (2, 1) } else { (4, 4) };
    let sample = |x: u32, y: u32, c: usize| -> u32 {
        let (x, y) = (x.min(img.width - 1) as usize, y.min(img.height - 1) as usize);
        let o = (y * img.width as usize + x) * bpp;
        if img.grey16 { u16::from_le_bytes([img.px[o], img.px[o + 1]]) as u32 } else { img.px[o + c] as u32 }
    };
    let mut px = Vec::with_capacity(w as usize * h as usize * bpp);
    for y in 0..h {
        for x in 0..w {
            for c in 0..ch {
                let (sx, sy) = (2 * x, 2 * y);
                let v = (sample(sx, sy, c) + sample(sx + 1, sy, c) + sample(sx, sy + 1, c) + sample(sx + 1, sy + 1, c) + 2) / 4;
                if img.grey16 {
                    px.extend_from_slice(&(v as u16).to_le_bytes())
                } else {
                    px.push(v as u8)
                }
            }
        }
    }
    Image { width: w, height: h, grey16: img.grey16, px }
}

/// The elements (row-major) of `img` in DXGI format `dxgi`.
fn encode(dxgi: u32, img: &Image) -> Result<Vec<u8>> {
    use block_compression::{encode::compress_rgba8, BC7Settings, CompressionVariant as V};
    let rgba = || -> Result<&[u8]> {
        ensure!(!img.grey16, "a 16-bit grey image for an RGBA format");
        Ok(&img.px)
    };
    Ok(match dxgi {
        53..=57 if img.grey16 => img.px.clone(),
        53..=57 => img.px.chunks_exact(4).flat_map(|p| (p[0] as u16 * 257).to_le_bytes()).collect(),
        27..=32 => rgba()?.to_vec(),
        87..=93 => rgba()?.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect(),
        _ => {
            let variant = match dxgi {
                70..=72 => V::BC1,
                73..=75 => V::BC2,
                76..=78 => V::BC3,
                79 | 80 => V::BC4,
                82 | 83 => V::BC5,
                97..=99 => V::BC7(BC7Settings::alpha_basic()),
                d => bail!("encoding DXGI format {d} is not supported"),
            };
            // whole blocks: pad by repeating the last column and row
            let src = rgba()?;
            let (w, h) = (img.width as usize, img.height as usize);
            let (pw, ph) = (w.next_multiple_of(4), h.next_multiple_of(4));
            let mut padded = vec![0u8; pw * ph * 4];
            for y in 0..ph {
                for x in 0..pw {
                    let o = (y.min(h - 1) * w + x.min(w - 1)) * 4;
                    padded[(y * pw + x) * 4..][..4].copy_from_slice(&src[o..o + 4]);
                }
            }
            let mut out = vec![0u8; variant.blocks_byte_size(pw as u32, ph as u32)];
            compress_rgba8(variant, &padded, &mut out, pw as u32, ph as u32, pw as u32 * 4);
            out
        }
    })
}

/// Row-major elements of one level into its stored bytes (the inverse of `detile`); the padding,
/// and the other levels sharing a mip-tail tile, keep their bytes.
fn retile(stored: &mut [u8], p: &Place, pat: &str, elem: usize, elems: &[u8]) {
    let pw = p.pw as usize;
    let order = bcpack::ttpf::untile_order(stored.len() / elem, pw, p.ph as usize, pat);
    let (w, h, ox, oy) = (p.w as usize, p.h as usize, p.ox as usize, p.oy as usize);
    for (i, d) in order.iter().enumerate() {
        let Some(d) = *d else { continue };
        let (x, y) = (d % pw, d / pw);
        if (ox..ox + w).contains(&x) && (oy..oy + h).contains(&y) {
            let s = ((y - oy) * w + x - ox) * elem;
            stored[i * elem..i * elem + elem].copy_from_slice(&elems[s..s + elem]);
        }
    }
}

/// `t`'s stored bytes in `entry` replaced by `img`, every mip level made from it. Returns false (and
/// changes nothing) when `img` is already level 0's pixels, so an unedited PNG keeps the encoding.
pub fn replace(entry: &mut [u8], t: &Texture, img: &Image) -> Result<bool> {
    ensure!((img.width, img.height) == (t.width, t.height), "{}: the image is {}x{}, the texture {}x{}", t.name, img.width, img.height, t.width, t.height);
    let lv0 = level0(t)?;
    if pixels(t, &lv0).is_ok_and(|old| old == *img) {
        return Ok(false);
    }
    let (tiling, elem, block) = ((t.platform.tiling)(t.tile_mode).unwrap(), t.format.bytes.unwrap(), t.format.block);
    let pat = (tiling.pattern)(elem, block).unwrap();
    let (levels, _) = (tiling.mips)(pat, elem as u64, if block { 4 } else { 1 }, t.width, t.height, t.levels).unwrap();
    let stored = &mut entry[t.at..t.at + t.data.len()];
    let mut level = Image { width: img.width, height: img.height, grey16: img.grey16, px: img.px.clone() };
    for (i, p) in levels.iter().enumerate() {
        if i > 0 {
            level = half(&level);
        }
        let elems = encode(t.format.dxgi, &level)?;
        retile(&mut stored[p.off as usize..(p.off + p.len) as usize], p, pat, elem, &elems);
    }
    Ok(true)
}

// Level 0 as a DDS file (DX10 header, the texture's own DXGI format).
pub fn dds(t: &Texture, lv0: &[u8]) -> Vec<u8> {
    let mut d = Vec::with_capacity(148 + lv0.len());
    let mut put = |v: u32| d.extend_from_slice(&v.to_le_bytes());
    put(0x2053_4444); // "DDS "
    put(124);
    put(0x1 | 0x2 | 0x4 | 0x1000 | if t.format.block { 0x80000 } else { 0x8 }); // CAPS HEIGHT WIDTH PIXELFORMAT LINEARSIZE|PITCH
    put(t.height);
    put(t.width);
    put(if t.format.block { lv0.len() as u32 } else { lv0.len() as u32 / t.height.max(1) });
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
    put(t.format.dxgi);
    put(3); // TEXTURE2D
    put(0);
    put(1);
    put(0);
    d.extend_from_slice(lv0);
    d
}

/// The textures of a store's ETPF index (at `st.etpf_off` of `st.data`), with the level count the game
/// uses: bits 28 to 31 of a descriptor's first word plus the low 3 bits of its second (0x1451FB83B to
/// 0x1451FB84B). bcpack-rs takes bits 28 to 31 plus 1, wrong when those 3 bits are not 1, and then
/// looks for level 0 in the wrong place (a 4 x 4 texture of one level read from an empty mip tail slot
/// came out black). With the game's count every texture's levels fill its page exactly (docs/FORMAT.md).
pub fn store_textures(st: &bcpack::ttpf::Store) -> Result<Vec<bcpack::ttpf::Texture>> {
    let mut ts = st.textures()?;
    let word = |o: usize| u32::from_le_bytes(st.data[o..o + 4].try_into().unwrap());
    for t in &mut ts {
        let o = st.etpf_off as usize + 16 + 16 * t.index;
        t.mips = (word(o) >> 28) + (word(o + 4) & 7);
    }
    Ok(ts)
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
    use vicerpf_core::platform::{Tiling, XBOX_SERIES};

    fn gfx10() -> &'static Tiling {
        (XBOX_SERIES.tiling)(5).unwrap()
    }

    /// An image put into a texture with a full mip chain reads back as level 0, in a pixel format and
    /// a block one (BC7 is lossy: a flat colour, which it keeps exactly).
    #[test]
    fn replace_reads_back() {
        for (dxgi, elem, block) in [(28u32, 4usize, false), (98, 16, true)] {
            let pat = (gfx10().pattern)(elem, block).unwrap();
            // the first full chain the tail rules take
            let (w, h, levels, total) = [(256u32, 128u32), (512, 512), (256, 256), (128, 128), (64, 64)]
                .into_iter()
                .flat_map(|(w, h)| (2..=10).rev().map(move |l| (w, h, l)))
                .find_map(|(w, h, l)| Some((w, h, l, (gfx10().mips)(pat, elem as u64, if block { 4 } else { 1 }, w, h, l)?.1)))
                .unwrap();
            let t = Texture { name: "t".into(), width: w, height: h, depth: 1, levels, format: (XBOX_SERIES.format)(dxgi as u8), tile_mode: 5, platform: &XBOX_SERIES, data: vec![0; total as usize], at: 16 };
            let mut entry = vec![0u8; 16 + total as usize];
            let n = (w * h) as usize;
            let px = if block { [200u8, 40, 90, 255].repeat(n) } else { (0..n * 4).map(|i| (i * 7 % 251) as u8).collect() };
            let img = Image { width: w, height: h, grey16: false, px };
            assert!(replace(&mut entry, &t, &img).unwrap());
            let t2 = Texture { data: entry[16..].to_vec(), ..t };
            assert!(pixels(&t2, &level0(&t2).unwrap()).unwrap() == img, "DXGI {dxgi}");
            assert!(!replace(&mut entry, &t2, &img).unwrap(), "the same image again changes nothing");
        }
    }

    /// A store's level count is bits 28 to 31 of a descriptor plus the low 3 bits of its second word. A
    /// 4x4 BC1 texture of one level (1 + 0) is the white block `ffffffff 00000000` at the start of its
    /// page; with bcpack-rs's count (1 + 1) level 0 is read from an empty mip tail slot, black.
    #[test]
    fn a_store_texture_has_the_games_level_count() {
        use bcpack::ttpf::{Chunk, Store, CODEC_STORED};
        let mut data = vec![0u8; 4096];
        data[..4].copy_from_slice(&[0xff; 4]);
        // the ETPF index after the page: two descriptors, then their hashes
        data.extend_from_slice(b"ETPF\0\0\0\0\x02\0\0\0\0\0\0\0");
        let desc = |d0: u32, d1: u32| [d0, d1, 0, 0].iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<u8>>();
        data.extend(desc(3 | 3 << 14 | 1 << 28, 72 << 3 | 1 << 24)); // 4x4 BC1, tile mode 1, 1 + 0 levels
        data.extend(desc(1023 | 1023 << 14, 72 << 3 | 1 << 24 | 3)); // 1024x1024, 0 + 3 levels
        data.extend([1u64, 2].iter().flat_map(|h| h.to_le_bytes()));
        let chunk = Chunk { index: 0, file_off: 0, file_len: 4096, pad: 0, vstart: 0, vlen: 4096, codec: CODEC_STORED };
        let store = Store { data, vsize: 4096, chunks: vec![chunk], etpf_off: 4096 };
        assert_eq!(store.textures().unwrap().iter().map(|t| t.mips).collect::<Vec<_>>(), [2, 1]);
        let ts = store_textures(&store).unwrap();
        assert_eq!(ts.iter().map(|t| t.mips).collect::<Vec<_>>(), [1, 3]);
        let img = read_png(&store_png(&store, &ts[0]).unwrap()).unwrap();
        assert_eq!((img.width, img.height), (4, 4));
        assert!(img.px.chunks(4).all(|p| p == [255, 255, 255, 255]));
        let black = read_png(&store_png(&store, &store.textures().unwrap()[0]).unwrap()).unwrap();
        assert!(black.px.chunks(4).all(|p| p[..3] == [0, 0, 0]), "the old count reads the empty slot");
    }

    /// A 128x64 BC1 texture (32x16 blocks: one 4 KiB tile) detiles to the blocks the tile mapping put in.
    #[test]
    fn detiling_inverts_the_tile_pattern() {
        let pat = (gfx10().pattern)(8, true).unwrap();
        let (levels, total) = (gfx10().mips)(pat, 8, 4, 128, 64, 1).unwrap();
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

    /// A dictionary of a 64x64 R8 texture (DXGI 61, which vicerpf does not decode; 1 byte an element at
    /// +0x0C) and a 32x32 R8G8B8A8 one: both read with the stored sizes, and the second decodes.
    #[test]
    fn a_format_vicerpf_does_not_decode_keeps_its_own_size() {
        const VIRT: usize = 0x200;
        let mut d = vec![0u8; VIRT + 0x2000];
        let mut put = |o: usize, b: &[u8]| d[o..o + b.len()].copy_from_slice(b);
        let (v, p) = (|o: u64| (0x5000_0000 + o).to_le_bytes(), |o: u64| (0x6000_0000 + o).to_le_bytes());
        put(0x20, &v(0x40)); // hashes, count, texture pointers, count
        put(0x28, &2u16.to_le_bytes());
        put(0x30, &v(0x50));
        put(0x38, &2u16.to_le_bytes());
        put(0x50, &v(0x60));
        put(0x58, &v(0x100));
        for (t, side, unit, dxgi, at) in [(0x60, 64u16, 1u16, 61u8, 0u64), (0x100, 32, 4, 28, 0x1000)] {
            put(t + 8, &(side as u32 * side as u32).to_le_bytes());
            put(t + 0xC, &unit.to_le_bytes());
            put(t + 0x18, &p(at));
            put(t + 0x38, &[side.to_le_bytes(), side.to_le_bytes(), 1u16.to_le_bytes()].concat());
            put(t + 0x3F, &[dxgi, 5, 0, 1]);
        }
        let ts = dictionary(&XBOX_SERIES, &d, VIRT).unwrap();
        assert_eq!(ts.iter().map(|t| (t.data.len(), t.at)).collect::<Vec<_>>(), [(4096, VIRT), (4096, VIRT + 0x1000)]);
        assert!(level0(&ts[0]).is_err() && level0(&ts[1]).unwrap().len() == 4096);
    }

    /// Every texture of every `.ztd` of the package (VICERPF_GAME_DIR; virtual blocks only, the pixels
    /// zeros): `dictionary` reads each, with the level count of the whole byte at +0x42 and the stored
    /// size of the u32 at +0x08 times the low 12 bits of the u16 at +0x0C, as the game's texture
    /// constructor 0x140325090 does. Prints per format the u16, what the platform's format table gives,
    /// and the bits of +0x42 above the low 5, the textures where that table and +0x0C differ, and the
    /// tile modes (+0x40) found.
    #[test]
    #[ignore]
    fn the_games_level_counts_and_element_sizes_agree_with_the_ones_read() {
        let (mut n, mut seen, mut table, mut differ) = (0, std::collections::BTreeMap::<(u8, u16, Option<usize>, u8), usize>::new(), Vec::new(), Vec::new());
        let mut modes = std::collections::BTreeMap::<u8, usize>::new();
        crate::tests::virtual_blocks(&[5], |name, _, d, virt| {
            let v = |o: usize| u64_(d, o).ok().filter(|p| (0x5000_0000..0x5000_0000 + virt as u64).contains(p)).map(|p| (p - 0x5000_0000) as usize);
            let ts = match dictionary(&XBOX_SERIES, d, virt) {
                Ok(ts) => ts,
                Err(e) => {
                    differ.push(format!("{name}: {e:#}"));
                    return;
                }
            };
            for (i, tex) in ts.iter().enumerate() {
                let t = v(v(0x30).unwrap() + 8 * i).unwrap();
                let (dxgi, unit, levels) = (d[t + 0x3F], u16_(d, t + 0xC).unwrap(), d[t + 0x42]);
                n += 1;
                *modes.entry(d[t + 0x40]).or_default() += 1;
                let bytes = (XBOX_SERIES.format)(dxgi).bytes;
                *seen.entry((dxgi, unit, bytes, levels >> 5)).or_default() += 1;
                if bytes != Some(unit as usize & 0xFFF) {
                    table.push(format!("{name}: texture {i}: DXGI {dxgi}, +0x0C 0x{unit:04x}"));
                }
                if tex.levels != levels.max(1) as u32 || tex.data.len() != u32_(d, t + 8).unwrap() as usize * (unit as usize & 0xFFF) {
                    differ.push(format!("{name}: texture {i}: read {} levels, {} bytes", tex.levels, tex.data.len()));
                }
            }
        });
        let dicts: std::collections::BTreeSet<&str> = table.iter().map(|x| x.split(": ").next().unwrap()).collect();
        println!("{n} textures; {} in {} dictionaries where the DXGI table and +0x0C differ; {} read otherwise than the game reads them", table.len(), dicts.len(), differ.len());
        println!("  tile modes (+0x40): {modes:?}");
        for ((dxgi, unit, table, above), k) in &seen {
            println!("  DXGI {dxgi}: +0x0C 0x{unit:04x}, table {table:?}, +0x42 >> 5 = {above}: {k}");
        }
        for x in table.iter().take(20).chain(differ.iter().take(20)) {
            println!("  {x}");
        }
        assert!(n > 0 && differ.is_empty());
    }
}
