//! The colours of a ped's part that a kit gives as three numbers. The base colour of such a part is no picture of it: its green is how
//! light a place is, and its red and blue say which of three colours goes there. The numbers are rows of a palette, a texture of
//! `textures.rpf/textures/graphics.rpf/graphics.ztd` that the kit names by its joaat (`ped_tint_generic_clean`, `animal_tint_vibrant`).
//! How they are mixed is read in the game's own pixel shader, `PS_TintBlend` of its effect `texblend`: docs/FORMAT.md, "Models".

use crate::texture::{self, Image, Px};
use crate::{catalog, Ctx};
use anyhow::{ensure, Context, Result};
use std::collections::HashMap;
use std::path::Path;

/// What colours a part: the joaat of its palette's name, and the row of each of its three colours.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Tint {
    pub palette: u32,
    pub rows: [u8; 3],
}

/// Rows of colours, dark to light, as light and not as stored.
pub(crate) struct Palette {
    width: usize,
    rows: Vec<Vec<[f32; 3]>>,
}

/// A stored value of 0 to 1 as light, and back.
pub(crate) fn light(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
pub(crate) fn stored(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// A picture as PNG.
pub(crate) fn png(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut enc = png::Encoder::new(&mut out, width, height);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()?.write_image_data(rgba)?;
    Ok(out)
}

impl Palette {
    pub fn new(img: &Image) -> Result<Palette> {
        ensure!(img.kind == Px::Rgba8 && img.width > 0 && img.height > 0, "a palette that is not 8-bit colour");
        let width = img.width as usize;
        Ok(Palette { width, rows: img.px.chunks_exact(width * 4).map(|r| r.chunks_exact(4).map(|p| [0, 1, 2].map(|k| light(p[k] as f32 / 255.0))).collect()).collect() })
    }

    /// The colours of a row for each green there can be, between the two nearest of its colours, which repeat past its ends.
    fn row(&self, n: u8) -> Option<Vec<[f32; 3]>> {
        let row = self.rows.get(n as usize)?;
        Some((0..256).map(|g| {
            let at = (g as f32 / 255.0 * self.width as f32 - 0.5).rem_euclid(self.width as f32);
            let (a, part) = (at as usize % self.width, at.fract());
            [0, 1, 2].map(|k| row[a][k] * (1.0 - part) + row[(a + 1) % self.width][k] * part)
        }).collect())
    }

    /// The base colour `img` in the colours of `rows`, as PNG. None when the palette has no such row.
    pub fn tinted(&self, img: &Image, rows: [u8; 3]) -> Option<Result<Vec<u8>>> {
        let rows = [self.row(rows[0])?, self.row(rows[1])?, self.row(rows[2])?];
        if img.kind != Px::Rgba8 {
            return None;
        }
        let back: Vec<u8> = (0..=4096).map(|i| (stored(i as f32 / 4096.0) * 255.0).round() as u8).collect();
        let px: Vec<u8> = img.px.chunks_exact(4).flat_map(|p| {
            let (red, green, blue) = (p[0] as f32 / 255.0, p[1] as usize, p[2] as f32 / 255.0);
            let c = [0, 1, 2].map(|k| {
                let two = rows[0][green][k] + (rows[1][green][k] - rows[0][green][k]) * red;
                back[((two + (rows[2][green][k] - two) * blue) * 4096.0).round() as usize]
            });
            [c[0], c[1], c[2], p[3]]
        }).collect();
        Some(png(img.width, img.height, &px))
    }
}

/// The palettes of the game folder `game`, by the joaat of their names.
pub(crate) fn palettes(ctx: &Ctx, game: &Path) -> Result<HashMap<u32, Palette>> {
    let (a, e) = catalog::open_top(ctx, game, "textures", &format!("textures/graphics.rpf/graphics{}", ctx.exe.platform.ext("td")))?;
    let e = e.context("the palettes' textures are an archive, not an entry")?;
    let all = texture::dictionary(ctx.exe.platform, &a.read(&ctx.exe, &e)?, e.virt as usize)?;
    all.iter().filter(|t| t.name.to_ascii_lowercase().contains("tint") && t.height == 256).map(|t| Ok((vicerpf_core::hash::joaat(&t.name), Palette::new(&texture::pixels(t, &texture::level0(t)?)?)?))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Green picks how light, red goes from the first colour to the second and blue to the third. What is see-through stays so.
    #[test]
    fn a_base_colour_takes_the_colours_of_its_rows() {
        // three rows of two colours: greys, reds, blues
        let px = [[0, 0, 0, 255], [200, 200, 200, 255], [50, 0, 0, 255], [250, 0, 0, 255], [0, 0, 50, 255], [0, 0, 250, 255]].concat();
        let palette = Palette::new(&Image { width: 2, height: 3, kind: Px::Rgba8, px }).unwrap();
        // a quarter and three quarters of the way are the middles of the two colours
        let base = [[0, 191, 0, 255], [255, 191, 0, 10], [255, 191, 255, 0], [0, 64, 255, 255], [128, 191, 0, 255]].concat();
        let img = Image { width: 5, height: 1, kind: Px::Rgba8, px: base };
        let got = texture::read_png(&palette.tinted(&img, [0, 1, 2]).unwrap().unwrap()).unwrap();
        let near = |i: usize, want: [i32; 4]| assert!(got.px[4 * i..4 * i + 4].iter().zip(want).all(|(&g, w)| (g as i32 - w).abs() <= 3), "{i}: {:?}, not {want:?}", &got.px[4 * i..4 * i + 4]);
        near(0, [200, 200, 200, 255]);
        near(1, [250, 0, 0, 10]);
        near(2, [0, 0, 250, 0]);
        near(3, [0, 0, 53, 255]);
        // half of each as light, not as stored
        near(4, [227, 147, 147, 255]);
        assert!(palette.tinted(&img, [0, 1, 3]).is_none());
    }
}
