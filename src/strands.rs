//! A person's hair, brows, lashes and beard for the player's model. The models the kits give for them are only stand-ins: the game draws
//! the strands of `.zsm` files (src/cloth.rs), which `characters_secondary_motion_asset_map` ties to those models. Their colour is in the
//! kit as the name of a preset of `hair_color_presets_database`, whose colours are in `hair_color_database`.
//!
//! shortcut: a file has a few hundred strands and says how many hairs go in each triangle of three, at places that were not found. So
//! these are evenly spread ones of our own, as many as the file says. Past `MOST` fewer are drawn, each as wide as those it stands for:
//! as much of the skin is covered.

use crate::cloth::{self, Hair, Kind};
use crate::model::{Bone, Drawable, Geometry, Stores};
use crate::{catalog, tint, Ctx};
use anyhow::{Context, Result};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;
use vicerpf_core::hash::{joaat, name64};

/// The most points the hairs of one file get together.
const MOST: usize = 400_000;
/// How far a hair may be from its strands, in metres, to get fewer points than they have.
const STRAY: f32 = 0.0005;
/// How wide a hair is, in metres. In the game's `hair_material_database` the materials of a person's hair have a `Thickness` of 0.00025 as
/// a rule (0.00024 for a beard, brows and lashes) and a curve that is at 0.96 of it along the hair and at half at the tip. It is
/// the whole width: the game's `VS_HairStrandGeometry` puts half of it on each side. Which material a hair has was not found.
const WIDE: f32 = 0.00024;
/// How many colours a hair's picture has from root to tip.
const STEPS: usize = 64;

type V = [f32; 3];

fn sub(a: V, b: V) -> V {
    [0, 1, 2].map(|k| a[k] - b[k])
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn unit(a: V) -> Option<V> {
    let long = a.iter().map(|c| c * c).sum::<f32>().sqrt();
    (long > 1e-9).then(|| a.map(|c| c / long))
}

/// Which of its strands' points a hair has when it has `n`.
fn kept(each: usize, n: usize) -> Vec<usize> {
    (0..n).map(|i| (i * (each - 1) + (n - 1) / 2) / (n - 1)).collect()
}

/// How many points a hair of `h` needs to follow its strands: with fewer, more than one strand in twenty would stray. Three or more, for
/// the tip to be narrower.
fn enough(h: &Hair) -> usize {
    let strays = |s: &[V], at: &[usize]| {
        at.windows(2).any(|w| {
            let (a, b) = (s[w[0]], s[w[1]]);
            (w[0] + 1..w[1]).any(|i| {
                let part = (i - w[0]) as f32 / (w[1] - w[0]) as f32;
                (0..3).map(|k| (a[k] + (b[k] - a[k]) * part - s[i][k]).powi(2)).sum::<f32>() > STRAY * STRAY
            })
        })
    };
    let strands = h.points.len() / h.each;
    (3..h.each).find(|&n| {
        let at = kept(h.each, n);
        20 * h.points.chunks_exact(h.each).filter(|s| strays(s, &at)).count() <= strands
    }).unwrap_or(h.each)
}

/// The triangles of `h`, and of each strand one that it is in. Strands that stand alone, like lashes, are in no real triangles: their file
/// only puts each with the next two of its list, so the last of one eye with the first of the other. They get the two nearest to them.
fn triangles(h: &Hair) -> (Cow<'_, [[u16; 3]]>, Cow<'_, [u32]>) {
    let strands = h.points.len() / h.each;
    let listed = h.triangles.len() == strands && h.triangles.iter().enumerate().all(|(i, t)| (0..3).all(|k| t[k] as usize == (i + k) % strands));
    // the game has 489 at most in such a file: a broken one with far more would take too long
    if !listed || !(4..=4096).contains(&strands) {
        return (Cow::Borrowed(&h.triangles), Cow::Borrowed(&h.within));
    }
    let nearest = |i: usize| {
        let mut two = [(f32::INFINITY, i); 2];
        for s in (0..strands).filter(|&s| s != i) {
            let far = sub(h.points[s * h.each], h.points[i * h.each]).iter().map(|c| c * c).sum::<f32>();
            if far < two[0].0 {
                two = [(far, s), two[0]];
            } else if far < two[1].0 {
                two[1] = (far, s);
            }
        }
        [i, two[0].1, two[1].1].map(|s| s as u16)
    };
    ((0..strands).map(nearest).collect(), (0..strands as u32).collect())
}

/// The hairs of `h` as strips of `n` points, in the space of the ped: `u` is the middle of its material's column of the picture, of four,
/// and `v` how far along the hair it is.
fn strips(h: &Hair, n: usize) -> Geometry {
    let strand = |s: u16| &h.points[s as usize * h.each..][..h.each];
    let (triangles, within) = triangles(h);
    // three strands and how many hairs between them, and for those around one strand which of the three it is
    let around = h.around.iter().map(|&n| n as usize).sum::<usize>();
    let of_strands = around == h.hairs[1];
    let between = triangles.iter().zip(&h.fill).map(|(t, f)| (*t, None, f[0] as usize + if of_strands { 0 } else { f[1] as usize }));
    let close = h.around.iter().enumerate().filter(|_| of_strands).filter_map(|(s, &n)| {
        let t = *triangles.get(*within.get(s)? as usize)?;
        Some((t, Some(t.iter().position(|&x| x as usize == s)?), n as usize))
    });
    let all: Vec<_> = between.chain(close).collect();
    let total: usize = all.iter().map(|a| a.2).sum();
    let every = (total * n).div_ceil(MOST).max(1);
    let wide = WIDE * every as f32;
    let at = kept(h.each, n);
    // which way is out: at each point of a strand across its triangles, whose corners go round clockwise when seen from outside, or for
    // locks of three strands away from their middle
    let locks = triangles.len() * 3 == h.points.len() / h.each;
    let middle: V = [0, 1, 2].map(|k| h.points.iter().map(|p| p[k]).sum::<f32>() / h.points.len() as f32);
    let mut out_of = vec![[0.0f32; 3]; h.points.len()];
    for t in triangles.iter().filter(|_| !locks) {
        for i in 0..h.each {
            let [a, b, c] = t.map(|s| strand(s)[i]);
            if let Some(n) = unit(cross(sub(c, a), sub(b, a))) {
                for s in t {
                    let o = &mut out_of[*s as usize * h.each + i];
                    *o = [0, 1, 2].map(|k| o[k] + n[k]);
                }
            }
        }
    }
    let mut g = Geometry { positions: vec![], uvs: Some(vec![]), more_uvs: vec![], normals: vec![], indices: vec![], shader: 0, joints: vec![], weights: vec![] };
    let mut count = 0usize;
    // the same places each time
    let mut seed = 0x9E37_79B9u32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    for (t, near, hairs) in all {
        for _ in 0..hairs {
            count += 1;
            if !(count - 1).is_multiple_of(every) {
                continue;
            }
            let (a, b) = (random().sqrt(), random());
            let mut share = [1.0 - a, a * (1.0 - b), a * b];
            if let Some(s) = near {
                let most = (0..3).max_by(|&x, &y| share[x].total_cmp(&share[y])).unwrap_or(0);
                share.swap(s, most);
            }
            let mix = |of: &dyn Fn(u16) -> V| -> V { [0, 1, 2].map(|k| (0..3).map(|c| of(t[c])[k] * share[c]).sum()) };
            let line: Vec<V> = at.iter().map(|&i| mix(&|s| strand(s)[i])).collect();
            let main = t[(0..3).max_by(|&x, &y| share[x].total_cmp(&share[y])).unwrap_or(0)] as usize;
            let whole = random() * 255.0;
            let material = h.shares[main].iter().position(|&s| whole <= s as f32 && s > 0).unwrap_or(3);
            let (first, mut side, mut normal) = (g.positions.len() as u32, [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]);
            for (i, &p) in line.iter().enumerate() {
                let along = sub(line[(i + 1).min(n - 1)], line[i.saturating_sub(1)]);
                let out = if locks { sub(p, middle) } else { mix(&|s| out_of[s as usize * h.each + at[i]]) };
                side = unit(cross(along, out)).unwrap_or(side);
                normal = unit(cross(side, along)).unwrap_or(normal);
                // half as wide at the tip
                let part = i as f32 / (n - 1) as f32;
                let half = side.map(|c| c * wide * if i + 1 == n { 0.25 } else { 0.5 });
                g.positions.extend([sub(p, half), [0, 1, 2].map(|k| p[k] + half[k])]);
                g.uvs.iter_mut().for_each(|u| u.extend([[(material as f32 + 0.5) / 4.0, (0.5 + part * (STEPS - 1) as f32) / STEPS as f32]; 2]));
                g.normals.extend([normal; 2]);
                g.joints.extend([h.joints[main].map(u16::from); 2]);
                g.weights.extend([h.weights[main]; 2]);
                if i > 0 {
                    let v = first + 2 * i as u32;
                    g.indices.extend([v - 2, v - 1, v, v, v - 1, v + 1]);
                }
            }
        }
    }
    g
}

/// Takes the hairs out of `g`, of `points` points each, that grow on skin the clothes hide: whose root is closer to a point of `under`
/// than to one of `seen`. They would come through the clothes. Returns the indices of what it took out.
pub(crate) fn shave(g: &mut Geometry, points: usize, under: &[V], seen: &[V]) -> Vec<u32> {
    if under.is_empty() {
        return Vec::new();
    }
    let near = |to: &[V], p: V| to.iter().map(|&q| sub(p, q).iter().map(|c| c * c).sum::<f32>()).fold(f32::INFINITY, f32::min);
    let (positions, each) = (&g.positions, 2 * points);
    let hidden: Vec<bool> = positions.chunks_exact(each).map(|h| near(under, h[0]) < near(seen, h[0])).collect();
    crate::model::take_out(g, |t| hidden[t[0] as usize / each])
}

/// The pictures of the presets, a column for each of the four materials a hair can have and from root to tip downwards, by the joaat of the
/// presets' names.
fn colours(presets: &str, colours: &str) -> Result<HashMap<u32, Vec<[u8; 4]>>> {
    let doc = roxmltree::Document::parse(colours).context("the hair colours' XML")?;
    let of: HashMap<&str, _> = doc.descendants().filter(|n| n.has_tag_name("Item")).filter_map(|n| Some((n.attribute("key")?, n))).collect();
    let doc = roxmltree::Document::parse(presets).context("the hair colour presets' XML")?;
    let mut out = HashMap::new();
    for p in doc.descendants().filter(|n| n.has_tag_name("Item")) {
        let Some(name) = p.attribute("key") else { continue };
        let names = p.children().find(|c| c.has_tag_name("Colors")).into_iter().flat_map(|c| c.children().filter(|i| i.is_element())).filter_map(|i| i.text());
        let four: Vec<_> = names.filter_map(|n| gradient(*of.get(n.trim())?)).collect();
        if four.len() == 4 {
            out.insert(joaat(name), (0..STEPS).flat_map(|s| four.iter().map(move |c| c[s])).collect());
        }
    }
    Ok(out)
}

/// A colour's four, `Color0` at the root to `Color3` at the tip, in `STEPS` steps. Three Bezier curves end to end say how far from the
/// first to the last a place along the hair is: what they are for is read from their numbers (0, 0 to 1, 1), not from the game's code.
fn gradient(n: roxmltree::Node) -> Option<Vec<[u8; 4]>> {
    let child = |tag: &str| n.children().find(|c| c.has_tag_name(tag));
    let number = |t: &str| t.rsplit(':').next()?.parse::<f32>().ok();
    let mut four = [[0.0f32; 3]; 4];
    for (i, c) in four.iter_mut().enumerate() {
        let e = child(&format!("Color{i}"))?;
        *c = [number(e.attribute("x")?)?, number(e.attribute("y")?)?, number(e.attribute("z")?)?];
    }
    let bytes: Vec<u8> = child("ColorBezierPoints")?.descendants().find(|c| c.has_tag_name("rbf-bytes"))?.text()?.split_whitespace().filter_map(|b| u8::from_str_radix(b, 16).ok()).collect();
    let at: Vec<[f32; 2]> = bytes.chunks_exact(8).map(|b| [f32::from_le_bytes([b[0], b[1], b[2], b[3]]), f32::from_le_bytes([b[4], b[5], b[6], b[7]])]).collect();
    if at.len() < 10 {
        return None;
    }
    let curve = |x: f32| -> f32 {
        let Some(c) = (0..3).map(|i| &at[3 * i..3 * i + 4]).find(|c| x <= c[3][0]) else { return at[9][1] };
        let point = |t: f32, k: usize| {
            let u = 1.0 - t;
            u * u * u * c[0][k] + 3.0 * u * u * t * c[1][k] + 3.0 * u * t * t * c[2][k] + t * t * t * c[3][k]
        };
        let (mut low, mut high) = (0.0f32, 1.0f32);
        for _ in 0..20 {
            let t = (low + high) / 2.0;
            if point(t, 0) < x { low = t } else { high = t }
        }
        point(high, 1)
    };
    Some((0..STEPS).map(|s| {
        let y = curve(s as f32 / (STEPS - 1) as f32).clamp(0.0, 1.0) * 3.0;
        let i = (y as usize).min(2);
        let c = [0, 1, 2].map(|k| ((four[i][k] + (four[i + 1][k] - four[i][k]) * (y - i as f32)).clamp(0.0, 1.0) * 255.0).round() as u8);
        [c[0], c[1], c[2], 255]
    }).collect())
}

/// The hair that goes with the stand-in models `hair` (name64, and the joaat of the colour preset of each), one drawable for each of
/// its files with the points of a hair when it is on the body and not the head, and the models it takes the place of. The colours go in `stores` as textures. A model whose colour is not found stays.
pub(crate) fn drawables(ctx: &Ctx, game: &Path, hair: &[(u64, u32)], stores: &mut Stores) -> Result<(Vec<(Drawable, Option<usize>)>, Vec<u64>)> {
    let pf = ctx.exe.platform;
    let (mut out, mut done) = (Vec::new(), Vec::new());
    if hair.is_empty() {
        return Ok((out, done));
    }
    let at = "packs/base/secondary_motion";
    let entry = |rest: &str| -> Result<Vec<u8>> {
        let (a, e) = catalog::open_top(ctx, game, "packs", &format!("{at}/{rest}"))?;
        a.read(&ctx.exe, &e.with_context(|| format!("{rest} is an archive, not an entry"))?)
    };
    let database = |name: &str| crate::rbf::to_xml(&entry(&format!("material_databases/{name}{}", pf.ext("mt")))?).with_context(|| name.to_string());
    let colours = colours(&database("hair_color_presets_database")?, &database("hair_color_database")?)?;
    let map = "characters_secondary_motion_asset_map";
    let models = cloth::read_models(&entry(&format!("{map}.rpf/{map}{}", pf.ext("smam")))?)?;
    let (files, _) = catalog::open_top(ctx, game, "packs", &format!("{at}/characters_secondary_motion.rpf"))?;
    for &(model, preset) in hair {
        let (Some(used), Some(colour)) = (models.iter().find(|u| u.model == model), colours.get(&preset)) else { continue };
        let picture = name64(&format!("hair colour {preset:08x}"));
        stores.make(picture, tint::png(4, STEPS as u32, &colour.concat())?);
        for &name in &used.others {
            let Some(e) = files.entries.iter().find(|e| e.name == name && e.virt > 0) else { continue };
            // one that does not read is left out, and the rest of the hair stays
            let h = match files.read(&ctx.exe, e).and_then(|d| cloth::read(&d, e.virt as usize)).map(|c| c.kind) {
                Ok(Kind::Hair(h)) => h,
                Ok(_) => continue,
                Err(err) => {
                    eprintln!("the hair {}: {err:#}: the ped comes out without it", ctx.name(e));
                    continue;
                }
            };
            let unit = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
            let bones = h.bones.iter().map(|&hash| Bone { name: String::new(), hash, parent: None, on: 0, translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], inverse_bind: unit }).collect();
            let points = enough(&h);
            let g = strips(&h, points);
            if !g.indices.is_empty() {
                let d = Drawable { geometries: vec![g], diffuse: vec![Some(picture)], bump: vec![None], bones, name: crate::safe(&ctx.name(e)) };
                out.push((d, (!h.on_head).then_some(points)));
                done.push(model);
            }
        }
    }
    Ok((out, done))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three strands of three points, 1 cm apart and 10 cm long, that a bone each moves.
    fn hair(fill: [u8; 2], around: [u8; 3], hairs: [usize; 2]) -> Hair {
        let points = [[0.0, 0.0], [0.01, 0.0], [0.0, 0.01]].iter().flat_map(|r| [0.0, 0.05, 0.1].map(|z| [r[0], r[1], z])).collect();
        Hair {
            each: 3, points, triangles: vec![[0, 1, 2]], parts: vec![], bones: vec![1, 2, 3], textures: [0; 3], follow: None, on_head: true,
            within: vec![0; 3], joints: [0, 1, 2].map(|j| [j, 0, 0, 0, 0, 0, 0, 0]).to_vec(), weights: vec![[255, 0, 0, 0, 0, 0, 0, 0]; 3], fill: vec![fill], around: around.to_vec(), hairs, shares: vec![[0, 128, 128, 255]; 3],
        }
    }

    #[test]
    fn hairs_lie_between_their_strands() {
        // 20 in the triangle, 4 around the last strand
        let g = strips(&hair([20, 9], [0, 0, 4], [20, 4]), 3);
        assert_eq!((g.positions.len(), g.indices.len(), g.joints.len(), g.weights.len()), (24 * 6, 24 * 12, 24 * 6, 24 * 6));
        for p in &g.positions {
            assert!(p[0] > -0.001 && p[1] > -0.001 && p[0] + p[1] < 0.0115 && (-0.001..0.101).contains(&p[2]), "{p:?}");
        }
        assert!(g.joints[20 * 6..].iter().all(|j| j[0] == 2) && g.joints[..20 * 6].iter().any(|j| j[0] != 2));
        // half of them in the second material and half in the last
        let u: Vec<f32> = g.uvs.as_ref().unwrap().iter().step_by(6).map(|u| u[0]).collect();
        assert!(u.iter().all(|u| [0.375, 0.875].contains(u)) && (6..=18).contains(&u.iter().filter(|u| **u == 0.375).count()), "{u:?}");
        // from the root to the tip, and narrower there
        let v = |i: usize| g.uvs.as_ref().unwrap()[i][1];
        assert!(v(0) < 0.01 && (v(2) - 0.5).abs() < 0.01 && v(4) > 0.99);
        let wide = |i: usize| sub(g.positions[i], g.positions[i + 1]).iter().map(|c| c * c).sum::<f32>().sqrt();
        assert!((wide(0) - WIDE).abs() < 1e-6 && (wide(4) - WIDE / 2.0).abs() < 1e-6);
        // the second number of the triangle, when the strands' own do not add up to what the file has
        assert_eq!(strips(&hair([20, 9], [0, 0, 4], [20, 9]), 3).positions.len(), 29 * 6);
    }

    /// Lashes: the list of strands goes from one eye to the other, and no hair lies between the two.
    #[test]
    fn lashes_stay_at_their_own_eye() {
        let mut h = hair([0, 2], [0; 3], [0, 20]);
        h.points = [-0.03f32, 0.03].iter().flat_map(|eye| (0..5).map(move |i| eye + 0.001 * i as f32)).flat_map(|x| [0.0, 0.005, 0.01].map(|z| [x, 0.0, z])).collect();
        h.triangles = (0..10).map(|i| [i, (i + 1) % 10, (i + 2) % 10]).collect();
        (h.within, h.fill, h.joints, h.weights, h.shares) = ((0..10).collect(), vec![[0, 2]; 10], vec![[0; 8]; 10], vec![[255, 0, 0, 0, 0, 0, 0, 0]; 10], vec![[255; 4]; 10]);
        // around the strands, and in the triangles when those do not add up
        for around in [2, 1] {
            h.around = vec![around; 10];
            let g = strips(&h, 3);
            assert_eq!(g.positions.len(), 20 * 6);
            for p in &g.positions {
                assert!((-0.0302..-0.0258).contains(&p[0]) || (0.0298..0.0342).contains(&p[0]), "{p:?}");
            }
        }
        // real triangles stay as they are
        h.triangles.swap(0, 1);
        assert_eq!(triangles(&h).0[..], h.triangles[..]);
    }

    /// Hairs that lie flat on the skin are lit as it is: the corners of their triangles go round clockwise when seen from outside.
    #[test]
    fn hairs_are_turned_out_of_the_skin() {
        let mut h = hair([20, 0], [0; 3], [20, 0]);
        // a fourth strand, in no triangle: three alone would be a lock
        h.points = [[0.0, 0.0], [0.0, 0.01], [0.01, 0.0], [0.01, 0.01]].iter().flat_map(|r| [0.0, 0.05, 0.1].map(|x| [r[0] + x, r[1], 0.0])).collect();
        for (t, out) in [([0, 1, 2], 1.0), ([0, 2, 1], -1.0)] {
            h.triangles = vec![t];
            assert!(strips(&h, 3).normals.iter().all(|n| (n[2] - out).abs() < 1e-5));
        }
    }

    /// A hair that grows where the clothes hide the skin goes, and one next to it stays.
    #[test]
    fn hairs_under_the_clothes_are_left_out() {
        let mut g = strips(&hair([20, 9], [0; 3], [20, 0]), 3);
        let all = g.indices.clone();
        shave(&mut g, 3, &[[0.01, 0.0, 0.0]], &[[0.0; 3], [0.0, 0.01, 0.0]]);
        let left: Vec<bool> = (0..20).map(|h| g.indices.iter().any(|&i| i as usize / 6 == h)).collect();
        for (h, left) in left.iter().enumerate() {
            let [x, y, _] = g.positions[6 * h];
            assert_eq!(*left, x <= 0.005 || y > x, "{x} {y}");
        }
        assert!(left.contains(&false) && left.contains(&true) && g.indices.len() == 12 * left.iter().filter(|l| **l).count());
        // nothing hidden, nothing taken
        g.indices.clone_from(&all);
        shave(&mut g, 3, &[], &[[0.0; 3]]);
        assert_eq!(g.indices, all);
    }

    /// A passer-by's head of hairs is drawn whole. More come out as fewer and wider ones, that cover as much.
    #[test]
    fn many_hairs_are_drawn_as_fewer() {
        for (triangles, every) in [(400, 1), (3200, 5)] {
            let mut h = hair([200, 0], [0; 3], [200 * triangles, 0]);
            h.triangles = vec![[0, 1, 2]; triangles];
            h.fill = vec![[200, 0]; triangles];
            let g = strips(&h, 3);
            assert_eq!(g.positions.len(), 200 * triangles / every * 6);
            let wide = sub(g.positions[0], g.positions[1]).iter().map(|c| c * c).sum::<f32>().sqrt();
            assert!((wide - every as f32 * WIDE).abs() < 1e-6, "{wide}");
        }
    }

    /// A straight hair gets three points and a bent one as many as it takes to follow its strands.
    #[test]
    fn a_hair_has_the_points_its_strands_need() {
        let mut h = hair([20, 0], [0; 3], [20, 0]);
        let of = |f: &dyn Fn(f32) -> f32| (0..3).flat_map(|s| (0..21).map(move |i| (s, i as f32 / 20.0))).map(|(s, z)| [0.01 * s as f32 + f(z), 0.0, 0.1 * z]).collect::<Vec<V>>();
        h.each = 21;
        h.points = of(&|_| 0.0);
        assert_eq!(enough(&h), 3);
        h.points = of(&|z| 0.02 * (z * 3.0).sin());
        let n = enough(&h);
        assert!((5..12).contains(&n), "{n}");
        // a jump in each piece
        h.points = of(&|z| if (z * 20.0).round() % 2.0 == 0.0 { 0.0 } else { 0.005 });
        assert_eq!(enough(&h), 21);
        assert_eq!(kept(21, 3), [0, 10, 20]);
    }

    #[test]
    fn a_preset_gives_its_four_colours_from_root_to_tip() {
        let colour = |name: &str, tip: &str| {
            // straight lines
            let points: String = (0..10).flat_map(|i| [i as f32 / 9.0; 2]).flat_map(f32::to_le_bytes).map(|b| format!("{b:02x} ")).collect();
            format!(r#"<Item key="{name}"><Color0 x="int:0" y="float:0.0" z="float:0.0"/><Color1 x="float:0.2" y="float:0.0" z="float:0.0"/><Color2 x="float:0.4" y="float:0.0" z="float:0.0"/><Color3 x="float:0.6" y="float:{tip}" z="float:0.0"/><ColorBezierPoints content="vector2_array"><rbf-bytes>{points}</rbf-bytes></ColorBezierPoints></Item>"#)
        };
        let all = format!("<rbf><Colors>{}{}</Colors></rbf>", colour("One", "0.0"), colour("Two", "1.0"));
        let presets = r#"<rbf><Presets><Item key="Grey_000"><Colors><Item>Two</Item><Item>One</Item><Item>One</Item><Item>One</Item></Colors></Item><Item key="Lost"><Colors><Item>Three</Item><Item>One</Item><Item>One</Item><Item>One</Item></Colors></Item></Presets></rbf>"#;
        let got = colours(presets, &all).unwrap();
        assert_eq!(got.len(), 1);
        let c = &got[&joaat("Grey_000")];
        assert_eq!((c.len(), c[0], c[4 * STEPS - 4], c[4 * STEPS - 1]), (4 * STEPS, [0, 0, 0, 255], [153, 255, 0, 255], [153, 0, 0, 255]));
        assert!((c[4 * 32][0] as i32 - 78).abs() <= 2 && c[4 * 32][1] == 0, "{:?}", c[4 * 32]);
    }
}
