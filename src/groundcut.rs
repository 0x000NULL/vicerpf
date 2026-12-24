//! How much of a GTA V map mod's ground goes with it: the part near what the mod shows. And which of its floors have
//! nothing to stand on.

use crate::bound::{Mesh, Prim};
use crate::place::{self, Box3};
use anyhow::{Result, ensure};
use std::collections::HashSet;

/// A triangle.
pub type Face = [[f32; 3]; 3];

/// Ground stays when it is in a cell with something the mod shows, or in one next to that. So all of it stays up to about
/// this many metres away, and what is twice as far along an axis goes, but for the rest of a small triangle.
const CELL: f32 = 1.0;
/// Triangles are looked at in parts of this size.
const STEP: f32 = 0.5;
/// A triangle of ground that is only partly near is halved until its longest side is this long.
const SMALLEST: f32 = 2.0;
/// Longer ones are halved before they are looked at.
const LONGEST: f32 = 64.0;
/// A thin one with more parts of a side than this is looked at in slices.
const FEW: usize = 8;
/// The parts to look at for one map, and the cells with something in them. A normal one has a few million parts. A side
/// with more parts than the third number is too long for halves to be of use.
const MOST: usize = 200_000_000;
const MOST_CELLS: usize = 10_000_000;
pub const MOST_SLOTS: usize = 30_000_000;
const WIDEST: usize = 40_000;

/// The cells the floors are looked up in, across and up.
pub const COLUMN: f32 = 0.5;
pub const LAYER: f32 = 0.25;
/// Collision holds a floor from this far above it to this far below.
const ABOVE: f32 = 0.3;
const BELOW: f32 = 1.0;
/// Counted too, but nothing goes by it: collision that is no further below than this.
const CLOSE: f32 = 0.3;
/// Steeper than this is no floor (the height of a normal of length 1), and steeper than this holds nothing.
pub const FLOOR: f32 = 0.7;
pub const HOLDS: f32 = 0.5;

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|k| a[k] - b[k])
}

/// The longest side of a triangle: which, and how long.
fn longest(f: &Face) -> (usize, f32) {
    let long = |i: usize| sub(f[(i + 1) % 3], f[i]).iter().map(|c| c * c).sum::<f32>().sqrt();
    (0..3).map(|i| (i, long(i))).fold((0, 0.0), |a, b| if b.1 > a.1 || b.1.is_nan() { b } else { a })
}

/// The area of a triangle, and the height of its normal of length 1.
pub fn area(f: &Face) -> (f32, f32) {
    let (a, b) = (sub(f[1], f[0]), sub(f[2], f[0]));
    let n = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let l = n.iter().map(|c| c * c).sum::<f32>().sqrt();
    (l / 2.0, if l > 0.0 { n[2] / l } else { 1.0 })
}

/// How many parts a side of `f` has, when none is longer than `step`.
fn parts(f: &Face, step: f32) -> usize {
    (longest(f).1 / step).ceil().max(1.0) as usize
}

/// The middle of each of the `n` * `n` equal parts of a triangle.
fn middles(f: Face, n: usize) -> impl Iterator<Item = [f32; 3]> {
    let (a, u, v) = (f[0], sub(f[1], f[0]), sub(f[2], f[0]));
    let at = move |i: f32, j: f32| std::array::from_fn(|k| a[k] + (u[k] * i + v[k] * j) / n as f32);
    (0..n).flat_map(move |i| {
        (0..n - i).flat_map(move |j| {
            let (x, y) = (i as f32, j as f32);
            let other = (i + j + 1 < n).then(|| at(x + 2.0 / 3.0, y + 2.0 / 3.0));
            std::iter::once(at(x + 1.0 / 3.0, y + 1.0 / 3.0)).chain(other)
        })
    })
}

/// The middles of the parts of a long, thin triangle, each with its share of the whole. It's cut into `n` slices across its
/// longest side, and each slice into parts no wider than `step`. The second number is the most parts there can be.
fn slices(f: Face, n: usize, step: f32) -> (impl Iterator<Item = ([f32; 3], f64)>, usize) {
    let [a, b, c] = [0, 1, 2].map(|k| f[(longest(&f).0 + k) % 3]);
    let (u, v) = (sub(b, a), sub(c, a));
    let dot = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f32>();
    // how far along the longest side the third corner is, and the way to it from there
    let s = (dot(u, v) / dot(u, u)).clamp(0.0, 1.0);
    let high: [f32; 3] = std::array::from_fn(|k| v[k] - u[k] * s);
    let across = move |part: f32| ((dot(high, high).sqrt() * part / step).ceil() as usize).max(1);
    // the share of the triangle before `t`
    let before = move |t: f64| {
        let s = f64::from(s);
        if t < s {
            t * t / s
        } else if t < 1.0 {
            1.0 - (1.0 - t).powi(2) / (1.0 - s)
        } else {
            1.0
        }
    };
    let all = (0..n).flat_map(move |i| {
        let t = (i as f32 + 0.5) / n as f32;
        let wide = if t < s { t / s } else { (1.0 - t) / (1.0 - s) };
        let m = across(wide);
        let share = (before((i + 1) as f64 / n as f64) - before(i as f64 / n as f64)) / m as f64;
        (0..m).map(move |j| {
            let by = wide * (j as f32 + 0.5) / m as f32;
            let p: [f32; 3] = std::array::from_fn(|k| a[k] + u[k] * t + high[k] * by);
            (p, share)
        })
    });
    (all, n.saturating_mul(across(1.0)))
}

/// Counts what is looked at.
#[derive(Default)]
pub struct Budget(usize);

impl Budget {
    fn take(&mut self, n: usize) -> Result<()> {
        self.0 = self.0.saturating_add(n);
        ensure!(self.0 <= MOST, "{LARGE}");
        Ok(())
    }
}

pub const LARGE: &str = "the map is too large to look for its floors";

/// Gives `see` the middles of the parts of `f`, about `step` in size, each with its share of the whole. A long triangle is
/// halved first, and halves that `skip` says are not looked at.
pub fn look(f: &Face, step: f32, budget: &mut Budget, skip: impl Fn(&Face) -> bool, mut see: impl FnMut([f32; 3], f64)) -> Result<()> {
    let mut todo = vec![(*f, 1.0)];
    while let Some((f, share)) = todo.pop() {
        if skip(&f) {
            continue;
        }
        let (n, (side, long)) = (parts(&f, step), longest(&f));
        if n <= WIDEST && long > LONGEST {
            budget.take(1)?;
            let [a, b, c] = [0, 1, 2].map(|k| f[(side + k) % 3]);
            let m = std::array::from_fn(|k| (a[k] + b[k]) / 2.0);
            todo.extend([([a, m, c], share / 2.0), ([m, b, c], share / 2.0)]);
        } else if n > FEW && n <= WIDEST && long * long > 6.0 * area(&f).0 {
            // of a square cut in two it is 4 times the area
            let (all, most) = slices(f, n, step);
            budget.take(most)?;
            all.for_each(|(p, part)| see(p, share * part));
        } else {
            budget.take(n.saturating_mul(n))?;
            middles(f, n).for_each(|p| see(p, share / (n * n) as f64));
        }
    }
    Ok(())
}

/// Where the mod shows something.
pub struct Near {
    cells: HashSet<[i32; 3]>,
    /// those and the ones next to them
    close: HashSet<[i32; 3]>,
    around: Box3,
    /// the boxes of the ground: what is away from all of them does not count
    of: Vec<Box3>,
    budget: Budget,
}

fn cell(p: [f32; 3]) -> [i32; 3] {
    p.map(|c| (c / CELL).floor() as i32)
}

/// Is `b` more than two cells away from `a`?
fn away(a: &Box3, b: &Box3) -> bool {
    (0..3).any(|k| b.1[k] < a.0[k] - 2.0 * CELL || b.0[k] > a.1[k] + 2.0 * CELL)
}

pub fn box_of(f: &Face) -> Box3 {
    f.iter().fold(place::NOTHING, |b, p| place::join(b, (*p, *p)))
}

impl Near {
    /// For ground in the boxes `of`.
    pub fn new(of: Vec<Box3>) -> Self {
        Near { cells: HashSet::new(), close: HashSet::new(), around: place::NOTHING, of, budget: Budget::default() }
    }

    pub fn add(&mut self, f: &Face) -> Result<()> {
        let Near { cells, close, around, of, budget } = self;
        look(f, STEP, budget, |f| of.iter().all(|b| away(b, &box_of(f))), |p, _| {
            let c = cell(p);
            if cells.insert(c) {
                let by = |i: i32| [c[0].saturating_add(i % 3 - 1), c[1].saturating_add(i / 3 % 3 - 1), c[2].saturating_add(i / 9 - 1)];
                close.extend((0..27).map(by));
                *around = place::join(*around, (c.map(|c| c as f32 * CELL), c.map(|c| (c as f32 + 1.0) * CELL)));
            }
        })?;
        ensure!(self.cells.len() <= MOST_CELLS, "{LARGE}");
        Ok(())
    }

    fn has(&self, p: [f32; 3]) -> bool {
        self.close.contains(&cell(p))
    }

    /// Is `b` away from all of it?
    fn outside(&self, b: &Box3) -> bool {
        away(&self.around, b)
    }

    /// Is some of the box `b` near?
    pub fn touches(&self, b: &Box3) -> bool {
        if self.outside(b) {
            return false;
        }
        let (low, high) = (cell(b.0), cell(b.1));
        self.cells.iter().any(|c| (0..3).all(|k| c[k] >= low[k].saturating_sub(1) && c[k] <= high[k].saturating_add(1)))
    }

    /// Puts what stays of the triangle `t` in `out`, and new corners in `positions`. True when it stays whole.
    pub fn cut(&self, positions: &mut Vec<[f32; 3]>, t: [u32; 3], out: &mut Vec<[u32; 3]>) -> bool {
        self.halve(positions, t, out, 0)
    }

    fn halve(&self, positions: &mut Vec<[f32; 3]>, t: [u32; 3], out: &mut Vec<[u32; 3]>, depth: usize) -> bool {
        let f = t.map(|v| positions[v as usize]);
        if self.outside(&box_of(&f)) {
            return false;
        }
        let (side, long) = longest(&f);
        // so far out that halves are no smaller
        let last = !long.is_finite() || depth > 60;
        if long <= LONGEST || last {
            let (mut any, mut all) = (false, true);
            for p in middles(f, if last { 1 } else { parts(&f, STEP) }) {
                if self.has(p) { any = true } else { all = false }
                if any && !all {
                    break;
                }
            }
            if !any {
                return false;
            }
            if all || long <= SMALLEST || last {
                out.push(t);
                return true;
            }
        }
        let [a, b, c] = [0, 1, 2].map(|k| t[(side + k) % 3]);
        let (x, y) = (positions[a as usize], positions[b as usize]);
        let (had, corners) = (out.len(), positions.len());
        positions.push(std::array::from_fn(|k| (x[k] + y[k]) / 2.0));
        let m = corners as u32;
        let first = self.halve(positions, [a, m, c], out, depth + 1);
        if self.halve(positions, [m, b, c], out, depth + 1) && first {
            out.truncate(had);
            positions.truncate(corners);
            out.push(t);
            return true;
        }
        if out.len() == had {
            positions.truncate(corners);
        }
        false
    }
}

/// What you can stand on of some collision, as triangles. Of a sphere, a capsule and a cylinder it's a line along the top,
/// and of a cylinder its two ends too.
pub fn tops(meshes: &[Mesh]) -> Vec<Face> {
    let mut out = Vec::new();
    for m in meshes {
        for p in &m.prims {
            top(p, &m.positions, &mut out);
        }
    }
    out.retain(|f| area(f).1.abs() >= HOLDS);
    out
}

fn top(p: &Prim, positions: &[[f32; 3]], out: &mut Vec<Face>) {
    let c = crate::zbn::reach(p, positions);
    match p.kind {
        0 => out.push([c[0], c[1], c[2]]),
        3 => {
            // two of the corners it names are across a side from each other, with the ones opposite the other two
            for (a, b, x, y) in [(0, 1, 2, 3), (0, 2, 1, 3), (0, 3, 1, 2), (1, 2, 0, 3), (1, 3, 0, 2), (2, 3, 0, 1)] {
                out.extend([[c[a], c[x + 4], c[b]], [c[a], c[b], c[y + 4]]]);
            }
        }
        _ => {
            let (a, b) = (c[0], c[c.len() - 1]);
            let up = |p: [f32; 3], r: f32| [p[0], p[1], p[2] + r];
            out.push([up(a, p.radius), up(b, p.radius), up(b, p.radius)]);
            let d = sub(b, a);
            let l = d.iter().map(|c| c * c).sum::<f32>().sqrt();
            // its ends, when it stands
            if p.kind == 4 && l > 0.0 && d[2].abs() / l >= HOLDS {
                let rim = |e: [f32; 3], i: usize| {
                    let (s, c) = (i as f32 * std::f32::consts::TAU / 12.0).sin_cos();
                    let (x, y) = (e[0] + p.radius * c, e[1] + p.radius * s);
                    [x, y, e[2] - ((x - e[0]) * d[0] + (y - e[1]) * d[1]) / d[2]]
                };
                out.extend([a, b].into_iter().flat_map(|e| (0..12).map(move |i| (e, i))).map(|(e, i)| [e, rim(e, i), rim(e, i + 1)]));
            }
        }
    }
}

/// Where there is something to stand on.
#[derive(Default)]
pub struct Ground {
    cells: HashSet<[i32; 3]>,
    budget: Budget,
}

pub fn slot(p: [f32; 3]) -> [i32; 3] {
    [p[0] / COLUMN, p[1] / COLUMN, p[2] / LAYER].map(|c| c.floor() as i32)
}

impl Ground {
    pub fn add(&mut self, f: &Face) -> Result<()> {
        let Ground { cells, budget } = self;
        look(f, COLUMN / 2.0, budget, |_| false, |p, _| {
            cells.insert(slot(p));
        })?;
        ensure!(self.cells.len() <= MOST_SLOTS, "{LARGE}");
        Ok(())
    }

    /// Is something right under `p`? And is it no more than `CLOSE` below?
    fn holds(&self, p: [f32; 3]) -> [bool; 2] {
        let level = |by: f32| slot([p[0], p[1], p[2] + by]);
        let [x, y, top] = level(ABOVE);
        let first = (level(-BELOW)[2]..=top).rev().find(|z| self.cells.contains(&[x, y, *z]));
        [first.is_some(), first.is_some_and(|z| z >= level(-CLOSE)[2])]
    }

    /// The square metres of floor in `f`, something the mod shows, how many of them have nothing under them, and how many
    /// have nothing close under them.
    pub fn under(&mut self, f: &Face) -> Result<[f32; 3]> {
        let (size, up) = area(f);
        if size == 0.0 || up < FLOOR {
            return Ok([0.0; 3]);
        }
        let (mut bare, mut budget) = ([0.0_f64; 2], std::mem::take(&mut self.budget));
        let looked = look(f, COLUMN, &mut budget, |_| false, |p, share| {
            for (bare, held) in bare.iter_mut().zip(self.holds(p)) {
                *bare += if held { 0.0 } else { share };
            }
        });
        self.budget = budget;
        looked?;
        Ok([size, size * bare[0] as f32, size * bare[1] as f32])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A floor of 4 m by 4 m from the origin on, at `z`.
    fn floor(z: f32) -> [Face; 2] {
        [[[0.0, 0.0, z], [4.0, 0.0, z], [4.0, 4.0, z]], [[0.0, 0.0, z], [4.0, 4.0, z], [0.0, 4.0, z]]]
    }

    fn near() -> Near {
        let mut n = Near::new(vec![([-1e6; 3], [1e6; 3])]);
        floor(10.0).iter().for_each(|f| n.add(f).unwrap());
        n
    }

    fn cut(f: Face) -> (Vec<Face>, bool) {
        let (mut positions, mut out) = (f.to_vec(), Vec::new());
        let whole = near().cut(&mut positions, [0, 1, 2], &mut out);
        (out.into_iter().map(|t| t.map(|v| positions[v as usize])).collect(), whole)
    }

    fn sum(l: &[Face]) -> f32 {
        l.iter().map(|f| area(f).0).sum()
    }

    #[test]
    fn the_parts_of_a_triangle_cover_it() {
        let f = floor(0.0)[0];
        for n in [1, 2, 5] {
            let l: Vec<_> = middles(f, n).collect();
            assert_eq!(l.len(), n * n);
            assert!(l.iter().all(|p| p[0] > p[1] && p[0] < 4.0 && p[1] > 0.0), "{l:?}");
            let mid: f32 = l.iter().map(|p| p[0]).sum::<f32>() / l.len() as f32;
            assert!((mid - 8.0 / 3.0).abs() < 1e-4, "{mid}");
        }
    }

    #[test]
    fn the_slices_of_a_thin_triangle_cover_it() {
        // the third corner over the start, the middle and the end of the longest side
        for x in [0.0, 13.0, 40.0] {
            let f = [[0.0, 0.0, 1.0], [40.0, 0.0, 1.0], [x, 3.0, 1.0]];
            let (all, most) = slices(f, 80, 0.5);
            let l: Vec<_> = all.collect();
            assert!(l.len() <= most && (240..=480).contains(&l.len()), "{} {most}", l.len());
            assert!(l.iter().all(|(p, share)| *share > 0.0 && p[1] > 0.0 && p[1] < 3.0 && p[2] == 1.0), "{l:?}");
            assert!((l.iter().map(|x| x.1).sum::<f64>() - 1.0).abs() < 1e-9);
            // the middle of them all is the middle of the triangle
            let mid = [0, 1].map(|k| l.iter().map(|(p, share)| f64::from(p[k]) * share).sum::<f64>());
            assert!((mid[0] - f64::from(40.0 + x) / 3.0).abs() < 0.05 && (mid[1] - 1.0).abs() < 0.05, "{mid:?}");
        }
    }

    #[test]
    fn ground_near_the_mod_stays_whole() {
        for z in [10.0, 9.1, 10.9] {
            let f = floor(z)[0];
            assert_eq!(cut(f), (vec![f], true));
        }
    }

    #[test]
    fn ground_away_from_it_goes() {
        // under it, over it, and beside it
        for f in [floor(6.0)[0], floor(14.0)[0], floor(10.0)[0].map(|p| [p[0] + 50.0, p[1], p[2]])] {
            assert_eq!(cut(f), (Vec::new(), false));
        }
    }

    #[test]
    fn a_large_triangle_keeps_only_what_is_near() {
        let f = [[-300.0, -300.0, 10.0], [500.0, -300.0, 10.0], [-300.0, 500.0, 10.0]];
        let (l, whole) = cut(f);
        assert!(!whole);
        // the floor and 1 m around it at least, and no more than 2 m and a part of the smallest size
        assert!((36.0..100.0).contains(&sum(&l)), "{}", sum(&l));
        assert!(l.iter().flatten().all(|p| p[0] > -5.0 && p[0] < 9.0 && p[1] > -5.0 && p[1] < 9.0));
        assert!(l.iter().all(|f| area(f).1 > 0.99), "all of it still faces up");
        let mut g = Ground::default();
        l.iter().for_each(|f| g.add(f).unwrap());
        assert_eq!(floor(10.0).map(|f| g.under(&f).unwrap()), [[8.0, 0.0, 0.0]; 2]);
    }

    #[test]
    fn numbers_that_are_none_do_not_hang_it() {
        for v in [f32::NAN, f32::INFINITY, 1e30] {
            cut([[0.0, 0.0, 10.0], [v, 0.0, 10.0], [0.0, 4.0, 10.0]]);
            assert!(near().add(&[[0.0, 0.0, 0.0], [1e7, 0.0, 0.0], [0.0, 1e7, 0.0]]).is_err());
        }
    }

    #[test]
    fn a_box_is_near_when_part_of_it_is() {
        let n = near();
        assert!(n.touches(&([3.0, 3.0, 0.0], [90.0, 90.0, 9.5])));
        assert!(!n.touches(&([3.0, 3.0, 0.0], [90.0, 90.0, 7.0])) && !n.touches(&([8.0, 0.0, 9.0], [9.0, 1.0, 10.0])));
        assert!(!Near::new(Vec::new()).touches(&([0.0; 3], [1.0; 3])));
    }

    #[test]
    fn a_floor_needs_something_right_under_it() {
        let bare = |z: f32| {
            let mut g = Ground::default();
            floor(z).iter().for_each(|f| g.add(f).unwrap());
            let [a, b] = floor(10.0).map(|f| g.under(&f).unwrap());
            [0, 1, 2].map(|k| a[k] + b[k])
        };
        for z in [10.0, 10.2, 9.8] {
            assert_eq!(bare(z), [16.0, 0.0, 0.0], "at {z}");
        }
        for z in [9.4, 9.1] {
            assert_eq!(bare(z), [16.0, 0.0, 16.0], "at {z}");
        }
        for z in [10.6, 8.5, 0.0] {
            assert_eq!(bare(z), [16.0; 3], "at {z}");
        }
        // a ceiling and a wall are no floors
        let [f, _] = floor(10.0);
        assert_eq!(Ground::default().under(&[f[0], f[2], f[1]]).unwrap(), [0.0; 3]);
        assert_eq!(Ground::default().under(&[[0.0; 3], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0]]).unwrap(), [0.0; 3]);
    }

    #[test]
    fn a_long_thin_floor_takes_little_work() {
        // 400 m long and 10 cm wide
        let f = [[0.1, 0.1, 5.0], [400.1, 0.1, 5.0], [400.1, 0.2, 5.0]];
        let mut g = Ground::default();
        g.add(&f).unwrap();
        assert!(g.budget.0 < 40_000, "{}", g.budget.0);
        let [all, bare, _] = g.under(&f).unwrap();
        assert!((all - 20.0).abs() < 0.01 && bare == 0.0, "{all} {bare}");
        // the half of it that has nothing under it
        let mut g = Ground::default();
        g.add(&[[200.1, 0.0, 5.0], [400.1, 0.0, 5.0], [400.1, 0.4, 5.0]]).unwrap();
        g.add(&[[200.1, 0.0, 5.0], [400.1, 0.4, 5.0], [200.1, 0.4, 5.0]]).unwrap();
        let [_, bare, _] = g.under(&f).unwrap();
        assert!((bare - 5.0).abs() < 0.1, "{bare}");
    }

    #[test]
    fn what_is_away_from_the_ground_takes_no_room() {
        let mut n = Near::new(vec![([0.0; 3], [10.0, 10.0, 1.0])]);
        n.add(&[[-3000.0, -3000.0, 0.5], [5000.0, -3000.0, 0.5], [-3000.0, 5000.0, 0.5]]).unwrap();
        assert!((200..40_000).contains(&n.cells.len()), "{}", n.cells.len());
        assert!((0..100).all(|i| n.has([i as f32 / 10.0, 5.0, 0.5])));
        n.add(&[[0.0, 0.0, 90.0], [9.0, 0.0, 90.0], [0.0, 9.0, 90.0]]).unwrap();
        assert!(!n.has([1.0, 1.0, 90.0]));
    }

    #[test]
    fn you_can_stand_on_any_shape() {
        let of = |kind: u8, positions: &[[f32; 3]], radius: f32| {
            let mut at = [0; 4];
            (0..positions.len()).for_each(|i| at[i] = i as u32);
            tops(&[Mesh { positions: positions.to_vec(), triangles: Vec::new(), prims: vec![Prim { kind, at, radius, material: 0 }] }])
        };
        let holds = |l: &[Face], p: [f32; 3]| {
            let mut g = Ground::default();
            l.iter().for_each(|f| g.add(f).unwrap());
            g.holds(p)[0]
        };
        // a box from 0 to 4, 4 and 2: its top and its bottom, no sides
        let b = of(3, &[[0.0, 0.0, 0.0], [4.0, 4.0, 0.0], [4.0, 0.0, 2.0], [0.0, 4.0, 2.0]], 0.0);
        assert_eq!((b.len(), sum(&b)), (4, 32.0));
        assert!([[0.3, 0.3, 2.0], [3.7, 0.3, 2.0], [3.7, 3.7, 2.0], [0.3, 3.7, 2.0]].iter().all(|p| holds(&b, *p)));
        assert!(!holds(&b, [5.0, 1.0, 2.0]));
        assert!(holds(&of(1, &[[1.1, 1.1, 1.0]], 0.5), [1.1, 1.1, 1.5]));
        assert!(holds(&of(2, &[[0.1, 0.1, 1.0], [6.0, 0.1, 1.0]], 0.5), [3.1, 0.1, 1.5]));
        // a pillar 2 m thick
        let c = of(4, &[[0.1, 0.1, 0.0], [0.1, 0.1, 5.0]], 1.0);
        assert!(holds(&c, [0.6, 0.6, 5.0]) && !holds(&c, [0.6, 0.6, 3.0]));
    }

    #[test]
    fn a_wall_holds_nothing() {
        let wall = Mesh { positions: vec![[0.0; 3], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0]], triangles: Vec::new(), prims: vec![Prim { kind: 0, at: [0, 1, 2, 2], radius: 0.0, material: 0 }] };
        assert!(tops(&[wall]).is_empty());
    }
}
