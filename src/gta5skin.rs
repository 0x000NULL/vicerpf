//! What a converted piece of clothing hides of the skin of the ped who wears it. The game draws no skin where the mask of a
//! garment is dark, and a stock garment's mask fits the stock shape only. So the piece gets a mask of its own, made from where
//! its cloth is.

use crate::carwrite::{bounds, Mesh};
use crate::model::Drawable;
use crate::texture::{Image, Px};
use anyhow::{ensure, Context, Result};
use rayon::prelude::*;
use std::collections::HashMap;

/// The sides of a mask, like the stock ones.
const SIDE: usize = 256;
/// How far from the skin cloth still hides it, in metres.
const FAR: f64 = 0.25;
/// The angle to the skin's normal of the outer ring of looks, in degrees. Against the masks of a stock T-shirt and trousers it
/// agrees on 9 of 10 points, and wider looks find less of what they hide.
const ANGLE: f64 = 45.0;
/// How far under the skin a look starts, at most, in metres. Cloth that lies between there and the skin hides it too, or the
/// skin would stick out of it.
const UNDER: f64 = 0.04;
/// From how far off, in metres, skin that shares a pixel of a mask with a triangle is another part of the body.
const APART: f64 = 0.1;

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [0, 1, 2].map(|i| a[i] - b[i])
}

fn dot(a: V3, b: V3) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// `a + b * by`.
fn along(a: V3, b: V3, by: f64) -> V3 {
    [0, 1, 2].map(|i| a[i] + b[i] * by)
}

/// A vector of length 1, or None when it has no length.
fn unit(a: V3) -> Option<V3> {
    let long = dot(a, a).sqrt();
    (long > 1e-9).then(|| a.map(|x| x / long))
}

/// Triangles in a grid of boxes, to find the first one on a way.
struct Near {
    triangles: Vec<[V3; 3]>,
    low: V3,
    side: f64,
    size: [usize; 3],
    boxes: Vec<Vec<u32>>,
}

impl Near {
    fn new(triangles: Vec<[V3; 3]>) -> Near {
        let (low, high) = if triangles.is_empty() { ([0.0; 3], [0.0; 3]) } else { bounds(triangles.iter().flatten().copied()) };
        let long = sub(high, low);
        let side = long.iter().fold(0.03, |most: f64, l| most.max(l / 64.0));
        let size = long.map(|l| if l.is_finite() && l > 0.0 { (l / side) as usize + 1 } else { 1 });
        let mut out = Near { boxes: vec![Vec::new(); size.iter().product()], triangles, low, side, size };
        for (i, t) in out.triangles.iter().enumerate() {
            let (a, b) = bounds(t.iter().copied());
            let [a, b] = [a, b].map(|p| [0, 1, 2].map(|k| (((p[k] - low[k]) / side) as usize).min(size[k] - 1)));
            for x in a[0]..=b[0] {
                for y in a[1]..=b[1] {
                    for z in a[2]..=b[2] {
                        out.boxes[(x * size[1] + y) * size[2] + z].push(i as u32);
                    }
                }
            }
        }
        out
    }

    /// How far it is from `from` to the first triangle on the way `to` (of length 1), when that is at most `far`.
    fn hit(&self, from: V3, to: V3, far: f64) -> Option<f64> {
        let mut at = [0, 1, 2].map(|k| ((from[k] - self.low[k]) / self.side).floor() as i64);
        // how far it is to the next box on each axis
        let mut next = [0, 1, 2].map(|k| match to[k] {
            d if d.abs() < 1e-12 => f64::INFINITY,
            d => (self.low[k] + (at[k] + i64::from(d > 0.0)) as f64 * self.side - from[k]) / d,
        });
        let mut best = f64::INFINITY;
        loop {
            if (0..3).all(|k| at[k] >= 0 && (at[k] as usize) < self.size[k]) {
                let [x, y, z] = at.map(|a| a as usize);
                for &i in &self.boxes[(x * self.size[1] + y) * self.size[2] + z] {
                    best = best.min(crosses(from, to, &self.triangles[i as usize]).unwrap_or(f64::INFINITY));
                }
            }
            let k = (0..3).min_by(|&a, &b| next[a].total_cmp(&next[b])).unwrap_or(0);
            if next[k] > far || best <= next[k] {
                return (best <= far).then_some(best);
            }
            at[k] += if to[k] > 0.0 { 1 } else { -1 };
            next[k] += self.side / to[k].abs();
        }
    }
}

/// How far from `from` the way `to` goes through a triangle, from either side.
fn crosses(from: V3, to: V3, t: &[V3; 3]) -> Option<f64> {
    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
    let p = cross(to, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-14 {
        return None;
    }
    let s = sub(from, t[0]);
    let q = cross(s, e1);
    let (u, v, far) = (dot(s, p) / det, dot(to, q) / det, dot(e2, q) / det);
    // a little over the edge counts, so that nothing gets through between two triangles
    (u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001 && far >= 0.0).then_some(far)
}

/// The ways to look from a point with the normal `n`: straight out, a ring of 6 at half of ANGLE and one of 10 at all of it.
fn looks(n: V3) -> Vec<V3> {
    let side = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let u = unit(cross(n, side)).unwrap_or(side);
    let v = cross(n, u);
    let ring = |angle: f64, many: usize, turned: f64| (0..many).map(move |i| {
        let (round, out) = (std::f64::consts::TAU * (i as f64 + turned) / many as f64, angle.to_radians());
        along(along(n.map(|x| x * out.cos()), u, out.sin() * round.cos()), v, out.sin() * round.sin())
    });
    [n].into_iter().chain(ring(ANGLE / 2.0, 6, 0.0)).chain(ring(ANGLE, 10, 0.5)).collect()
}

/// A part of a ped's skin: of the torso and the arms, or of the legs and the feet.
#[derive(Default)]
pub(crate) struct Skin {
    points: Vec<V3>,
    normals: Vec<V3>,
    /// Where each point is in a mask: the third UV set.
    places: Vec<[f64; 2]>,
    triangles: Vec<[u32; 3]>,
}

impl Skin {
    pub fn new(drawables: &[Drawable]) -> Result<Skin> {
        let mut out = Skin::default();
        for g in drawables.iter().flat_map(|d| &d.geometries) {
            let places = g.more_uvs.get(1).and_then(Option::as_ref).context("the skin has no place in a mask")?;
            ensure!(g.normals.len() == g.positions.len() && places.len() == g.positions.len(), "the skin has points without a normal or a place in a mask");
            let first = out.points.len() as u32;
            out.points.extend(g.positions.iter().map(|p| p.map(f64::from)));
            out.normals.extend(g.normals.iter().map(|n| n.map(f64::from)));
            out.places.extend(places.iter().map(|p| p.map(f64::from)));
            out.triangles.extend(g.indices.chunks_exact(3).map(|t| [0, 1, 2].map(|i| first + t[i])));
        }
        ensure!(!out.triangles.is_empty(), "the skin has no triangles");
        Ok(out)
    }

    fn corners(points: &[V3], triangles: &[[u32; 3]]) -> Near {
        Near::new(triangles.iter().map(|t| t.map(|i| points[i as usize])).collect())
    }

    /// Which points the cloth hides: those with cloth on every way out, and those that cloth goes under.
    fn hidden(&self, cloth: &Near) -> Vec<bool> {
        let own = Skin::corners(&self.points, &self.triangles);
        self.points.par_iter().zip(&self.normals).map(|(&p, &n)| {
            let Some(n) = unit(n) else { return false };
            // not out of the other side of a finger
            let thick = own.hit(along(p, n, -0.002), n.map(|x| -x), 0.2);
            let under = thick.map_or(UNDER, |t| UNDER.min(t * 0.45));
            let (from, far) = (along(p, n, -under), FAR + under);
            let Some(out) = cloth.hit(from, n, far) else { return false };
            out < under || looks(n)[1..].iter().all(|&l| cloth.hit(from, l, far).is_some())
        }).collect()
    }

    /// The pixels of a mask whose middle a triangle covers.
    fn covers(&self, t: &[u32; 3]) -> Vec<usize> {
        let c = t.map(|i| self.places[i as usize].map(|x| x * SIDE as f64 - 0.5));
        let area = (c[1][0] - c[0][0]) * (c[2][1] - c[0][1]) - (c[2][0] - c[0][0]) * (c[1][1] - c[0][1]);
        if area.abs() < 1e-12 {
            return Vec::new();
        }
        let range = |k: usize| {
            let (low, high) = (c.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min), c.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
            low.ceil().max(0.0) as usize..(high.floor() + 1.0).clamp(0.0, SIDE as f64) as usize
        };
        let inside = |x: usize, y: usize| {
            let share = |a: [f64; 2], b: [f64; 2]| ((b[0] - a[0]) * (y as f64 - a[1]) - (x as f64 - a[0]) * (b[1] - a[1])) / area;
            [share(c[0], c[1]), share(c[1], c[2]), share(c[2], c[0])].iter().all(|s| *s >= 0.0)
        };
        range(1).flat_map(|y| range(0).map(move |x| (x, y))).filter(|&(x, y)| inside(x, y)).map(|(x, y)| y * SIDE + x).collect()
    }

    /// One channel of a mask, by pixel: dark where a triangle is with all three corners `hidden`.
    fn paint(&self, hidden: &[bool]) -> Vec<bool> {
        let pixel = |i: usize| self.places[i].map(|x| ((x.rem_euclid(1.0) * SIDE as f64) as usize).min(SIDE - 1));
        let covers: Vec<Vec<usize>> = self.triangles.iter().map(|t| self.covers(t)).collect();
        let corners = |t: &[u32; 3]| t.map(|i| pixel(i as usize)).map(|[x, y]| y * SIDE + x);
        // The fingers and the toes lie in the same pixels as skin of the hips, and are smaller than a pixel. A triangle with skin
        // that is seen in its pixels or beside them, from another part of the body, stays light, or the fingers would go too.
        let mut seen: HashMap<[usize; 2], Vec<V3>> = HashMap::new();
        (0..hidden.len()).filter(|&i| !hidden[i]).for_each(|i| seen.entry(pixel(i)).or_default().push(self.points[i]));
        let shared = |t: &[u32; 3], covers: &[usize]| {
            let middle = [0, 1, 2].map(|k| t.iter().map(|&i| self.points[i as usize][k]).sum::<f64>() / 3.0);
            let apart = |p: &V3| dot(sub(*p, middle), sub(*p, middle)) > APART * APART;
            covers.iter().copied().chain(corners(t)).any(|at| {
                let (x, y) = (at % SIDE, at / SIDE);
                (y.saturating_sub(1)..=y + 1).any(|y| (x.saturating_sub(1)..=x + 1).any(|x| seen.get(&[x, y]).is_some_and(|p| p.iter().any(apart))))
            })
        };
        let dark: Vec<bool> = self.triangles.iter().zip(&covers).map(|(t, c)| t.iter().all(|&i| hidden[i as usize]) && !shared(t, c)).collect();
        // whether a pixel is dark, where skin is: where two parts share a pixel the one that is seen wins
        let mut known: Vec<Option<bool>> = vec![None; SIDE * SIDE];
        let set = |at: &mut Option<bool>, dark: bool| *at = Some(at.unwrap_or(true) && dark);
        for (c, dark) in covers.iter().zip(&dark) {
            c.iter().for_each(|&i| set(&mut known[i], *dark));
        }
        // triangles that lie between the middles of the pixels
        let painted = known.clone();
        for (t, dark) in self.triangles.iter().zip(&dark) {
            corners(t).into_iter().filter(|&i| painted[i].is_none()).for_each(|i| set(&mut known[i], *dark));
        }
        // the rest gets what is closest, so that the smaller sizes of the picture mix nothing into an edge
        let mut edge: Vec<usize> = (0..known.len()).filter(|&i| known[i].is_some()).collect();
        while !edge.is_empty() {
            let mut next = Vec::new();
            for i in edge {
                let (x, y) = (i % SIDE, i / SIDE);
                let beside = [(x > 0).then(|| i - 1), (x + 1 < SIDE).then(|| i + 1), (y > 0).then(|| i - SIDE), (y + 1 < SIDE).then(|| i + SIDE)];
                for j in beside.into_iter().flatten() {
                    if known[j].is_none() {
                        known[j] = known[i];
                        next.push(j);
                    }
                }
            }
            edge = next;
        }
        known.into_iter().map(|k| k == Some(true)).collect()
    }
}

/// The mask of a piece of clothing over the two parts of the skin, torso and legs: its green is dark where it hides the first and its
/// blue where it hides the second. And how many of the points of each are hidden.
pub(crate) fn mask(cloth: &Mesh, skin: [&Skin; 2]) -> (Image, [usize; 2]) {
    let points: Vec<V3> = cloth.vertices.iter().map(|v| v.position).collect();
    let cloth = Skin::corners(&points, &cloth.triangles);
    let hidden = skin.map(|s| s.hidden(&cloth));
    let [torso, legs] = [0, 1].map(|i| skin[i].paint(&hidden[i]));
    let light = |dark: bool| if dark { 0 } else { 255 };
    let px = torso.into_iter().zip(legs).flat_map(|(t, l)| [255, light(t), light(l), 255]).collect();
    (Image { width: SIDE as u32, height: SIDE as u32, kind: Px::Rgba8, px }, hidden.map(|h| h.iter().filter(|h| **h).count()))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::carwrite::Vertex;
    use crate::model::Geometry;

    /// A tube round the Z axis: its points, its normals, its places in a mask (round and up) and its triangles.
    fn tube(radius: f64, low: f64, high: f64) -> Skin {
        let (round, up) = (24, 20);
        let mut out = Skin::default();
        for j in 0..=up {
            for i in 0..=round {
                let (a, z) = (std::f64::consts::TAU * f64::from(i % round) / f64::from(round), f64::from(j) / f64::from(up));
                out.points.push([radius * a.cos(), radius * a.sin(), low + (high - low) * z]);
                out.normals.push([a.cos(), a.sin(), 0.0]);
                out.places.push([0.1 + 0.5 * f64::from(i) / f64::from(round), 0.1 + 0.8 * z]);
                if i < round && j < up {
                    let at = (j * (round + 1) + i) as u32;
                    let above = at + round as u32 + 1;
                    out.triangles.extend([[at, at + 1, above], [at + 1, above + 1, above]]);
                }
            }
        }
        out
    }

    fn cloth(of: &Skin) -> Mesh {
        let vertex = |p: &V3| Vertex { position: *p, normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0, 1.0], uv: [None; 4], colours: [None; 2], like: None, bone: None };
        Mesh { vertices: of.points.iter().map(vertex).collect(), triangles: of.triangles.clone() }
    }

    /// Whether the mask is dark in `channel` where a point of a tube is, `up` from 0 to 1.
    fn dark(image: &Image, channel: usize, up: f64) -> bool {
        let at = |x: f64| (x * SIDE as f64) as usize;
        let px = |x: f64| image.px[4 * (at(0.1 + 0.8 * up) * SIDE + at(x)) + channel];
        // not at the two ends, where a pixel is half off the skin
        assert!((2..49).all(|i| px(0.1 + 0.01 * f64::from(i)) == px(0.3)), "not the same all round at {up}");
        px(0.3) == 0
    }

    #[test]
    fn cloth_hides_the_skin_under_it_and_no_more() {
        // an arm of 1 m, a sleeve over the lower half of it
        let (arm, leg) = (tube(0.05, 0.0, 1.0), tube(0.05, 2.0, 3.0));
        let (image, hidden) = mask(&cloth(&tube(0.07, -0.1, 0.5)), [&arm, &leg]);
        assert_eq!((image.width, image.height, image.px.len()), (256, 256, 4 * 256 * 256));
        assert!([0.0, 0.2, 0.4].iter().all(|up| dark(&image, 1, *up)));
        // the last bit under the edge is seen from above, and the rest has nothing over it
        assert!([0.5, 0.55, 0.8, 1.0].iter().all(|up| !dark(&image, 1, *up)));
        // the other part is somewhere else
        assert!([0.0, 0.5, 1.0].iter().all(|up| !dark(&image, 2, *up)));
        assert!(image.px.chunks(4).all(|p| p[0] == 255 && p[3] == 255));
        assert!(hidden[0] > 25 * 8 && hidden[0] < 25 * 11 && hidden[1] == 0, "{hidden:?}");
        // the legs are in the blue
        let (image, _) = mask(&cloth(&tube(0.07, 1.9, 2.5)), [&arm, &leg]);
        assert!(dark(&image, 2, 0.2) && !dark(&image, 2, 0.8) && !dark(&image, 1, 0.2));
    }

    #[test]
    fn skin_that_sticks_out_of_the_cloth_is_hidden() {
        let (arm, leg) = (tube(0.05, 0.0, 1.0), tube(0.05, 2.0, 3.0));
        // 1 cm under the skin: nothing is over it
        let (image, _) = mask(&cloth(&tube(0.04, -0.1, 0.5)), [&arm, &leg]);
        assert!(dark(&image, 1, 0.2) && !dark(&image, 1, 0.8));
        // what is deeper than half of it is the other side's
        let (image, hidden) = mask(&cloth(&tube(0.002, -0.1, 0.5)), [&arm, &leg]);
        assert!(!dark(&image, 1, 0.2) && hidden == [0, 0]);
        // and what is far off is no cover
        let (_, hidden) = mask(&cloth(&tube(0.4, -0.1, 0.5)), [&arm, &leg]);
        assert_eq!(hidden, [0, 0]);
    }

    /// The pixels where no skin is get what is closest to them.
    #[test]
    fn the_empty_part_of_a_mask_follows_its_edge() {
        let skin = Skin { points: vec![[0.0; 3]; 6], normals: vec![[0.0; 3]; 6], places: vec![[0.0, 0.0], [0.2, 0.0], [0.0, 0.2], [0.9, 0.9], [0.99, 0.9], [0.9, 0.99]], triangles: vec![[0, 1, 2], [3, 4, 5]] };
        let dark = skin.paint(&[true, true, true, false, false, false]);
        let at = |x: usize, y: usize| dark[y * SIDE + x];
        assert!(at(5, 5) && at(60, 60) && !at(235, 235) && !at(255, 255) && !at(200, 200));
        // one corner that is seen keeps the whole triangle, and where two lie on each other the one that is seen wins
        assert!(skin.paint(&[true, true, false, true, true, false]).iter().all(|d| !d));
        let over = Skin { triangles: vec![[0, 1, 2], [0, 1, 2], [3, 4, 5]], ..skin };
        assert!(over.paint(&[true; 6]).iter().all(|d| *d));
    }

    /// A finger smaller than a pixel lies in the place of the hip: it stays light when it is seen, and the hip goes when it is not.
    #[test]
    fn a_finger_in_the_place_of_the_hip_stays() {
        let hip = vec![[0.0, 0.0, 0.0], [0.05, 0.0, 0.0], [0.0, 0.05, 0.0], [0.05, 0.05, 0.0]];
        let mut places = vec![[0.2, 0.2], [0.4, 0.2], [0.2, 0.4], [0.4, 0.4]];
        // all of it between the middles of four pixels
        places.extend([[76.6, 76.6], [76.9, 76.6], [76.6, 76.9]].map(|p: [f64; 2]| p.map(|x| x / SIDE as f64)));
        let skin = |far: f64| Skin { points: hip.iter().copied().chain([[far, 0.0, 0.0], [far, 0.01, 0.0], [far, 0.0, 0.01]]).collect(), normals: vec![[0.0; 3]; 7], places: places.clone(), triangles: vec![[0, 1, 2], [1, 3, 2], [4, 5, 6]] };
        assert!(skin(0.5).covers(&[4, 5, 6]).is_empty());
        let finger = |far: f64, seen: bool| skin(far).paint(&[true, true, true, true, !seen, !seen, !seen])[76 * SIDE + 76];
        assert!(!finger(0.5, true) && finger(0.5, false));
        // next to it on the body it is the edge of the same skin, which the cloth over the hip hides
        assert!(finger(0.06, true));
    }

    #[test]
    fn a_way_finds_the_first_triangle() {
        let wall = |x: f64| [[x, -1.0, -1.0], [x, 1.0, -1.0], [x, 0.0, 1.0]];
        let near = Near::new(vec![wall(0.5), wall(0.2), wall(-0.3)]);
        let hit = |from: V3, to: V3, far: f64| near.hit(from, to, far).map(|d| (d * 1000.0).round());
        assert_eq!(hit([0.0; 3], [1.0, 0.0, 0.0], 1.0), Some(200.0));
        assert_eq!(hit([0.0; 3], [-1.0, 0.0, 0.0], 1.0), Some(300.0));
        assert_eq!(hit([0.3, 0.0, 0.0], [1.0, 0.0, 0.0], 1.0), Some(200.0));
        assert_eq!(hit([0.0; 3], [1.0, 0.0, 0.0], 0.1), None);
        // from outside the grid, along it and past it
        assert_eq!(hit([-3.0, 0.0, 0.0], [1.0, 0.0, 0.0], 5.0), Some(2700.0));
        assert_eq!(hit([0.0; 3], [0.0, 0.0, 1.0], 5.0), None);
        assert_eq!(hit([0.0, 5.0, 0.0], [1.0, 0.0, 0.0], 5.0), None);
        // nothing there at all
        assert_eq!(Near::new(Vec::new()).hit([0.0; 3], [1.0, 0.0, 0.0], 1.0), None);
    }

    /// A skin needs its third UV set.
    #[test]
    fn a_skin_without_a_place_in_a_mask_is_refused() {
        let geometry = |more_uvs| Geometry { positions: vec![[0.0; 3]; 3], uvs: None, more_uvs, normals: vec![[0.0, 0.0, 1.0]; 3], indices: vec![0, 1, 2], shader: 0, joints: Vec::new(), weights: Vec::new() };
        let of = |more_uvs| Skin::new(&[Drawable { geometries: vec![geometry(more_uvs)], diffuse: Vec::new(), bump: Vec::new(), bones: Vec::new(), name: String::new() }]);
        assert!(of(vec![None, Some(vec![[0.5; 2]; 3])]).is_ok());
        assert!(of(vec![Some(vec![[0.5; 2]; 3])]).is_err());
        assert!(of(vec![None, Some(vec![[0.5; 2]; 2])]).is_err());
    }
}
