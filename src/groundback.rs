//! A height map (`.zhdat`, `PAMH`, `MHIU`) and a surface mask (`.zmsk`) written back in place from the PNG `convert`
//! makes of one (docs/FORMAT.md, "Height map" and "Surface mask"). The file keeps its size and its rows. A pixel nobody
//! changed keeps what the file holds for it. The image has to have the size and the kind `convert` gave it: another one
//! is refused, never scaled or rounded.

use crate::{heightmap, surfacemask};
use anyhow::{bail, ensure, Context, Result};
use std::collections::HashMap;

/// Whether the entry (its name and its data) takes a PNG as a whole.
pub fn takes(platform: &vicerpf_core::platform::Platform, name: &str, d: &[u8]) -> bool {
    heightmap::is(d) || name.ends_with(&platform.ext("msk"))
}

/// The entry with the image `png` in it, and what the modder has to know about it.
pub fn apply(d: &[u8], png: &[u8]) -> Result<(Vec<u8>, Vec<String>)> {
    if heightmap::is(d) { heights(d, png) } else { mask(d, png) }
}

/// The samples of a grey PNG of `depth` bits, as they are.
fn grey(png: &[u8], what: &str, (width, height): (usize, usize), depth: png::BitDepth) -> Result<Vec<u8>> {
    let mut dec = png::Decoder::new(std::io::Cursor::new(png));
    dec.set_transformations(png::Transformations::IDENTITY);
    let mut r = dec.read_info().context("it is not a PNG that can be read")?;
    let i = r.info();
    ensure!((i.width as usize, i.height as usize) == (width, height), "the image is {} x {} pixels and the {what} has {width} x {height} cells: they have to be the same", i.width, i.height);
    if (i.color_type, i.bit_depth) != (png::ColorType::Grayscale, depth) {
        let kind = match i.color_type {
            png::ColorType::Grayscale => "grey",
            png::ColorType::Rgb => "colour",
            png::ColorType::Indexed => "palette",
            png::ColorType::GrayscaleAlpha => "grey with alpha",
            png::ColorType::Rgba => "colour with alpha",
        };
        bail!("the image is {}-bit {kind} and the {what} takes {}-bit grey: save it as that", i.bit_depth as u8, depth as u8);
    }
    let mut out = vec![0; r.output_buffer_size().context("the image is too large")?];
    r.next_frame(&mut out).context("it is not a PNG that can be read")?;
    Ok(out)
}

/// The highest heights from an 8-bit grey PNG, north at the top. The lowest height of a cell is not in the image: it
/// stays, but where the new highest is below it, it comes down to the same height.
fn heights(d: &[u8], png: &[u8]) -> Result<(Vec<u8>, Vec<String>)> {
    let old = heightmap::read(d)?;
    let (w, h) = (old.width, old.height);
    let want = grey(png, "height map", (w, h), png::BitDepth::Eight)?;
    let one = old.low.is_empty(); // `MHIU`: one height a cell, and a row's start counts from cell 0
    // the lowest heights are a second half after the highest
    let half = if one { 0 } else { (u32::from_le_bytes(d[0x28..0x2C].try_into()?) as usize - 8 * h) / 2 };
    let (mut out, mut changed, mut lowered) = (d.to_vec(), 0, 0);
    // rows can share their bytes, so each byte that is changed is remembered with the pixel that asked for it
    let mut asked: HashMap<usize, (u8, usize, usize)> = HashMap::new();
    for (py, y) in (0..h).rev().enumerate() {
        let r = &d[0x2C + 8 * y..][..8];
        let (first, n) = (u16::from_le_bytes([r[0], r[1]]) as usize, u16::from_le_bytes([r[2], r[3]]) as usize);
        let start = i32::from_le_bytes(r[4..8].try_into()?) as i64;
        for x in 0..w {
            let (v, was) = (want[py * w + x], old.high[y * w + x]);
            if !(first..first + n).contains(&x) {
                ensure!(v == was, "pixel {x}, {py} is {v}: the height map stores no height there, so it has to stay {was}");
                continue;
            }
            let at = 0x2C + 8 * h + (start + x as i64 - if one { 0 } else { first as i64 }) as usize;
            if let Some((other, ox, oy)) = asked.insert(at, (v, x, py)) {
                ensure!(other == v, "pixel {x}, {py} is {v} and pixel {ox}, {oy} is {other}: the height map holds one height for both, so they have to be the same");
            }
            if v == was {
                continue;
            }
            changed += (out[at] != v) as usize;
            out[at] = v;
            if !one && out[at + half] > v {
                out[at + half] = v;
                lowered += 1;
            }
        }
    }
    let mut notes = Vec::new();
    if lowered > 0 {
        notes.push(format!("{lowered} of the {changed} changed cells went below their lowest height, which is not in the image, so that came down to the same height"));
    }
    Ok((out, notes))
}

/// Where a mask's cell gets its value.
#[derive(Clone, Copy, PartialEq)]
enum From {
    /// Outside the runs: the one value A.
    Outside,
    /// Between a line's runs: the one value B.
    Between,
    /// Its own u16 at this place in the file.
    Stored(usize),
}

/// The first part of a mask from a 16-bit grey PNG, north at the top. A cell in a run has a value of its own, between
/// the part's A and B. The cells outside the runs are all A and the ones between them all B, so each of those two
/// groups changes only as a whole.
fn mask(d: &[u8], png: &[u8]) -> Result<(Vec<u8>, Vec<String>)> {
    let m = surfacemask::read(d)?;
    let (w, h, old) = (m.width, m.height, &m.parts[0]);
    let want: Vec<u16> = grey(png, "surface mask", (w, h), png::BitDepth::Sixteen)?.as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b)).collect();
    if want == *old {
        return Ok((d.to_vec(), Vec::new()));
    }
    let from = sources(d, w, h);
    let float = |o: usize| f32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]]);
    // the part's head is at 8: A at +0x0C and B at +0x10
    let (was_a, was_b) = (float(0x14), float(0x18));
    let place = |i: usize| (i % w, i / w);
    // the new value of a group of cells that share one, None when no cell is in it
    let group = |which: From| -> Result<Option<u16>> {
        let cells: Vec<usize> = (0..w * h).filter(|&i| from[i] == which).collect();
        let Some(&one) = cells.iter().find(|&&i| want[i] != old[i]).or(cells.first()) else { return Ok(None) };
        if let Some(&other) = cells.iter().find(|&&i| want[i] != want[one]) {
            let ((x, y), (ox, oy)) = (place(one), place(other));
            bail!("pixel {x}, {y} is {} and pixel {ox}, {oy} is {}: the surface mask holds one value, {}, for {} cells, these two among them, so all of them have to be the same", want[one], want[other], old[one], cells.len());
        }
        Ok(Some(want[one]))
    };
    let (outside, between) = (group(From::Outside)?, group(From::Between)?);
    let end = |v: Option<u16>, was: f32| v.map_or(was, |v| if surfacemask::cell(was, 0.0, 0.0) == v { was } else { v as f32 / 65535.0 });
    let (mut a, mut b) = (end(outside, was_a), end(between, was_b));
    let stored: Vec<(usize, usize)> = (0..w * h).filter_map(|i| match from[i] { From::Stored(at) => Some((i, at)), _ => None }).collect();
    let (least, most) = (stored.iter().map(|s| want[s.0]).min(), stored.iter().map(|s| want[s.0]).max());
    if let (Some(least), Some(most)) = (least, most) {
        let ends = |a: f32, b: f32| { let (a, b) = (surfacemask::cell(a, 0.0, 0.0), surfacemask::cell(b, 0.0, 0.0)); (a.min(b), a.max(b)) };
        let fits = |a: f32, b: f32| { let e = ends(a, b); e.0 <= least && most <= e.1 };
        if !fits(a, b) {
            // an end no cell shows can move as far as the values need
            let far = |fixed: f32| if surfacemask::cell(fixed, 0.0, 0.0) <= least { most } else { least } as f32 / 65535.0;
            match (outside, between) {
                (None, None) => (a, b) = (least as f32 / 65535.0, most as f32 / 65535.0),
                (_, None) => b = far(a),
                (None, _) => a = far(b),
                _ => {}
            }
        }
        if !fits(a, b) {
            let (low, high) = ends(a, b);
            let (i, _) = stored.iter().find(|s| !(low..=high).contains(&want[s.0])).context("no value is out of range")?;
            let (x, y) = place(*i);
            bail!("pixel {x}, {y} is {}: this surface mask can hold only values from {low} to {high}", want[*i]);
        }
    } else if between.is_none() && was_a.to_bits() == was_b.to_bits() {
        b = a; // one value all over: the game's masks have both the same then
    }
    let same = (a.to_bits(), b.to_bits()) == (was_a.to_bits(), was_b.to_bits());
    let mut out = d.to_vec();
    if !same {
        out[0x14..0x18].copy_from_slice(&a.to_le_bytes());
        out[0x18..0x1C].copy_from_slice(&b.to_le_bytes());
        out[8] = out[8] & !2 | ((a > b) as u8) << 1;
    }
    for (i, at) in stored {
        if same && want[i] == old[i] {
            continue;
        }
        let near = if a == b { 0.0 } else { (want[i] as f32 / 65535.0 - a) / (b - a) * 65535.0 };
        let q = (-2..=2).map(|k| (near.round() as i32 + k).clamp(0, 65535) as u16).find(|&q| surfacemask::cell(a, b, q as f32 / 65535.0) == want[i]);
        let q = q.with_context(|| format!("pixel {}, {} is {}: no stored value gives that", place(i).0, place(i).1, want[i]))?;
        out[at..at + 2].copy_from_slice(&q.to_le_bytes());
    }
    ensure!(surfacemask::read(&out)?.parts[0] == want, "the written surface mask does not read back as the image");
    let known = 0x2FE; // bits 1 to 7 and 9
    let odd = (0..w * h).filter(|&i| want[i] != old[i] && want[i] & !known != 0).count();
    let notes = if odd > 0 { vec![format!("{odd} of the changed cells have a bit that no surface mask of the game uses: those use 1 to 7 and 9")] } else { Vec::new() };
    Ok((out, notes))
}

/// Where each cell of the first part has its value. The mask has been read, so its runs are inside the grid.
fn sources(d: &[u8], w: usize, h: usize) -> Vec<From> {
    let u16_ = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]) as usize;
    let columns = d[8] & 1 != 0;
    let (first, end) = (u16_(0x10), u16_(0x12));
    let values = 0x20 + 16 * (end - first);
    let mut from = vec![From::Outside; w * h];
    for line in first..end {
        let r = 0x20 + 16 * (line - first);
        let mut put = |i: usize, v: From| from[if columns { i * w + line } else { line * w + i }] = v;
        for r in [r, r + 8] {
            let base = i32::from_le_bytes([d[r + 4], d[r + 5], d[r + 6], d[r + 7]]) as i64;
            (u16_(r)..u16_(r + 2)).for_each(|i| put(i, From::Stored(values + 2 * (i as i64 + base) as usize)));
        }
        if u16_(r + 10) > 0 {
            (u16_(r + 2)..u16_(r + 8)).for_each(|i| put(i, From::Between));
        }
    }
    from
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    use surfacemask::tests::made_up;

    fn image(w: usize, h: usize, color: png::ColorType, depth: png::BitDepth, samples: &[u8]) -> Vec<u8> {
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, w as u32, h as u32);
        e.set_color(color);
        e.set_depth(depth);
        if color == png::ColorType::Indexed {
            e.set_palette(vec![0; 768]);
        }
        e.write_header().unwrap().write_image_data(samples).unwrap();
        out
    }

    fn grey8(w: usize, h: usize, v: &[u8]) -> Vec<u8> {
        image(w, h, png::ColorType::Grayscale, png::BitDepth::Eight, v)
    }

    fn grey16(w: usize, h: usize, v: &[u16]) -> Vec<u8> {
        image(w, h, png::ColorType::Grayscale, png::BitDepth::Sixteen, &v.iter().flat_map(|v| v.to_be_bytes()).collect::<Vec<_>>())
    }

    fn error(r: Result<(Vec<u8>, Vec<String>)>) -> String {
        format!("{:#}", r.unwrap_err())
    }

    /// 2 x 2 cells, the second row from its second cell, highest 255 10 20 and lowest 0 5 15.
    fn tile() -> Vec<u8> {
        let mut d = b"PAMH\x01xxx\x01\0\0\0".to_vec();
        d.extend([2u16, 2].iter().flat_map(|v| v.to_le_bytes()));
        d.extend([0f32, 0.0, -100.0, 16.0, 16.0, 155.0].iter().flat_map(|v| v.to_le_bytes()));
        d.extend((16 + 6u32).to_le_bytes());
        d.extend([0u8, 0, 2, 0, 0, 0, 0, 0, 1, 0, 1, 0, 2, 0, 0, 0]);
        d.extend([255u8, 10, 20, 0, 5, 15]);
        d
    }

    #[test]
    fn a_height_map_takes_its_image() {
        let d = tile();
        assert_eq!(apply(&d, &heightmap::png(&heightmap::read(&d).unwrap()).unwrap()).unwrap(), (d.clone(), vec![]));
        // north at the top: the first row of the image is the second of the file
        let (out, notes) = apply(&d, &grey8(2, 2, &[0, 21, 200, 10])).unwrap();
        assert_eq!((out.len(), &out[..0x3C], &out[0x3C..], notes.len()), (d.len(), &d[..0x3C], &[200u8, 10, 21, 0, 5, 15][..], 0));
        // the lowest height goes along when the highest comes under it
        let (out, notes) = apply(&d, &grey8(2, 2, &[0, 20, 255, 3])).unwrap();
        assert_eq!(&out[0x3C..], &[255, 3, 20, 0, 3, 15]);
        assert!(notes[0].starts_with("1 of the 1 changed cells went below"), "{notes:?}");
        assert_eq!(error(apply(&d, &grey8(2, 2, &[7, 20, 255, 10]))), "pixel 0, 0 is 7: the height map stores no height there, so it has to stay 0");
    }

    /// A cell whose highest is below its lowest, as 62 of the game's are, stays so while its pixel does.
    #[test]
    fn a_cell_nobody_changed_keeps_its_bytes() {
        let mut d = tile();
        *d.last_mut().unwrap() = 90;
        let (out, _) = apply(&d, &grey8(2, 2, &[0, 20, 100, 10])).unwrap();
        assert_eq!(&out[0x3C..], &[100, 10, 20, 0, 5, 90]);
    }

    /// The pause map's kind: one height a cell, and a row's start counts from cell 0.
    #[test]
    fn a_map_with_one_height_a_cell_takes_its_image() {
        let map = |third: i32| {
            let mut d = b"MHIU".to_vec();
            d.extend([1u16, 3, 3, 0].iter().flat_map(|v| v.to_le_bytes()));
            d.extend([0f32, 0.0, 0.0, 3.0, 3.0, 255.0].iter().flat_map(|v| v.to_le_bytes()));
            d.extend((24 + 5u32).to_le_bytes());
            d.extend([9, 9, 9, 9]);
            for (first, n, start) in [(1u16, 2u16, -1i32), (0, 0, 0), (0, 3, third)] {
                d.extend([first.to_le_bytes(), n.to_le_bytes()].concat());
                d.extend(start.to_le_bytes());
            }
            d.extend([10, 20, 30, 40, 50]);
            d
        };
        let d = map(2);
        assert_eq!(apply(&d, &heightmap::png(&heightmap::read(&d).unwrap()).unwrap()).unwrap().0, d);
        let (out, notes) = apply(&d, &grey8(3, 3, &[30, 41, 50, 0, 0, 0, 0, 10, 1])).unwrap();
        assert_eq!((&out[..d.len() - 5], &out[d.len() - 5..], notes.len()), (&d[..d.len() - 5], &[10u8, 1, 30, 41, 50][..], 0));
        // rows that share their bytes: the third row's first cell is the first row's last
        let d = map(1);
        assert_eq!(apply(&d, &grey8(3, 3, &[7, 30, 40, 0, 0, 0, 0, 10, 7])).unwrap().0[d.len() - 5..], [10, 7, 30, 40, 50]);
        let err = error(apply(&d, &grey8(3, 3, &[7, 30, 40, 0, 0, 0, 0, 10, 20])));
        assert_eq!(err, "pixel 2, 2 is 20 and pixel 0, 0 is 7: the height map holds one height for both, so they have to be the same");
    }

    #[test]
    fn another_kind_of_image_is_refused() {
        use png::{BitDepth::*, ColorType::*};
        let (d, m) = (tile(), made_up(false, 0, &[], 0, 0, &[]));
        for (d, png, want) in [
            (&d, grey8(3, 2, &[0; 6]), "the image is 3 x 2 pixels and the height map has 2 x 2 cells: they have to be the same"),
            (&d, grey16(2, 2, &[0; 4]), "the image is 16-bit grey and the height map takes 8-bit grey: save it as that"),
            (&d, image(2, 2, Rgb, Eight, &[0; 12]), "the image is 8-bit colour and the height map takes 8-bit grey: save it as that"),
            (&d, image(2, 2, Indexed, Eight, &[0; 4]), "the image is 8-bit palette and the height map takes 8-bit grey: save it as that"),
            (&d, image(2, 2, GrayscaleAlpha, Eight, &[0; 8]), "the image is 8-bit grey with alpha and the height map takes 8-bit grey: save it as that"),
            (&m, grey16(3, 4, &[0; 12]), "the image is 3 x 4 pixels and the surface mask has 4 x 3 cells: they have to be the same"),
            (&m, grey8(4, 3, &[0; 12]), "the image is 8-bit grey and the surface mask takes 16-bit grey: save it as that"),
            (&m, image(4, 3, Rgba, Sixteen, &[0; 96]), "the image is 16-bit colour with alpha and the surface mask takes 16-bit grey: save it as that"),
        ] {
            assert_eq!(error(apply(d, &png)), want);
        }
        assert!(error(apply(&d, b"GIF89a")).starts_with("it is not a PNG that can be read"));
    }

    /// 4 x 3 cells: the second row is 8 40 40 32, the others 0. The 40s are one value.
    fn runs(columns: bool) -> Vec<u8> {
        let part = |v: u32| (v * 65535 / 40) as u16;
        if columns {
            made_up(true, 1, &[[(0, 1, 0), (2, 3, -1)]], 0, 40, &[part(8), part(32)])
        } else {
            made_up(false, 1, &[[(0, 1, 0), (3, 4, -2)], [(0, 0, 0), (0, 0, 0)]], 0, 40, &[part(8), part(32)])
        }
    }

    #[test]
    fn a_surface_mask_takes_its_image() {
        let d = runs(false);
        let grid = |r: [u16; 4], other: u16| [[other; 4], r, [other; 4]].concat();
        let put = |r: [u16; 4], other: u16| apply(&d, &grey16(4, 3, &grid(r, other)));
        assert_eq!(put([8, 40, 40, 32], 0).unwrap(), (d.clone(), vec![]));
        // a cell with its own value: two bytes of the file, and the other value keeps its own
        let (out, notes) = put([8, 40, 40, 4], 0).unwrap();
        assert_eq!((out.len(), &out[..d.len() - 2], notes.len()), (d.len(), &d[..d.len() - 2], 0));
        assert_eq!(surfacemask::read(&out).unwrap().parts, [grid([8, 40, 40, 4], 0)]);
        // the cells between the runs and the ones outside them change as a whole, and the others stay what they are
        for (r, other) in [([8, 64, 64, 32], 0), ([8, 40, 40, 32], 2), ([64, 32, 32, 40], 128), ([4, 4, 4, 4], 4)] {
            let (out, _) = put(r, other).unwrap();
            assert_eq!((out.len(), surfacemask::read(&out).unwrap().parts), (d.len(), vec![grid(r, other)]));
            assert_eq!(out[8] & 2 != 0, other > r[1], "bit 1 says A is the larger");
        }
        assert_eq!(error(put([8, 40, 2, 32], 0)), "pixel 2, 1 is 2 and pixel 1, 1 is 40: the surface mask holds one value, 40, for 2 cells, these two among them, so all of them have to be the same");
        assert_eq!(error(put([8, 40, 40, 64], 0)), "pixel 3, 1 is 64: this surface mask can hold only values from 0 to 40");
        let mut one = grid([8, 40, 40, 32], 0);
        one[11] = 2;
        assert!(error(apply(&d, &grey16(4, 3, &one))).starts_with("pixel 3, 2 is 2 and pixel 0, 0 is 0: the surface mask holds one value, 0, for 8 cells"));
        let notes = put([1, 40, 40, 32], 0).unwrap().1;
        assert_eq!(notes, ["1 of the changed cells have a bit that no surface mask of the game uses: those use 1 to 7 and 9"]);
    }

    #[test]
    fn columns_one_value_and_free_ends_take_their_image() {
        let d = runs(true);
        let v = [0, 16, 0, 0, 0, 40, 0, 0, 0, 32, 0, 0];
        let out = apply(&d, &grey16(4, 3, &v)).unwrap().0;
        assert_eq!((out.len(), surfacemask::read(&out).unwrap().parts), (d.len(), vec![v.to_vec()]));
        // a mask of one value keeps both its ends the same
        let d = made_up(false, 0, &[], 0, 0, &[]);
        let out = apply(&d, &grey16(4, 3, &[32; 12])).unwrap().0;
        assert_eq!((&out[0x14..0x18], out[8]), (&out[0x18..0x1C], 0));
        assert_eq!(surfacemask::read(&out).unwrap().parts, [[32; 12]]);
        // no cell shows B here, so it moves as far as a value needs
        let d = made_up(false, 0, &[[(0, 4, 0), (0, 0, 0)]], 0, 40, &[0, 65535, 0, 0]);
        let v = [2, 40, 512, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(surfacemask::read(&apply(&d, &grey16(4, 3, &v)).unwrap().0).unwrap().parts, [v]);
    }

    /// Every whole number a cell can be is one that an end of a mask can be.
    #[test]
    fn an_end_gives_its_value() {
        assert!((0..=65535u16).all(|v| surfacemask::cell(v as f32 / 65535.0, 0.0, 0.0) == v));
    }

    /// Every height map and surface mask of the game: the image `convert` makes gives the file's own bytes, a changed
    /// one gives the image, and no byte of a cell nobody changed is another. Then the three maps of the whole world.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_height_map_and_surface_mask_goes_back() {
        let (lowered, stored, single) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
        let ground = |d: &[u8]| {
            let h = heightmap::read(d)?;
            ensure!(apply(d, &heightmap::png(&h)?)? == (d.to_vec(), vec![]), "the unchanged image gives other bytes");
            // a hill and a hole, where the map has heights
            let mut new = heightmap::Heights { high: h.high.clone(), low: vec![], ..h };
            let at = (0..new.high.len()).filter(|&i| new.high[i] > 1).step_by(97).take(20).collect::<Vec<_>>();
            for (k, &i) in at.iter().enumerate() {
                new.high[i] = if k % 2 == 0 { 250 } else { 1 };
            }
            let (out, notes) = apply(d, &heightmap::png(&new)?)?;
            let back = heightmap::read(&out)?;
            ensure!(!at.is_empty() && out.len() == d.len() && back.high == new.high, "the changed image does not come back");
            for i in 0..h.low.len() {
                let want = if h.high[i] != new.high[i] { h.low[i].min(new.high[i]) } else { h.low[i] };
                ensure!(back.low[i] == want, "the lowest height of cell {i} is {} and not {want}", back.low[i]);
            }
            lowered.fetch_add(notes.len(), Relaxed);
            Ok(())
        };
        crate::tests::every(&["hdat"], |_, d, _| ground(d));
        crate::tests::every(&["msk"], |_, d, _| {
            let m = surfacemask::read(d)?;
            ensure!(apply(d, &surfacemask::png(&m)?)? == (d.to_vec(), vec![]), "the unchanged image gives other bytes");
            let (from, mut new) = (sources(d, m.width, m.height), m.parts[0].clone());
            let own: Vec<usize> = (0..new.len()).filter(|&i| matches!(from[i], From::Stored(_))).step_by(11).collect();
            if own.is_empty() {
                // one value all over, or two: the first cell's group gets another
                (0..new.len()).filter(|&i| from[i] == from[0]).for_each(|i| new[i] = 512);
                single.fetch_add(1, Relaxed);
            } else {
                let top = *new.iter().max().context("no cell")?;
                own.iter().for_each(|&i| new[i] = top - new[i]);
                stored.fetch_add(1, Relaxed);
            }
            let out = apply(d, &surfacemask::png(&surfacemask::Mask { parts: vec![new.clone()], ..m })?)?.0;
            ensure!(out.len() == d.len() && out != d && surfacemask::read(&out)?.parts[0] == new, "the changed image does not come back");
            if !own.is_empty() {
                let other = (0..d.len()).filter(|&at| out[at] != d[at] && !own.iter().any(|&i| matches!(from[i], From::Stored(o) if o == at & !1))).count();
                ensure!(other == 0, "{other} bytes of other cells changed");
            }
            Ok(())
        });
        println!("{} tiles got a lower lowest height, {} masks with own values changed, {} without", lowered.load(Relaxed), stored.load(Relaxed), single.load(Relaxed));
        let Some((dir, ctx)) = crate::tests::game() else { return };
        for name in ["fallback_heightmap", "pause_map_heightmap", "pause_map_heightmap_everything"] {
            let (a, e) = ctx.open(&format!("{}/common.rpf/data/levels/americas/{name}.dat", dir.display())).unwrap();
            ground(&a.read(&ctx.exe, &e.expect("the file")).unwrap()).with_context(|| name.to_string()).unwrap();
        }
    }
}
