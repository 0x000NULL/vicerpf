//! How much of a GTA V map mod's ground goes with it: the part near what the mod shows. And which of its floors have
//! nothing to stand on.

use crate::bound::{Mesh, Prim};
use crate::place::{self, Box3};
use anyhow::{Result, ensure};
use std::collections::HashSet;

/// A triangle.
pub type Face = [[f32; 3]; 3];

/// Ground within a cell of something the mod shows stays, so everything up to this many metres away, and nothing twice
/// as far.
const CELL: f32 = 1.0;
/// Triangles are looked at in parts of this size.
const STEP: f32 = 0.5;
/// A triangle of ground that is only partly near is halved until its longest side is this long.
const SMALLEST: f32 = 2.0;
/// Longer ones are halved before they are looked at.
const LONGEST: f32 = 64.0;
/// The parts to look at for one map, and the cells with something in them. A normal one has a few million parts.
const MOST: usize = 200_000_000;
const MOST_CELLS: usize = 10_000_000;

/// The cells the floors are looked up in, across and up.
const COLUMN: f32 = 0.5;
const LAYER: f32 = 0.25;
/// Collision holds a floor from this far above it to this far below.
const ABOVE: f32 = 0.3;
const BELOW: f32 = 1.0;
/// Steeper than this is no floor (the height of a normal of length 1), and steeper than this holds nothing.
const FLOOR: f32 = 0.7;
const HOLDS: f32 = 0.5;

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

/// Counts what is looked at.
#[derive(Default)]
struct Budget(usize);

impl Budget {
    fn take(&mut self, n: usize) -> Result<()> {
        self.0 = self.0.saturating_add(n.saturating_mul(n));
        ensure!(self.0 <= MOST, "the map is too large to look for its floors");
        Ok(())
    }
}

/// Where the mod shows something.
pub struct Near {
    cells: HashSet<[i32; 3]>,
    /// those and the ones next to them
    close: HashSet<[i32; 3]>,
    around: Box3,
    budget: Budget,
}

impl Default for Near {
    fn default() -> Self {
        Near { cells: HashSet::new(), close: HashSet::new(), around: place::NOTHING, budget: Budget::default() }
    }
}

fn cell(p: [f32; 3]) -> [i32; 3] {
    p.map(|c| (c / CELL).floor() as i32)
}

impl Near {
    pub fn add(&mut self, f: &Face) -> Result<()> {
        let n = parts(f, STEP);
        self.budget.take(n)?;
        for c in middles(*f, n).map(cell) {
            if self.cells.insert(c) {
                let by = |i: i32| [c[0].saturating_add(i % 3 - 1), c[1].saturating_add(i / 3 % 3 - 1), c[2].saturating_add(i / 9 - 1)];
                self.close.extend((0..27).map(by));
            }
        }
        ensure!(self.cells.len() <= MOST_CELLS, "the map is too large to look for its floors");
        self.around = f.iter().fold(self.around, |b, p| place::join(b, (*p, *p)));
        Ok(())
    }

    fn has(&self, p: [f32; 3]) -> bool {
        self.close.contains(&cell(p))
    }

    /// Is `b` away from all of it?
    fn outside(&self, b: &Box3) -> bool {
        (0..3).any(|k| b.1[k] < self.around.0[k] - 2.0 * CELL || b.0[k] > self.around.1[k] + 2.0 * CELL)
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
        if self.outside(&f.iter().fold(place::NOTHING, |b, p| place::join(b, (*p, *p)))) {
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

fn slot(p: [f32; 3]) -> [i32; 3] {
    [p[0] / COLUMN, p[1] / COLUMN, p[2] / LAYER].map(|c| c.floor() as i32)
}

impl Ground {
    pub fn add(&mut self, f: &Face) -> Result<()> {
        let n = parts(f, COLUMN / 2.0);
        self.budget.take(n)?;
        self.cells.extend(middles(*f, n).map(slot));
        Ok(())
    }

    fn holds(&self, p: [f32; 3]) -> bool {
        let [x, y, low] = slot([p[0], p[1], p[2] - BELOW]);
        (low..=slot([p[0], p[1], p[2] + ABOVE])[2]).any(|z| self.cells.contains(&[x, y, z]))
    }

    /// The square metres of floor in `f`, something the mod shows, and how many of them have nothing under them.
    pub fn under(&mut self, f: &Face) -> Result<(f32, f32)> {
        let (size, up) = area(f);
        if size == 0.0 || up < FLOOR {
            return Ok((0.0, 0.0));
        }
        let n = parts(f, COLUMN);
        self.budget.take(n)?;
        let bare = middles(*f, n).filter(|p| !self.holds(*p)).count();
        Ok((size, size * bare as f32 / (n * n) as f32))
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
        let mut n = Near::default();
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
        assert_eq!(floor(10.0).map(|f| g.under(&f).unwrap()), [(8.0, 0.0); 2]);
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
        assert!(!Near::default().touches(&([0.0; 3], [1.0; 3])));
    }

    #[test]
    fn a_floor_needs_something_right_under_it() {
        let bare = |z: f32| {
            let mut g = Ground::default();
            floor(z).iter().for_each(|f| g.add(f).unwrap());
            floor(10.0).iter().map(|f| g.under(f).unwrap()).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1))
        };
        for z in [10.0, 10.2, 9.5, 9.1] {
            assert_eq!(bare(z), (16.0, 0.0), "at {z}");
        }
        for z in [10.6, 8.5, 0.0] {
            assert_eq!(bare(z), (16.0, 16.0), "at {z}");
        }
        // a ceiling and a wall are no floors
        let [f, _] = floor(10.0);
        assert_eq!(Ground::default().under(&[f[0], f[2], f[1]]).unwrap(), (0.0, 0.0));
        assert_eq!(Ground::default().under(&[[0.0; 3], [4.0, 0.0, 0.0], [4.0, 0.0, 4.0]]).unwrap(), (0.0, 0.0));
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
            g.holds(p)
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
