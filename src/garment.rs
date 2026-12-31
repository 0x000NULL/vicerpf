//! The colours of a person's clothes. Most clothes have no picture of their colour: a kit names a garment of `pedgarmentpresets_v2`, which
//! says for each of its eight kinds of place (body, collar, seams and so on) a fabric, and a fabric is a colour or two, a weave and up to
//! four patterns. The game mixes them in the pixel shader of the clothes, `PS_DeferredPedTexturedNC`. Here they are mixed the same way
//! into one picture for each shader of a piece of clothing: docs/FORMAT.md, "Models".
//!
//! Not mixed in: seams, prints, dirt and wet, and the one coloured picture that 956 of the 13,070 garments have in place of their patterns.
//! A piece of clothing is as new: what says how worn it is was not found.

use crate::model::{Drawable, Geometry, Stores};
use crate::texture::{read_png, Image, Px};
use crate::{catalog, tint, Ctx};
use anyhow::{ensure, Context, Result};
use rayon::prelude::*;
use std::ops::Range;
use std::path::Path;
use vicerpf_core::hash::name64;

/// The shader's texture that says which of the eight kinds a place is, and its SpecularTex, which has the folds and the faded places.
pub(crate) const PLACES: u32 = 0x8ADB_8480;
pub(crate) const SPECULAR: u32 = 0xC6F4_6E79;
/// How many pixels a side of a picture has.
const SIDE: usize = 1024;
/// How many patterns a fabric has at most.
const PATTERNS: u8 = 4;

/// The structs read of the presets: their name and size, the lists of values in them (where, and the struct of an item) and, of a value,
/// how long it is.
const WEAVE: (u32, usize, &[(usize, u32)]) = (0x8302_1D7A, 0x38, &[(0x08, FLOAT), (0x18, PICTURE), (0x28, NUMBER)]);
const FABRIC: (u32, usize, &[(usize, u32)]) = (0x6CC4_C278, 0x50, &[(0x08, FLOAT), (0x18, COLOUR), (0x28, NUMBER), (0x38, PICTURE)]);
const GARMENT: (u32, usize, &[(usize, u32)]) = (0x756A_EF9C, 0xA8, &[(0x68, FLOAT), (0x78, COLOUR), (0x88, NUMBER), (0x98, PICTURE)]);
const FLOAT: u32 = 0x38F0_5860;
const COLOUR: u32 = 0xE9D9_9E0A;
const NUMBER: u32 = 0x4B26_25BB;
const PICTURE: u32 = 0xF1CB_6289;

/// The garments, fabrics and weaves of the game.
pub(crate) struct Presets {
    d: Vec<u8>,
    blocks: Vec<Range<usize>>,
}

/// A value a preset gives: of what, for which of several (255: all), for which kind of place (255: all), and the value's bits.
type Value = (u32, u8, u8, u64);

impl Presets {
    pub fn open(ctx: &Ctx, game: &Path) -> Result<Presets> {
        let (a, e) = catalog::open_top(ctx, game, "data", &format!("data/pedgarmentpresets_v2{}", ctx.exe.platform.ext("mt")))?;
        Presets::new(a.read(&ctx.exe, &e.context("the garments are an archive, not an entry")?)?)
    }

    fn new(d: Vec<u8>) -> Result<Presets> {
        let structs = crate::psin::PsinContainer::parse(&d)?.structs;
        for (name, size) in [WEAVE, FABRIC, GARMENT].map(|s| (s.0, s.1)).into_iter().chain([(FLOAT, 0xC), (COLOUR, 0xC), (NUMBER, 0xC), (PICTURE, 0x18)]) {
            ensure!(structs.iter().any(|s| s.name_hash == name && s.size as usize == size), "the garments are not laid out as in 1.0.2.1 (0x{name:08X})");
        }
        // the blocks' table, { u32 struct, u32 size, 8 bytes of 0xAA }, then the blocks, each from a multiple of 16
        let sizes: Vec<usize> = d[8..].chunks_exact(16).take_while(|h| h[8..] == [0xAA; 8]).map(|h| u32::from_le_bytes([h[4], h[5], h[6], h[7]]) as usize).collect();
        let mut at = 8 + 16 * sizes.len();
        let mut blocks = Vec::new();
        for n in sizes {
            at = at.next_multiple_of(16);
            ensure!(at + n <= d.len(), "the garments end before their data does");
            blocks.push(at..at + n);
            at += n;
        }
        ensure!(blocks.first().is_some_and(|b| b.len() >= 0x40), "the garments have no maps");
        Ok(Presets { d, blocks })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(self.d.get(at..at + 4)?.try_into().ok()?))
    }

    /// Where the reference at `at` points: the low 12 bits are a block's number from 1, the bits from 20 on the place in it.
    fn follow(&self, at: usize) -> Option<usize> {
        let r = u64::from_le_bytes(self.d.get(at..at + 8)?.try_into().ok()?);
        Some(self.blocks.get((r as usize & 0xFFF).checked_sub(1)?)?.start + (r >> 20) as usize)
    }

    /// Where the `size` bytes of the value of `key` are in the hash map `map` bytes into the first block: { u32 groups, u32 count, a
    /// reference to the groups }, a group being 16 bytes, over 127 for each of its places that is empty, and 16 pairs { u32 key, 0, value }.
    fn find(&self, map: usize, key: u32, size: usize) -> Option<usize> {
        let map = self.blocks[0].start + map;
        let (groups, first) = ((self.u32(map)? as usize).min(self.d.len() / 16), self.follow(map + 8)?);
        let pairs = (0..groups).flat_map(|g| (0..16).map(move |i| (first + g * (16 + 16 * (size + 8)), i)));
        pairs.filter(|&(g, i)| self.d.get(g + i).is_some_and(|&b| b < 128)).map(|(g, i)| g + 16 + i * (size + 8)).find(|&p| self.u32(p) == Some(key)).map(|p| p + 8)
    }

    /// The values of the lists of the struct at `at`: { u32 count, u32 room, a reference to the items } each.
    fn values(&self, at: usize, lists: &[(usize, u32)], out: &mut Vec<Value>) -> Option<()> {
        for &(list, kind) in lists {
            let count = self.u32(at + list)? as usize;
            if count == 0 {
                continue;
            }
            let first = self.follow(at + list + 8)?;
            // { u32 what, the value, u8 of which, u8 place }, a picture's value being 8 bytes from a multiple of 8
            let (size, value, which) = if kind == PICTURE { (0x18, 8, 0x10) } else { (0xC, 4, 8) };
            for i in self.d.get(first..first + count * size)?.chunks_exact(size) {
                let bits = i[value..which].iter().rev().fold(0, |v, &b| v << 8 | b as u64);
                out.push((u32::from_le_bytes([i[0], i[1], i[2], i[3]]), i[which], i[which + 1], bits));
            }
        }
        Some(())
    }

    /// How each of the eight kinds of place of the garment `key` looks: its weave's values, then its fabric's and then the garment's own,
    /// the last one given for something being the one that counts. None for a garment, or a kind of place, that has no fabric.
    fn garment(&self, key: u32) -> Option<[Option<Look>; 8]> {
        let at = self.find(0x30, key, GARMENT.1)?;
        let mut own = Vec::new();
        self.values(at, GARMENT.2, &mut own)?;
        Some([0, 1, 2, 3, 4, 5, 6, 7].map(|place| {
            let fabric = self.find(0x10, self.u32(at + 8 + 4 * place)?, FABRIC.1)?;
            let weave = self.u32(at + 0x28 + 4 * place).filter(|&w| w != 0).or(self.u32(fabric + 4))?;
            let mut all = Vec::new();
            if let Some(weave) = self.find(0, weave, WEAVE.1) {
                self.values(weave, WEAVE.2, &mut all)?;
            }
            self.values(fabric, FABRIC.2, &mut all)?;
            all.extend(&own);
            // each of the three can say something of one kind of place only
            all.retain(|v| v.2 == place as u8 || v.2 == 255);
            Some(Look::of(&all))
        }))
    }
}

/// A colour's shades, as light: dark, the colour itself and bright, and how much of it there is.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Shades {
    of: [[f32; 3]; 3],
    much: f32,
}

impl Shades {
    /// The game's rule for the shades of a colour (bytes red, green, blue and how much): dark is a tenth as light, bright has 0.55 of
    /// the saturation and is 0.45 on from 0.55 of how light.
    fn new(colour: u32) -> Shades {
        let [r, g, b, much] = colour.to_le_bytes();
        let c = [r, g, b].map(|v| tint::light(v as f32 / 255.0));
        let value = c.iter().fold(0.0f32, |a, &b| a.max(b));
        // each channel is value * (1 - saturation * how far it is from the strongest)
        let bright = c.map(|v| (0.55 * value + 0.45) * (1.0 - 0.55 * if value > 0.0 { 1.0 - v / value } else { 0.0 }));
        Shades { of: [c.map(|v| v * 0.1), c, bright], much: much as f32 / 255.0 }
    }

    /// The colour at a shade of 0 to 1, 0.5 being the colour itself.
    fn at(&self, shade: f32) -> [f32; 3] {
        let (a, b, part) = if shade < 0.5 { (0, 1, 2.0 * shade) } else { (1, 2, 2.0 * shade - 1.0) };
        mix(self.of[a], self.of[b], part)
    }
}

fn mix(a: [f32; 3], b: [f32; 3], part: f32) -> [f32; 3] {
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * part)
}

/// How a picture that repeats is laid on the clothes' second UV set: how often, from where, and turned by how much about the middle.
/// shortcut: which way it turns was not checked (two in five are a quarter or a half turn, where a pattern looks much the same)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Lay {
    scale: [f32; 2],
    from: [f32; 2],
    turn: f32,
}

impl Lay {
    fn at(&self, uv: [f32; 2]) -> [f32; 2] {
        let [x, y] = [0, 1].map(|k| uv[k] * self.scale[k] + self.from[k] - 0.5);
        let (sin, cos) = self.turn.sin_cos();
        [x * cos - y * sin + 0.5, x * sin + y * cos + 0.5]
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Pattern {
    picture: u64,
    lay: Lay,
    much: f32,
    inside_out: bool,
    /// Its colour on the fabric, and where that is faded.
    colours: [Shades; 2],
}

/// How a kind of place of a garment looks.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    weave: Option<u64>,
    lay: Lay,
    /// The fabric's colour, and the one where it is faded.
    colours: [Shades; 2],
    patterns: Vec<Pattern>,
    /// How much the faded places show.
    faded: f32,
    /// The folds' contrast: how much, its curve and the light it leaves as it is. Then how much lighter and darker, and what is neither.
    contrast: [f32; 3],
    lighter: [f32; 2],
}

impl Look {
    fn of(values: &[Value]) -> Look {
        let get = |what: u32, which: u8| values.iter().rev().find(|v| v.0 == what && (v.1 == which || v.1 == 255)).map(|v| v.3);
        let float = |what, which, or: f32| get(what, which).map_or(or, |v| f32::from_bits(v as u32));
        let shades = |what, which| get(what, which).map_or(Shades::default(), |v| Shades::new(v as u32));
        // of a pair of values the first is for clothes that are new, the second for worn ones
        let patterns = (0..PATTERNS).filter_map(|i| {
            Some(Pattern {
                picture: get(0xD2B5_98E5, i).filter(|&t| t != 0)?,
                lay: Lay { scale: [0, 1].map(|k| float(0x5BB2_0A63, 2 * i + k, 1.0)), from: [0, 1].map(|k| float(0xB364_3800, 2 * i + k, 0.0)), turn: float(0x3C72_FD1C, i, 0.0) },
                much: float(0x568F_D269, i, 1.0),
                inside_out: get(0x2E48_AAF6, i).unwrap_or(8) & 4 != 0,
                colours: [shades(0x587B_7F6D, i), shades(0x587B_7F6D, 4 + i)],
            })
        });
        let scale = float(0x01AE_45D3, 0, 1.0);
        Look {
            weave: get(0xC380_E141, 0).filter(|&t| t != 0),
            lay: Lay { scale: [scale; 2], from: [0, 1].map(|k| float(0x9DFE_6ABF, k, 0.0)), turn: float(0x8BBC_E09B, 0, 0.0) },
            colours: [shades(0xF574_261B, 0), shades(0xF574_261B, 2)],
            patterns: patterns.collect(),
            faded: float(0x8DFF_D2CD, 0, 0.0),
            contrast: [float(0x5864_5355, 0, 0.0), float(0xFB7F_02D8, 0, 1.0), tint::light(float(0x8D9C_4984, 0, 0.5))],
            lighter: [float(0x2830_B00C, 0, 0.0).powi(2), float(0x7D57_8005, 0, 0.5)],
        }
    }

    /// The colour, as light, where the weave has the shade `shade`, the patterns are `on` and the SpecularTex is `folds`, all of 0 to 1.
    fn colour(&self, shade: f32, on: &[f32], folds: [f32; 3]) -> [f32; 3] {
        let layers = |k: usize| {
            let mut c = mix([shade; 3], self.colours[k].at(shade), self.colours[k].much);
            for (p, &on) in self.patterns.iter().zip(on) {
                let on = if p.inside_out { 1.0 - on } else { on };
                c = mix(c, p.colours[k].at(shade), on * p.much * p.colours[k].much);
            }
            c
        };
        let mut c = layers(0);
        let faded = folds[0] * self.faded;
        if faded > 0.0 {
            c = mix(c, layers(1), faded);
        }
        let [much, curve, same] = self.contrast;
        if much != 0.0 {
            let half = 0.5 * (2.0 * folds[1].min(1.0 - folds[1])).powf(curve);
            let t = tint::light(if folds[1] < 0.5 { half } else { 1.0 - half });
            c = mix(c, c.map(|v| if v < same { v * t / same } else { 1.0 - (1.0 - t) * (1.0 - v) / (1.0 - same) }), much);
        }
        let [much, neither] = self.lighter;
        if much != 0.0 {
            c = mix(c, c.map(|v| (v + 2.0 * (folds[2] - neither)).clamp(0.0, 1.0)), much);
        }
        c.map(|v| v.clamp(0.0, 1.0))
    }
}

/// One channel of a picture, of 0 to 1, at its size and at each half of it.
struct Channel(Vec<(usize, usize, Vec<f32>)>);

impl Channel {
    fn new(img: &Image, channel: usize) -> Channel {
        // a 16-bit picture's samples are little-endian: the high byte
        let (step, at) = match img.kind {
            Px::Rgba8 => (4, channel),
            Px::Rgba16 => (8, 2 * channel + 1),
            Px::Grey16 => (2, 1),
        };
        let mut levels = vec![(img.width as usize, img.height as usize, img.px.chunks_exact(step).map(|p| p[at] as f32 / 255.0).collect::<Vec<_>>())];
        while let Some((w, h, px)) = levels.last().filter(|l| l.0 > 1 || l.1 > 1) {
            let (hw, hh) = ((w / 2).max(1), (h / 2).max(1));
            let get = |x: usize, y: usize| px[y.min(h - 1) * w + x.min(w - 1)];
            let half = (0..hw * hh).map(|i| (2 * (i % hw), 2 * (i / hw))).map(|(x, y)| (get(x, y) + get(x + 1, y) + get(x, y + 1) + get(x + 1, y + 1)) / 4.0).collect();
            levels.push((hw, hh, half));
        }
        Channel(levels)
    }

    /// Its value at `uv`, the picture repeating, where a pixel of ours is `wide` of the picture's width: between the nearest four pixels of
    /// the size that fits.
    fn at(&self, uv: [f32; 2], wide: f32) -> f32 {
        let level = (wide * self.0[0].0 as f32).max(1.0).log2().round() as usize;
        let (w, h, px) = &self.0[level.min(self.0.len() - 1)];
        let near = |v: f32, n: usize| {
            let at = (v.rem_euclid(1.0) * n as f32 - 0.5).rem_euclid(n as f32);
            (at as usize % n, (at as usize + 1) % n, at.fract())
        };
        let ((x0, x1, x), (y0, y1, y)) = (near(uv[0], *w), near(uv[1], *h));
        let row = |r: usize| px[r * w + x0] * (1.0 - x) + px[r * w + x1] * x;
        row(y0) * (1.0 - y) + row(y1) * y
    }
}

/// For each pixel of a picture on the first UV set of `geometries`, their second one there and how much of it a pixel is wide. None where
/// there is none of them.
fn spread(geometries: &[&Geometry]) -> Vec<Option<([f32; 2], f32)>> {
    let mut out = vec![None; SIDE * SIDE];
    for g in geometries {
        let (Some(first), Some(Some(second))) = (&g.uvs, g.more_uvs.first()) else { continue };
        for t in g.indices.chunks_exact(3) {
            let at = |uvs: &[[f32; 2]]| [t[0], t[1], t[2]].map(|i| uvs.get(i as usize).copied().unwrap_or_default());
            let (a, b) = (at(first).map(|p| p.map(|v| v * SIDE as f32)), at(second));
            let area = |p: [[f32; 2]; 3]| (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
            let (big, small) = (area(a), area(b));
            let (lo, hi) = ([0, 1].map(|k| a.iter().fold(f32::MAX, |m, p| m.min(p[k])).floor()), [0, 1].map(|k| a.iter().fold(f32::MIN, |m, p| m.max(p[k])).ceil()));
            // nothing of it to see, or a triangle over many times the picture, which no clothes have
            if !(big.abs() > 1e-6) || (0..2).any(|k| !(hi[k] - lo[k] <= 4.0 * SIDE as f32)) {
                continue;
            }
            let wide = (small / big).abs().sqrt();
            for y in lo[1] as i64..hi[1] as i64 {
                for x in lo[0] as i64..hi[0] as i64 {
                    let p = [x as f32 + 0.5, y as f32 + 0.5];
                    let w = [area([p, a[1], a[2]]) / big, area([a[0], p, a[2]]) / big, area([a[0], a[1], p]) / big];
                    if w.iter().all(|&w| w >= -1e-4) {
                        let i = y.rem_euclid(SIDE as i64) as usize * SIDE + x.rem_euclid(SIDE as i64) as usize;
                        out[i] = Some(([0, 1].map(|k| w[0] * b[0][k] + w[1] * b[1][k] + w[2] * b[2][k]), wide));
                    }
                }
            }
        }
    }
    out
}

/// The pixels with nothing get the colour of one beside them that has some, a few pixels out, and further the mean colour, so that no
/// edge shows, close or from afar.
fn grow(px: &mut [[u8; 4]]) {
    let (mut sum, mut n) = ([0u64; 3], 0);
    for p in px.iter().filter(|p| p[3] != 0) {
        (0..3).for_each(|k| sum[k] += p[k] as u64);
        n += 1;
    }
    for _ in 0..6 {
        let from = px.to_vec();
        px.par_iter_mut().enumerate().filter(|(i, _)| from[*i][3] == 0).for_each(|(i, p)| {
            let (x, y) = (i % SIDE, i / SIDE);
            let beside = [(1, 0), (SIDE - 1, 0), (0, 1), (0, SIDE - 1)].map(|(dx, dy)| from[(y + dy) % SIDE * SIDE + (x + dx) % SIDE]);
            if let Some(c) = beside.iter().find(|c| c[3] != 0) {
                *p = *c;
            }
        });
    }
    let mean = sum.map(|s| (s / n.max(1)) as u8);
    px.iter_mut().filter(|p| p[3] == 0).for_each(|p| *p = [mean[0], mean[1], mean[2], 255]);
}

/// Gives the shaders of `d` whose colour is mixed (those with PLACES) their picture as the garment `key` has it, which `stores` has from
/// then on. `textures` are the PLACES and the SPECULAR of each of its shaders. Whether it could.
pub(crate) fn dress(presets: &Presets, stores: &mut Stores, d: &mut Drawable, textures: &[[Option<u64>; 2]], key: u32) -> bool {
    let mut looks = None;
    let mut done = false;
    for (shader, &[places, folds]) in textures.iter().enumerate().take(d.diffuse.len()) {
        let Some(places) = places else { continue };
        let geometries: Vec<&Geometry> = d.geometries.iter().filter(|g| g.shader == shader).collect();
        if !geometries.iter().any(|g| g.uvs.is_some() && matches!(g.more_uvs.first(), Some(Some(_)))) {
            continue;
        }
        let Some(looks) = looks.get_or_insert_with(|| presets.garment(key)) else { return false };
        let made = name64(&format!("{} shader {shader} garment {key:08x}", d.name));
        if !stores.holds(made) {
            let Some(png) = picture(stores, looks, &spread(&geometries), places, folds) else { continue };
            stores.make(made, png);
        }
        d.diffuse[shader] = Some(made);
        done = true;
    }
    done
}

/// The picture of `looks` on the places `spread` has, as PNG.
fn picture(stores: &mut Stores, looks: &[Option<Look>; 8], spread: &[Option<([f32; 2], f32)>], places: u64, folds: Option<u64>) -> Option<Vec<u8>> {
    let mut read = |h: u64| read_png(&stores.png(h)?).ok();
    let places = read(places).filter(|i| i.kind == Px::Rgba8)?;
    // the kinds of place there are, so that only their textures are read
    let kind = |i: usize| {
        let at = |v: usize, n: u32| (2 * v + 1) * n as usize / (2 * SIDE);
        let red = places.px[4 * (at(i / SIDE, places.height) * places.width as usize + at(i % SIDE, places.width))];
        (63 * red as usize / 255).min(7)
    };
    let mut there = [false; 8];
    spread.iter().enumerate().filter(|(_, s)| s.is_some()).for_each(|(i, _)| there[kind(i)] = true);
    let folds = folds.and_then(&mut read).map(|i| [0, 1, 2].map(|c| Channel::new(&i, c)));
    let mut channels = std::collections::HashMap::new();
    for look in (0..8).filter(|&k| there[k]).filter_map(|k| looks[k].as_ref()) {
        for (h, channel) in look.weave.map(|w| (w, 1)).into_iter().chain(look.patterns.iter().map(|p| (p.picture, 0))) {
            channels.entry((h, channel)).or_insert_with(|| read(h).map(|i| Channel::new(&i, channel)));
        }
    }
    let channel = |h: u64, c: usize| channels.get(&(h, c)).and_then(|c| c.as_ref());
    let back: Vec<u8> = (0..=4096).map(|i| (tint::stored(i as f32 / 4096.0) * 255.0).round() as u8).collect();
    let mut px = vec![[0u8; 4]; SIDE * SIDE];
    px.par_iter_mut().enumerate().for_each(|(i, p)| {
        let (Some((uv, wide)), Some(look)) = (spread[i], &looks[kind(i)]) else { return };
        let lay = |h: u64, c: usize, l: &Lay| channel(h, c).map(|c| c.at(l.at(uv), wide * l.scale[0].abs().max(l.scale[1].abs())));
        // a texture the stores lack: the weave's middle shade, and no pattern
        let shade = look.weave.and_then(|w| lay(w, 1, &look.lay)).unwrap_or(0.5);
        let mut on = [0.0; PATTERNS as usize];
        look.patterns.iter().zip(&mut on).for_each(|(p, on)| *on = lay(p.picture, 0, &p.lay).unwrap_or(p.inside_out as u8 as f32));
        let own = [0, 1].map(|k| (if k == 0 { i % SIDE } else { i / SIDE }) as f32 / SIDE as f32 + 0.5 / SIDE as f32);
        let folds = folds.as_ref().map_or([0.0, 0.5, look.lighter[1]], |f| [0, 1, 2].map(|c| f[c].at(own, 1.0 / SIDE as f32)));
        let c = look.colour(shade, &on, folds).map(|v| back[(v * 4096.0).round() as usize]);
        *p = [c[0], c[1], c[2], 255];
    });
    if !px.iter().any(|p| p[3] != 0) {
        return None;
    }
    grow(&mut px);
    tint::png(SIDE as u32, SIDE as u32, px.as_flattened()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reference to `at` bytes into the block `n`, from 1.
    fn to(n: u64, at: u64) -> [u8; 8] {
        (n | at << 20).to_le_bytes()
    }
    /// A list of `count` items there.
    fn list(count: u32, n: u64, at: u64) -> Vec<u8> {
        [&count.to_le_bytes()[..], &count.to_le_bytes(), &if count == 0 { [0; 8] } else { to(n, at) }].concat()
    }
    /// A group of a hash map with `pairs` in its last places, the others being empty.
    fn group(size: usize, pairs: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let empty = 16 - pairs.len();
        let mut out: Vec<u8> = (0..16).map(|i| if i < empty { 0x80 } else { 5 }).collect();
        out.resize(16 + empty * (size + 8), 0);
        for (key, value) in pairs {
            assert_eq!(value.len(), size);
            out.extend((*key as u64).to_le_bytes());
            out.extend(value);
        }
        out
    }
    fn four(what: u32, value: u32, which: u8, place: u8) -> Vec<u8> {
        [&what.to_le_bytes()[..], &value.to_le_bytes(), &[which, place, 0, 0]].concat()
    }
    fn picture_of(what: u32, value: u64, which: u8) -> Vec<u8> {
        [&(what as u64).to_le_bytes()[..], &value.to_le_bytes(), &[which, 255, 0, 0, 0, 0, 0, 0]].concat()
    }

    const RED: u32 = 0xFF00_00FF;
    const BLUE: u32 = 0xFFFF_0000;
    const GREEN: u32 = 0xFF00_FF00;

    /// One garment (77) of one fabric (8) but for its third kind of place, which has none. The fabric is red, blue where it is faded, with
    /// a pattern, and green on the fourth kind of place; the garment makes it white on its second.
    fn presets() -> Vec<u8> {
        let map = |n: u64| [&1u32.to_le_bytes()[..], &1u32.to_le_bytes(), &to(n, 0)].concat();
        let root = [map(2), map(3), vec![0; 16], map(4)].concat();
        let weave = [vec![0; 8], list(1, 5, 0), list(1, 7, 0), list(0, 0, 0)].concat();
        let fabric = [&[0; 4][..], &6u32.to_le_bytes(), &list(3, 5, 12), &list(4, 6, 0), &list(0, 0, 0), &list(1, 7, 24), &[0; 8]].concat();
        let mut garment = [0u32, 0, 8, 8, 9, 8, 8, 8, 8, 8].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
        garment.resize(0x68, 0);
        garment.extend([list(0, 0, 0), list(1, 6, 48), list(0, 0, 0), list(0, 0, 0)].concat());
        let f = |what, v: f32, which| four(what, v.to_bits(), which, 255);
        // the weave says how often it repeats, and the fabric something else, which counts
        let floats = [f(0x01AE_45D3, 3.0, 255), f(0x01AE_45D3, 20.0, 255), f(0x8DFF_D2CD, 0.5, 0), f(0x8DFF_D2CD, 0.9, 1)].concat();
        let colours = [four(0xF574_261B, RED, 0, 255), four(0xF574_261B, BLUE, 2, 255), four(0x587B_7F6D, BLUE, 0, 255), four(0xF574_261B, GREEN, 0, 3), four(0xF574_261B, u32::MAX, 0, 1)].concat();
        let pictures = [picture_of(0xC380_E141, 101, 255), picture_of(0xD2B5_98E5, 102, 0)].concat();
        let blocks = [(1, root), (2, group(WEAVE.1, &[(6, weave)])), (3, group(FABRIC.1, &[(8, fabric)])), (4, group(GARMENT.1, &[(5, vec![0; GARMENT.1]), (77, garment)])), (FLOAT, floats), (COLOUR, colours), (PICTURE, pictures)];
        let structs: Vec<_> = [WEAVE, FABRIC, GARMENT].iter().map(|s| (s.0, s.1 as u32)).chain([(FLOAT, 0xC), (COLOUR, 0xC), (NUMBER, 0xC), (PICTURE, 0x18)]).map(|(n, s)| (n, s, &[][..])).collect();
        crate::pso::tests::psin(&blocks, &structs, 1)
    }

    /// A garment's fabrics are found, and what it says itself of a kind of place counts over its fabric's, which counts over its weave's.
    #[test]
    fn a_garment_is_its_fabrics_with_its_own_values() {
        let p = Presets::new(presets()).unwrap();
        let looks = p.garment(77).unwrap();
        let look = looks[0].as_ref().unwrap();
        assert_eq!((look.weave, look.lay.scale, look.faded), (Some(101), [20.0; 2], 0.5));
        assert_eq!(look.colours, [Shades::new(RED), Shades::new(BLUE)]);
        assert_eq!(look.patterns.len(), 1);
        assert_eq!((look.patterns[0].picture, look.patterns[0].much, look.patterns[0].colours), (102, 1.0, [Shades::new(BLUE), Shades::default()]));
        assert_eq!(looks[1].as_ref().unwrap().colours, [Shades::new(u32::MAX), Shades::new(BLUE)]);
        assert_eq!(looks[3].as_ref().unwrap().colours, [Shades::new(GREEN), Shades::new(BLUE)]);
        assert!(looks[2].is_none() && looks[7].is_some());
        assert!(p.garment(78).is_none());
        // cut short, or laid out another way, it is refused or has nothing, and nothing panics
        let whole = presets();
        assert!(Presets::new(whole[..200].to_vec()).is_err());
        let mut other = whole.clone();
        let at = other.windows(4).rposition(|w| w == (GARMENT.1 as u32).to_le_bytes()).unwrap();
        other[at] = 0xB0;
        assert!(Presets::new(other).err().unwrap().to_string().contains("756AEF9C"));
        let mut far = whole;
        let ours = far.windows(8).position(|w| w == to(4, 0)).unwrap();
        far[ours..ours + 8].copy_from_slice(&to(4, 1 << 40));
        assert!(Presets::new(far).unwrap().garment(77).is_none());
    }

    /// A colour is itself at the middle shade, a tenth of its light at the darkest, and pale at the brightest.
    #[test]
    fn a_colour_has_shades() {
        let red = Shades::new(RED);
        let near = |a: [f32; 3], b: [f32; 3]| assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4), "{a:?}, not {b:?}");
        near(red.at(0.0), [0.1, 0.0, 0.0]);
        near(red.at(0.5), [1.0, 0.0, 0.0]);
        near(red.at(0.75), [1.0, 0.225, 0.225]);
        near(red.at(1.0), [1.0, 0.45, 0.45]);
        near(Shades::new(0xFF00_0000).at(1.0), [0.45; 3]);
        // no colour: the weave as it is
        let none = Look::of(&[]);
        near(none.colour(0.3, &[], [0.0, 0.5, 0.5]), [0.3; 3]);
        // a pattern takes the place of the colour where it is, and one inside out where it is not
        let values = |flags: u64| vec![(0xF574_261B, 0, 255, RED as u64), (0xD2B5_98E5, 0, 255, 9), (0x587B_7F6D, 0, 255, BLUE as u64), (0x2E48_AAF6, 0, 255, flags)];
        near(Look::of(&values(8)).colour(0.5, &[1.0], [0.0; 3]), [0.0, 0.0, 1.0]);
        near(Look::of(&values(12)).colour(0.5, &[1.0], [0.0; 3]), [1.0, 0.0, 0.0]);
        // the faded colour shows where the SpecularTex is red, as much as the fabric says
        let faded = Look::of(&[(0xF574_261B, 0, 255, RED as u64), (0xF574_261B, 2, 255, BLUE as u64), (0x8DFF_D2CD, 0, 255, 0.5f32.to_bits() as u64)]);
        near(faded.colour(0.5, &[], [1.0, 0.0, 0.0]), [0.5, 0.0, 0.5]);
        near(faded.colour(0.5, &[], [0.0, 0.0, 0.0]), [1.0, 0.0, 0.0]);
        // the folds' green darkens below the middle and lightens above it
        let folds = Look::of(&[(0x5864_5355, 0, 255, 1.0f32.to_bits() as u64)]);
        // 1 - (1 - t)(1 - 0.3) / (1 - 0.2140), t being 0.0331, 0.2140 and 0.6038: 0.2, 0.5 and 0.8 as light
        for (green, want) in [(0.2, 0.1389), (0.5, 0.3), (0.8, 0.6472)] {
            near(folds.colour(0.3, &[], [0.0, green, 0.5]), [want; 3]);
        }
        // and under what is neither, c t / 0.2140
        near(folds.colour(0.1, &[], [0.0, 0.2, 0.5]), [0.0155; 3]);
    }

    /// A shader whose colour is mixed gets a picture: each kind of place in its own colour. A shader that has its colour keeps it.
    #[test]
    fn a_piece_of_clothing_is_coloured() {
        let grey = |c: [u8; 3]| tint::png(4, 4, &[c[0], c[1], c[2], 255].repeat(16)).unwrap();
        let mut stores = Stores::open(Path::new("no such folder"));
        // the left half of the picture is the first kind of place and the right half the second
        let halves: Vec<u8> = (0..16).flat_map(|i| [if i % 4 < 2 { 0 } else { 5 }, 0, 0, 255]).collect();
        stores.make(1, tint::png(4, 4, &halves).unwrap());
        stores.make(2, grey([0, 128, 128]));
        stores.make(101, grey([0, 128, 0]));
        stores.make(102, grey([0, 0, 0]));
        let quad = |shader| Geometry {
            positions: vec![[0.0; 3]; 4],
            uvs: Some(vec![[0.0, 0.0], [1.0, 0.0], [0.0, 0.5], [1.0, 0.5]]),
            more_uvs: vec![Some(vec![[0.2, 0.2], [0.4, 0.2], [0.2, 0.3], [0.4, 0.3]])],
            normals: vec![],
            indices: vec![0, 1, 2, 2, 1, 3],
            shader,
            joints: vec![],
            weights: vec![],
        };
        let mut d = Drawable { geometries: vec![quad(0), quad(1)], diffuse: vec![Some(50), None], bump: vec![], bones: vec![], name: "shirt_0".into() };
        let p = Presets::new(presets()).unwrap();
        assert!(!dress(&p, &mut stores, &mut d, &[[None, None], [Some(1), Some(2)]], 78));
        assert_eq!(d.diffuse, [Some(50), None]);
        assert!(dress(&p, &mut stores, &mut d, &[[None, None], [Some(1), Some(2)]], 77));
        assert_eq!(d.diffuse[0], Some(50));
        let img = read_png(&stores.png(d.diffuse[1].unwrap()).unwrap()).unwrap();
        let at = |x: usize, y: usize| <[u8; 4]>::try_from(&img.px[4 * (y * SIDE + x)..][..4]).unwrap();
        let near = |got: [u8; 4], want: [u8; 4]| assert!(got.iter().zip(want).all(|(&g, w)| g.abs_diff(w) <= 3), "{got:?}, not {want:?}");
        // 128 is a little over the middle shade, so the red is a little pale
        near(at(100, 100), [255, 6, 6, 255]);
        near(at(900, 100), [255, 255, 255, 255]);
        // a little past its edge too, and the mean of it further
        near(at(100, SIDE / 2 + 3), [255, 6, 6, 255]);
        near(at(100, SIDE / 2 + 200), [255, 130, 130, 255]);
        // one with no second UV set has no place for a fabric
        let mut bare = Drawable { geometries: vec![Geometry { more_uvs: vec![], ..quad(0) }], diffuse: vec![None], bump: vec![], bones: vec![], name: "bare".into() };
        assert!(!dress(&p, &mut stores, &mut bare, &[[Some(1), None]], 77) && bare.diffuse == [None]);
    }

    /// A picture's channel between its pixels, and at the half of its size that fits.
    #[test]
    fn a_channel_is_read_between_its_pixels() {
        let px = [0u8, 255, 0, 255].iter().flat_map(|&v| [v, 0, 0, 255]).collect();
        let c = Channel::new(&Image { width: 4, height: 1, kind: Px::Rgba8, px }, 0);
        assert_eq!(c.0.iter().map(|l| (l.0, l.1)).collect::<Vec<_>>(), [(4, 1), (2, 1), (1, 1)]);
        assert_eq!([c.at([0.125, 0.0], 0.0), c.at([0.375, 5.0], 0.0), c.at([0.25, 0.5], 0.25), c.at([-0.125, 0.5], 0.0)], [0.0, 1.0, 0.5, 1.0]);
        assert_eq!(c.at([0.375, 0.5], 1.0), 0.5);
    }
}
