//! The liveries of a GTA V car as wraps for GTA VI. In GTA V a paint shader draws the livery over the paint with the second
//! coordinates, where its alpha says how much of it shows: `<name>_sign_1`, `<name>_sign_2` and so on. In GTA VI a wrap is
//! on the whole car, and its mask says where it shows. So what shows no livery on the car goes to one place of the
//! picture, the corner, which has to be clear in every livery.

use crate::texture::{self, Image, Px, Texture};
use crate::{yft, ytd};
use anyhow::{bail, ensure, Context, Result};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The width and height of a wrap's pictures, as the game's own have.
const SIDE: usize = 2048;
/// The picture in squares, to look for a clear place: this many on each side.
const CELLS: usize = 128;
const CELL: usize = SIDE / CELLS;
/// The sizes a clear place can have, in cells. The smallest is as large as the stock cars need: their wheels and lamps are
/// up to 25 pixels from the corner.
const PLACES: [usize; 4] = [32, 16, 8, 4];
/// The most liveries a car gets.
const MOST: usize = 32;
/// From this alpha on one can see a livery.
const SEEN: u8 = 8;
/// The most pixels of a livery that is read: 8192 x 8192.
const MOST_PIXELS: u32 = 1 << 26;
/// The longest a triangle can be in the picture, in parts of its size. A longer one has a place that can't be right.
const WIDEST: f64 = 2.0;
/// The most cells looked at for the triangles of a car. A real one takes a few million.
const MOST_WORK: usize = 1 << 29;

/// The formats of a wrap's two pictures: BC7 for the mask and BC1 sRGB for the colours.
const MASK: u32 = 98;
const PICTURE: u32 = 72;

/// One livery, as the two pictures of a wrap: DDS files.
pub struct Livery {
    /// its number in the mod, from 1
    pub number: usize,
    pub mask: Vec<u8>,
    pub picture: Vec<u8>,
}

/// The files the liveries can be in.
pub struct Files<'a> {
    pub yft: &'a Path,
    pub hi: Option<&'a Path>,
    /// every `.ytd` of the mod, or why the new car can't have liveries
    pub ytds: Result<&'a [PathBuf]>,
}

/// What of the mod's liveries is left out, with why.
pub type Left = Vec<(String, String)>;

/// Reads the liveries of `car` and its `_hi.yft`, and prepares the two bodies for them. A car without any stays as it is,
/// and so does one whose liveries can't be used.
pub fn read(car: &mut yft::Body, mut more: Option<&mut yft::Body>, files: Files) -> (Vec<Livery>, Left) {
    let mut left = Left::new();
    let made = make(car, more.as_deref(), files, &mut left).unwrap_or_else(|e| {
        left.push(("the liveries".into(), format!("{e:#}")));
        None
    });
    let Some((prefix, shift, made)) = made else { return (Vec::new(), left) };
    for body in std::iter::once(car).chain(more.take()) {
        body.shift = Some(shift);
        body.signs.iter_mut().filter(|s| s.as_deref().is_some_and(|s| self::prefix(s) != prefix)).for_each(|s| *s = None);
    }
    (made, left)
}

/// The name of a first livery without its number.
fn prefix(sign: &str) -> String {
    let mut s = sign.to_ascii_lowercase();
    s.pop();
    s
}

/// The number of the livery `name` with `prefix`.
fn number(name: &str, prefix: &str) -> Option<usize> {
    let name = name.to_ascii_lowercase();
    let n = name.strip_prefix(prefix)?.parse().ok().filter(|n| *n > 0)?;
    (name == format!("{prefix}{n}")).then_some(n)
}

/// The corners of the triangles of `body` that show the livery `prefix`, in the picture.
fn shown<'a>(body: &'a yft::Body, prefix: &'a str) -> impl Iterator<Item = [[f64; 2]; 3]> + 'a {
    let signed = move |p: &&yft::BodyPart| body.signs.get(p.geometry.shader).and_then(Option::as_ref).is_some_and(|s| self::prefix(s) == prefix);
    let parts = body.levels.iter().flatten().filter(signed).filter_map(|p| Some((&p.geometry.indices, p.second.as_ref()?)));
    parts.flat_map(|(indices, second)| {
        let at = |v: u32| second.get(v as usize).copied().unwrap_or_default().map(|c| if c.is_finite() { f64::from(c) } else { 0.0 });
        indices.chunks_exact(3).map(move |t| [at(t[0]), at(t[1]), at(t[2])])
    })
}

/// The textures of one dictionary that are liveries of one of `prefixes`, and the ones not read.
fn pictures(v: &[u8], p: &[u8], root: usize, prefixes: &[String]) -> Result<(Vec<Texture>, Left)> {
    ytd::some(v, p, root, |n| prefixes.iter().any(|p| number(n, p).is_some_and(|n| n <= MOST + 1)))
}

/// The liveries found so far, by prefix and number: the texture, or why it isn't read. The first one of a name counts.
type Found = BTreeMap<(String, usize), Result<Texture, String>>;

fn add(found: &mut Found, prefixes: &[String], (there, bad): (Vec<Texture>, Left)) {
    let there = there.into_iter().map(|t| (t.name.clone(), Ok(t))).chain(bad.into_iter().map(|(n, why)| (n, Err(why))));
    for (name, t) in there {
        if let Some(key) = prefixes.iter().find_map(|p| Some((p.clone(), number(&name, p)?))) {
            found.entry(key).or_insert(t);
        }
    }
}

fn make(car: &yft::Body, more: Option<&yft::Body>, files: Files, left: &mut Left) -> Result<Option<(String, [f64; 2], Vec<Livery>)>> {
    let bodies = || std::iter::once(car).chain(more);
    let mut prefixes: Vec<String> = bodies().flat_map(|b| &b.signs).flatten().map(|s| prefix(s)).collect();
    prefixes.sort();
    prefixes.dedup();
    // the one that is on most of the car comes first
    let mut by_size: Vec<(usize, String)> = prefixes.into_iter().map(|p| (bodies().map(|b| shown(b, &p).count()).sum(), p)).collect();
    by_size.retain(|p| p.0 > 0);
    by_size.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let prefixes: Vec<String> = by_size.into_iter().map(|p| p.1).collect();
    if prefixes.is_empty() {
        return Ok(None);
    }
    let ytds = files.ytds?;

    let mut found = Found::new();
    let has = |f: &Found| prefixes.iter().position(|p| f.contains_key(&(p.clone(), 1)));
    let model = files.yft.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let stem = |p: &Path| p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    // the car's own come first, then what is in the model itself. Any other can be another car's
    let own = |p: &Path| [format!("{model}+hi"), model.clone()].iter().position(|s| *s == stem(p));
    let mut mine: Vec<&PathBuf> = ytds.iter().filter(|p| own(p).is_some()).collect();
    mine.sort_by_key(|p| std::cmp::Reverse(own(p)));
    let of_ytd = |p: &Path| -> Result<_> {
        let d = crate::carbody::file(p)?;
        let (v, pixels) = ytd::blocks(&d)?;
        pictures(&v, &pixels, 0, &prefixes)
    };
    let of_yft = |p: &Path| -> Result<_> {
        let (v, pixels) = ytd::blocks(&crate::carbody::file(p)?)?;
        let inside = yft::dictionaries(&v)?;
        let (mut there, mut bad) = (Vec::new(), Left::new());
        for root in inside.body.into_iter().chain(inside.parts.into_iter().map(|p| p.1)) {
            let (t, b) = pictures(&v, &pixels, root, &prefixes)?;
            there.extend(t);
            bad.extend(b);
        }
        Ok((there, bad))
    };
    let mut unread = Vec::new();
    let mut look = |found: &mut Found, p: &Path, r: Result<(Vec<Texture>, Left)>| match r {
        Ok(t) => add(found, &prefixes, t),
        Err(e) => unread.push((p.file_name().unwrap_or_default().to_string_lossy().into_owned(), format!("{e:#}"))),
    };
    for p in mine {
        look(&mut found, p, of_ytd(p));
    }
    for p in std::iter::once(files.yft).chain(files.hi) {
        look(&mut found, p, of_yft(p));
    }
    // a tuned car often has only the first one in its own file, and the others in one for its tuning parts
    let names: Vec<&str> = prefixes.iter().map(|p| p.trim_end_matches("sign_").trim_end_matches('_')).collect();
    let related = |p: &Path| names.contains(&model.as_str()) || names.iter().chain([&model.as_str()]).any(|n| !n.is_empty() && stem(p).strip_prefix(n).is_some_and(|r| r.starts_with('_')));
    let (near, far): (Vec<_>, Vec<_>) = ytds.iter().filter(|p| own(p).is_none()).partition(|p| related(p));
    for p in near {
        look(&mut found, p, of_ytd(p));
    }
    for p in far {
        if has(&found).is_none() {
            look(&mut found, p, of_ytd(p));
        }
    }
    let Some(prefix) = has(&found).map(|i| prefixes[i].clone()) else {
        let why = if unread.is_empty() { String::new() } else { format!(" (not readable: {})", unread.iter().map(|(n, e)| format!("{n}: {e}")).collect::<Vec<_>>().join("; ")) };
        bail!("no .ytd of the mod has the picture {}1{why}", prefixes[0]);
    };

    // a file that can't be read can have more of them
    left.extend(unread.into_iter().filter(|u| u.0.to_ascii_lowercase().ends_with(".ytd")).map(|(n, e)| (format!("liveries in {n}"), format!("not readable: {e}"))));
    for p in prefixes.iter().filter(|p| **p != prefix && found.contains_key(&((*p).clone(), 1))) {
        left.push((format!("{p}1 and the others of its name"), format!("a car gets one set of liveries, and {prefix}1 is on more of it")));
    }

    let mut all = Vec::new();
    for n in 1.. {
        let Some(t) = found.remove(&(prefix.clone(), n)) else {
            let after: Vec<String> = found.keys().filter(|k| k.0 == prefix && k.1 <= MOST).map(|k| format!("{prefix}{}", k.1)).collect();
            if !after.is_empty() {
                left.push((after.join(", "), format!("there is no {prefix}{n}, and the numbers have to follow each other")));
            }
            break;
        };
        if n > MOST {
            left.push(("more liveries".into(), format!("a car gets up to {MOST}")));
            break;
        }
        match t {
            Ok(t) => all.push((n, t)),
            Err(why) => left.push((format!("{prefix}{n}"), why)),
        }
    }
    drop(found);

    // each is read twice, as all of them at once would take gigabytes
    let four = |list: &[(usize, Texture)]| -> Vec<Result<Vec<bool>>> { list.chunks(4).flat_map(|c| c.par_iter().map(|(_, t)| Ok(inked(&pixels(t)?))).collect::<Vec<_>>()).collect() };
    let mut ink = vec![false; CELLS * CELLS];
    let mut good = Vec::new();
    for ((n, t), cells) in all.iter().zip(four(&all)) {
        match cells {
            Ok(c) => {
                ink.iter_mut().zip(c).for_each(|(a, b)| *a |= b);
                good.push((*n, t));
            }
            Err(e) => left.push((format!("{prefix}{n}"), format!("{e:#}"))),
        }
    }
    if good.is_empty() {
        return Ok(None);
    }
    let used = used(bodies().flat_map(|b| shown(b, &prefix)), &ink);
    let (size, from) = clear_place(&used).context("the pictures have no clear place that is large enough for the rest of the car")?;
    let made: Vec<Result<Livery>> = good.chunks(4).flat_map(|c| c.par_iter().map(|&(number, t)| livery(number, &pixels(t)?, size, from)).collect::<Vec<_>>()).collect();
    let made = made.into_iter().collect::<Result<Vec<_>>>()?;
    Ok(Some((prefix, from.map(|c| -(c as f64) / CELLS as f64), made)))
}

fn pixels(t: &Texture) -> Result<Image> {
    ensure!(t.width.saturating_mul(t.height) <= MOST_PIXELS, "it is {} x {}, and a livery can have up to 8192 x 8192 pixels", t.width, t.height);
    let img = texture::pixels(t, &texture::level0(t)?)?;
    ensure!(img.kind == Px::Rgba8 && img.width > 0 && img.height > 0, "it is not a picture of 8 bits a color");
    Ok(img)
}

/// The cells of `img` in which something can be seen.
fn inked(img: &Image) -> Vec<bool> {
    let (w, h) = (img.width as usize, img.height as usize);
    let range = |c: usize, n: usize| c * n / CELLS..((c + 1) * n).div_ceil(CELLS);
    let mut out = vec![false; CELLS * CELLS];
    out.par_chunks_mut(CELLS).enumerate().for_each(|(y, row)| {
        for (x, cell) in row.iter_mut().enumerate() {
            *cell = range(y, h).any(|j| range(x, w).any(|i| img.px[4 * (j * w + i) + 3] >= SEEN));
        }
    });
    out
}

/// Whether the corners of a triangle can be its place in the picture. One that isn't shows no livery.
pub(crate) fn fits(t: &[[f64; 2]; 3]) -> bool {
    (0..2).all(|k| {
        let (lo, hi) = t.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[k]), b.max(p[k])));
        t.iter().all(|p| p[k].is_finite()) && hi - lo <= WIDEST && lo.abs().max(hi.abs()) < 1e6
    })
}

/// The cells of `ink` that one of the triangles shows, each given by its corners in the picture. The picture repeats.
fn used(triangles: impl Iterator<Item = [[f64; 2]; 3]>, ink: &[bool]) -> Vec<bool> {
    let mut out = vec![false; ink.len()];
    let mut work = 0;
    for t in triangles.filter(fits) {
        let t = t.map(|p| p.map(|c| c * CELLS as f64));
        let end = |k: usize, up: bool| t.iter().map(|p| p[k]).fold(t[0][k], |a, b| if up { a.max(b) } else { a.min(b) });
        let (lo, hi) = ([0, 1].map(|k| end(k, false)), [0, 1].map(|k| end(k, true)));
        let size = [0, 1].map(|k| hi[k] - lo[k]);
        if size.iter().all(|&s| s >= CELLS as f64) {
            return ink.to_vec();
        }
        // one that ends on a line between two cells touches both
        let [x, y] = [0, 1].map(|k| lo[k].ceil() as i64 - 1..=hi[k].floor() as i64);
        work += x.clone().count() * y.clone().count();
        if work > MOST_WORK {
            return ink.to_vec();
        }
        for j in y {
            for i in x.clone() {
                let at = j.rem_euclid(CELLS as i64) as usize * CELLS + i.rem_euclid(CELLS as i64) as usize;
                if ink[at] && !out[at] && touch(&t, [i as f64, j as f64]) {
                    out[at] = true;
                }
            }
        }
    }
    out
}

/// Whether a triangle and the cell at `at` have a point in common.
fn touch(t: &[[f64; 2]; 3], at: [f64; 2]) -> bool {
    let sides = [0, 1, 2].map(|k| {
        let (a, b) = (t[k], t[(k + 1) % 3]);
        [a[1] - b[1], b[0] - a[0]]
    });
    // they have none when all of one is on one side of the other, seen along one of these
    sides.iter().chain(&[[1.0, 0.0], [0.0, 1.0]]).all(|n| {
        let along = |p: [f64; 2]| p[0] * n[0] + p[1] * n[1];
        let ends = |l: &[f64]| l.iter().fold((f64::MAX, f64::MIN), |(a, b), &c| (a.min(c), b.max(c)));
        let one = ends(&t.map(along));
        let two = ends(&[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]].map(|c| along([at[0] + c[0], at[1] + c[1]])));
        one.0 <= two.1 && two.0 <= one.1
    })
}

/// A square that is clear, by its size and its middle, in cells. The corner is taken as soon as it is clear, because then
/// the pictures stay where they are.
fn clear_place(used: &[bool]) -> Option<(usize, [usize; 2])> {
    let clear = |n: usize, x: usize, y: usize| (0..n).all(|j| (0..n).all(|i| !used[(y + j) % CELLS * CELLS + (x + i) % CELLS]));
    let corner = PLACES.into_iter().find(|n| clear(*n, CELLS - n / 2, CELLS - n / 2));
    corner.map(|n| (n, [0, 0])).or_else(|| {
        PLACES.into_iter().find_map(|n| {
            let (x, y) = (0..CELLS * CELLS).map(|i| (i % CELLS, i / CELLS)).find(|&(x, y)| clear(n, x, y))?;
            Some((n, [(x + n / 2) % CELLS, (y + n / 2) % CELLS]))
        })
    })
}

/// `img` as a picture of `SIDE` x `SIDE` that starts at the cell `from`, and with nothing in the square of `size` cells
/// around its corner.
fn moved(img: &Image, size: usize, from: [usize; 2]) -> Image {
    let mut small = None;
    while let Some(half) = Some(small.as_ref().unwrap_or(img)).filter(|i: &&Image| i.width.min(i.height) as usize >= 2 * SIDE).map(|i| texture::half(i, true)) {
        small = Some(half);
    }
    let img = small.as_ref().unwrap_or(img);
    let (w, h) = (img.width as usize, img.height as usize);
    // the two pixels around a place on one axis, and the part of the second
    let two = |i: usize, from: usize, n: usize| {
        let at = ((i + from * CELL) % SIDE) as f64 * n as f64 / SIDE as f64 + 0.5 * n as f64 / SIDE as f64 - 0.5;
        let first = at.floor();
        ((first as i64).rem_euclid(n as i64) as usize, (first as i64 + 1).rem_euclid(n as i64) as usize, at - first)
    };
    let columns: Vec<_> = (0..SIDE).map(|x| two(x, from[0], w)).collect();
    let near = |i: usize| i < size / 2 * CELL || i >= SIDE - size / 2 * CELL;
    let mut px = vec![0; 4 * SIDE * SIDE];
    px.par_chunks_mut(4 * SIDE).enumerate().for_each(|(y, row)| {
        let (y0, y1, v) = two(y, from[1], h);
        for (x, out) in row.chunks_exact_mut(4).enumerate() {
            let (x0, x1, u) = columns[x];
            let four = [(x0, y0, (1.0 - u) * (1.0 - v)), (x1, y0, u * (1.0 - v)), (x0, y1, (1.0 - u) * v), (x1, y1, u * v)].map(|(x, y, part)| (&img.px[4 * (y * w + x)..][..4], part));
            let alpha: f64 = four.iter().map(|(p, part)| f64::from(p[3]) * part).sum();
            for c in 0..3 {
                // a pixel nobody can see gives no colour, but where all four are like that
                let sum: f64 = four.iter().map(|(p, part)| f64::from(p[c]) * part * if alpha > 0.0 { f64::from(p[3]) / alpha } else { 1.0 }).sum();
                out[c] = sum.round() as u8;
            }
            out[3] = if near(x) && near(y) { 0 } else { alpha.round() as u8 };
        }
    });
    Image { width: SIDE as u32, height: SIDE as u32, kind: Px::Rgba8, px }
}

/// The mask of a picture. Red is 128 where the paint shows and 255 where the picture does. Green is a second mask, which
/// none of these have. Blue is 24 in the game's own ones.
fn mask(img: &Image) -> Image {
    Image { px: img.px.chunks_exact(4).flat_map(|p| [128 + p[3] / 2, 0, 24, 255]).collect(), ..*img }
}

fn livery(number: usize, img: &Image, size: usize, from: [usize; 2]) -> Result<Livery> {
    let mut img = moved(img, size, from);
    let mask = texture::one_level(&mask(&img), MASK)?;
    img.px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    Ok(Livery { number, mask, picture: texture::one_level(&img, PICTURE)? })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Geometry;

    /// A picture of one pixel for each cell. `at` gives red, green, blue and alpha.
    fn picture(at: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        (0..CELLS * CELLS).map(|i| at(i % CELLS, i / CELLS)).flat_map(|[r, g, b, a]| [b, g, r, a]).collect()
    }

    fn part(shader: usize, second: &[[f32; 2]]) -> yft::BodyPart {
        let n = second.len();
        let geometry = Geometry { uvs: None, more_uvs: Vec::new(), normals: Vec::new(), indices: (0..n as u32).collect(), shader, joints: Vec::new(), weights: Vec::new(), positions: vec![[0.0; 3]; n] };
        yft::BodyPart { geometry, second: Some(second.to_vec()), lamps: None }
    }

    /// The whole picture on two triangles.
    const WHOLE: [[f32; 2]; 6] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

    fn car(signs: &[Option<&str>], parts: Vec<yft::BodyPart>) -> yft::Body {
        let mut car = yft::Body { bones: Vec::new(), shaders: vec!["vehicle_paint3".to_string(); signs.len()], painted: Vec::new(), signs: signs.iter().map(|s| s.map(str::to_string)).collect(), shift: None, levels: Default::default(), wheels: Vec::new() };
        car.levels[0] = parts;
        car
    }

    /// Reads the liveries of `car` with the files `ytds`: the name of each and its pictures.
    fn read_with(car: &mut yft::Body, ytds: &[(&str, &[(&str, Vec<u8>)])]) -> (Vec<Livery>, Left) {
        static TURN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let turn = TURN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vicerpf-livery-{}-{turn}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let argb = 21u32.to_le_bytes();
        let paths: Vec<PathBuf> = ytds.iter().map(|(file, pictures)| {
            let p = dir.join(file);
            let list: Vec<_> = pictures.iter().map(|(n, px)| (*n, CELLS as u16, CELLS as u16, &argb, 1, px.clone())).collect();
            // one without pictures is a file that can't be read
            std::fs::write(&p, if list.is_empty() { b"broken".to_vec() } else { ytd::tests::ytd(&list) }).unwrap();
            p
        }).collect();
        // a body that can't be read is only a file fewer to look in
        let got = read(car, None, Files { yft: &dir.join("van.yft"), hi: None, ytds: Ok(&paths) });
        std::fs::remove_dir_all(&dir).unwrap();
        got
    }

    /// The pixel in the middle of a cell of a DDS file that `livery` made.
    fn cell(dds: &[u8], dxgi: u32, x: usize, y: usize) -> [u8; 4] {
        let platform = vicerpf_core::platform::XBOX_SERIES.stores;
        let t = Texture { name: String::new(), width: SIDE as u32, height: SIDE as u32, depth: 1, kind: 1, levels: 1, format: (platform.format)(dxgi as u8), tile_mode: 0, platform, data: Vec::new(), at: 0 };
        let img = texture::pixels(&t, &dds[148..]).unwrap();
        let at = 4 * ((y * CELL + CELL / 2) * SIDE + x * CELL + CELL / 2);
        img.px[at..at + 4].try_into().unwrap()
    }

    fn near(a: [u8; 4], b: [u8; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 8)
    }

    /// Each picture is a livery, up to the first number that is not there, and those after it are named. A picture whose corner is clear stays in its place.
    #[test]
    fn every_picture_of_the_car_is_a_livery() {
        let block = |c: [u8; 4]| picture(move |x, y| if (40..80).contains(&x) && (40..80).contains(&y) { c } else { [0; 4] });
        let mut van = car(&[Some("van_sign_1"), None], vec![part(0, &WHOLE), part(1, &WHOLE)]);
        let red = block([200, 0, 0, 255]);
        let (made, left) = read_with(&mut van, &[("other.ytd", &[("van_sign_1", block([0, 0, 200, 255]))]), ("van.ytd", &[("van_sign_1", red.clone()), ("van_sign_2", block([0, 200, 0, 128])), ("van_sign_4", red.clone()), ("van_body", red)])]);
        assert_eq!(left, [("van_sign_4".to_string(), "there is no van_sign_3, and the numbers have to follow each other".to_string())]);
        assert_eq!(made.iter().map(|l| l.number).collect::<Vec<_>>(), [1, 2]);
        assert_eq!((van.shift, van.signs[0].as_deref()), (Some([0.0, 0.0]), Some("van_sign_1")));
        assert!(near(cell(&made[0].picture, PICTURE, 60, 60), [200, 0, 0]) && near(cell(&made[1].picture, PICTURE, 60, 60), [0, 200, 0]));
        // red says how much of the picture shows
        for (l, x, red) in [(0, 60, 255), (0, 0, 128), (0, 100, 128), (1, 60, 192), (1, 0, 128)] {
            assert!(near(cell(&made[l].mask, MASK, x, x), [red, 0, 24]), "{l} {x} {:?}", cell(&made[l].mask, MASK, x, x));
        }
    }

    /// A tuned car has its first livery in its own file and the others in another one. Only a file that has the car's name
    /// counts, or any when the pictures have it.
    #[test]
    fn the_other_liveries_can_be_in_another_file() {
        let block = |c: u8| picture(move |x, _| if x > 90 { [c, 0, 0, 255] } else { [0; 4] });
        let numbers = |sign: &str, file: &str| {
            let mut van = car(&[Some(&format!("{sign}1"))], vec![part(0, &WHOLE)]);
            let (one, two) = (format!("{sign}1"), format!("{sign}2"));
            let (made, left) = read_with(&mut van, &[(file, &[(&one, block(9)), (&two, block(200))]), ("van.ytd", &[(&one, block(100))])]);
            assert!(left.is_empty(), "{left:?}");
            assert!(near(cell(&made[0].picture, PICTURE, 100, 0), [100, 0, 0]), "the car's own come first");
            made.iter().map(|l| l.number).collect::<Vec<_>>()
        };
        for (sign, file) in [("van_sign_", "van_tuning.ytd"), ("van_sign_", "all_parts.ytd"), ("big_sign_", "van_tuning.ytd"), ("big_sign_", "big_tuning.ytd")] {
            assert_eq!(numbers(sign, file), [1, 2], "{sign} {file}");
        }
        for file in ["vantage.ytd", "bigger.ytd", "other.ytd"] {
            assert_eq!(numbers("big_sign_", file), [1], "{file}");
        }
    }

    /// The first livery is there, and a file that can have the others is broken: it is named. One that belongs to another
    /// car isn't opened.
    #[test]
    fn a_broken_file_of_liveries_is_named() {
        let some = picture(|x, _| if x > 90 { [200, 0, 0, 255] } else { [0; 4] });
        let mut van = car(&[Some("big_sign_1")], vec![part(0, &WHOLE)]);
        let (made, left) = read_with(&mut van, &[("van.ytd", &[("big_sign_1", some)]), ("van_tuning.ytd", &[]), ("other.ytd", &[])]);
        assert_eq!(made.len(), 1);
        assert!(left.len() == 1 && left[0].0 == "liveries in van_tuning.ytd" && left[0].1.starts_with("not readable: "), "{left:?}");
    }

    /// A livery that is on the corner of its picture: the picture is moved until a clear place is there, and the car with it.
    #[test]
    fn a_livery_on_the_corner_is_moved() {
        let hole = |x: usize, y: usize| (100..108).contains(&x) && (20..28).contains(&y);
        let px = picture(|x, y| if hole(x, y) { [0; 4] } else if (108..116).contains(&x) && (48..56).contains(&y) { [0, 200, 0, 255] } else { [200, 0, 0, 255] });
        let mut van = car(&[Some("van_sign_1")], vec![part(0, &WHOLE)]);
        let (made, left) = read_with(&mut van, &[("van.ytd", &[("van_sign_1", px)])]);
        assert!(left.is_empty() && made.len() == 1, "{left:?}");
        assert_eq!(van.shift, Some([-104.0 / 128.0, -24.0 / 128.0]));
        // the green square was 8 cells to the right of the place's middle and 28 below
        assert!(near(cell(&made[0].picture, PICTURE, 8, 28), [0, 200, 0]) && near(cell(&made[0].picture, PICTURE, 40, 28), [200, 0, 0]));
        for (x, y, red) in [(0, 0, 128), (127, 127, 128), (2, 125, 128), (6, 0, 255), (0, 121, 255)] {
            assert!(near(cell(&made[0].mask, MASK, x, y), [red, 0, 24]), "{x} {y} {:?}", cell(&made[0].mask, MASK, x, y));
        }
    }

    /// A picture without any clear pixel: a place that no triangle shows is cleared. When the car shows all of it there is
    /// none, and the car stays as it was.
    #[test]
    fn a_full_picture_needs_a_place_the_car_does_not_show() {
        let full = || picture(|_, _| [200, 0, 0, 255]);
        let mut van = car(&[Some("van_sign_1")], vec![part(0, &[[-0.1, -0.1], [0.7, -0.1], [-0.1, 0.7]])]);
        let (made, left) = read_with(&mut van, &[("van.ytd", &[("van_sign_1", full())])]);
        assert!(left.is_empty() && made.len() == 1, "{left:?}");
        let [x, y] = van.shift.unwrap().map(|s| (-s * CELLS as f64) as usize);
        assert!([x, y] != [0, 0], "the corner is shown");
        assert!(near(cell(&made[0].mask, MASK, 0, 0), [128, 0, 24]));
        // what the car shows is still there
        assert!(near(cell(&made[0].mask, MASK, (CELLS + 10 - x) % CELLS, (CELLS + 10 - y) % CELLS), [255, 0, 24]));

        let mut van = car(&[Some("van_sign_1")], vec![part(0, &WHOLE)]);
        let (made, left) = read_with(&mut van, &[("van.ytd", &[("van_sign_1", full())])]);
        assert!(made.is_empty() && van.shift.is_none());
        assert!(left.len() == 1 && left[0].1.contains("no clear place"), "{left:?}");
    }

    #[test]
    fn a_car_whose_liveries_are_not_there_is_told_why() {
        let mut van = car(&[Some("van_sign_1")], vec![part(0, &WHOLE)]);
        let (made, left) = read_with(&mut van, &[("van.ytd", &[("van_body", picture(|_, _| [0; 4]))])]);
        assert!(made.is_empty() && van.shift.is_none());
        assert!(left[0].1.starts_with("no .ytd of the mod has the picture van_sign_1"), "{left:?}");

        let none = |car: &mut yft::Body| read(car, None, Files { yft: Path::new("van.yft"), hi: None, ytds: Err(anyhow::anyhow!("the donor has no wrap")) });
        let (made, left) = none(&mut van);
        assert!(made.is_empty() && left == [("the liveries".to_string(), "the donor has no wrap".to_string())], "{left:?}");
        // one without liveries has nothing to say about them, and neither has one that shows none
        for mut c in [car(&[None], vec![part(0, &WHOLE)]), car(&[Some("van_sign_1"), None], vec![part(1, &WHOLE)])] {
            let (made, left) = none(&mut c);
            assert!(made.is_empty() && left.is_empty() && c.shift.is_none());
        }
    }

    /// A car has one set of liveries: the one that is on most of it and has its pictures.
    #[test]
    fn the_largest_set_of_liveries_counts() {
        let some = || picture(|x, _| if x == 64 { [200, 0, 0, 255] } else { [0; 4] });
        let twice: Vec<_> = WHOLE.into_iter().chain(WHOLE).collect();
        let van = || car(&[Some("a_sign_1"), Some("b_sign_1"), Some("B_sign_1")], vec![part(0, &WHOLE), part(1, &twice), part(2, &WHOLE)]);
        let mut both = van();
        let (_, left) = read_with(&mut both, &[("van.ytd", &[("a_sign_1", some()), ("b_sign_1", some())])]);
        assert_eq!(left, [("a_sign_1 and the others of its name".to_string(), "a car gets one set of liveries, and b_sign_1 is on more of it".to_string())]);
        assert_eq!(both.signs, [None, Some("b_sign_1".to_string()), Some("B_sign_1".to_string())]);
        let mut one = van();
        let (_, left) = read_with(&mut one, &[("van.ytd", &[("a_sign_1", some())])]);
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(one.signs, [Some("a_sign_1".to_string()), None, None]);
    }

    /// The picture repeats, so a triangle beside it shows the same cells as one in it.
    #[test]
    fn a_triangle_shows_the_cells_it_touches() {
        let c = |v: f64| v / CELLS as f64;
        let ink = vec![true; CELLS * CELLS];
        let cells = |t: [[f64; 2]; 3], ink: &[bool]| used(std::iter::once(t), ink).iter().enumerate().filter(|u| *u.1).map(|(i, _)| (i % CELLS, i / CELLS)).collect::<Vec<_>>();
        let t = [[c(2.2), c(3.2)], [c(4.5), c(3.2)], [c(2.2), c(5.5)]];
        let want = [(2, 3), (3, 3), (4, 3), (2, 4), (3, 4), (2, 5)];
        assert_eq!(cells(t, &ink), want);
        assert_eq!(cells(t.map(|p| [p[0] - 1.0, p[1] + 2.0]), &ink), want);
        // only the cells with something in them count
        let mut some = vec![false; CELLS * CELLS];
        some[3 * CELLS + 3] = true;
        assert_eq!(cells(t, &some), [(3, 3)]);
        // one with places that can't be right shows nothing, and a large one all of it
        assert!(cells([[0.0, 0.0], [1e12, 0.0], [0.0, 1.0]], &ink).is_empty() && cells([[0.0, 0.0], [-38.5, 0.0], [0.0, 1.0]], &ink).is_empty());
        assert!(fits(&[[0.0, 0.0], [0.5, 0.0], [0.0, 0.5]]) && !fits(&[[0.0, 0.0], [0.5, 0.0], [f64::NAN, 0.5]]));
        assert_eq!(used(std::iter::once([[0.0, 0.0], [1.5, 0.0], [0.0, 1.0]]), &ink), ink);
    }
}
