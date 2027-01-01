//! The numbers of a `.zsm` (src/cloth.rs) written back in place from its JSON: how heavy each point of a cloth, a rope or a small rig
//! is, how long the lines between the points are at rest, how far a joint turns, and where the shapes are that cloth bumps into and how
//! big. The file keeps its size, and what nobody changed keeps its bytes.
//!
//! docs/FORMAT.md, "Moving cloth and hair (type 88)", has the numbers that follow a mass and a length.

use std::collections::BTreeMap;

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::Value;

use crate::clip::{f32_at, u16_at, u32_at};
use crate::cloth::{self, Asset, Kind, Particles};
use crate::matcher::{Step, changed, way};
use crate::psin::Dict;

/// Where the root has the points of the mesh, the coarse mesh and the ropes. A small rig has its bodies at the first.
const MESH: usize = 0x28;
const COARSE: usize = 0x2C8;
const ROPES: usize = 0x588;
/// In the points: the mass of all of them together.
const WEIGHT: usize = 0x118;
/// The largest number that 16 bits hold. A link that has it stays: how much larger the number was meant to be is not in the file.
const LARGEST: u16 = 0x7BFF;

/// A number that is to be changed. `of` is where the root has the points.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// The mass of all points together. Each point keeps its share.
    Weight { of: usize, to: f32 },
    Mass { of: usize, point: usize, to: f32 },
    /// The length of a link at rest, by its place in the JSON.
    Length { of: usize, link: usize, to: f32 },
    /// A number of a shape or a joint, by where its record has it.
    Number { record: usize, at: usize, to: f32 },
}

/// What goes back into a file of this kind, for a message.
fn takes(kind: &Kind) -> &'static str {
    match kind {
        Kind::Cloth(_) => "only `weight`, `mass` and the third number of a row of `lengths` go back into cloth",
        Kind::Rig(_) => "only `weight`, `mass`, `min` and `max` go back into a small rig",
        Kind::Shapes(_) => "only `centre`, `rotation` and `sizes` go back into these shapes",
        Kind::Hair(_) => "nothing goes back into hair",
        Kind::Solid(_) => "nothing goes back into a box",
    }
}

/// What the JSON changes in the file `d`.
pub fn edits(d: &[u8], virt: usize, text: &str) -> Result<Vec<Edit>> {
    let asset = cloth::read(d, virt)?;
    let old: Value = serde_json::from_str(&cloth::to_json(&asset, &Dict(&|_| None)))?;
    let new: Value = serde_json::from_str(text).context("this is not JSON, or it has a NaN or an infinite number")?;
    ensure!(new.is_object(), "this is not the JSON of a cloth file");
    let mut found = Vec::new();
    changed(&mut Vec::new(), &old, &new, &mut found).map_err(|e| {
        let said = e.to_string();
        // 0.19.0 and older wrote cloth without these
        if ["weight", "mass", "lengths"].iter().any(|k| said.ends_with(&format!("{k} is missing"))) {
            return anyhow!("{said}. vicerpf 0.19.0 and older left that out of the JSON: convert the entry again and make your change in the new JSON");
        }
        e
    })?;
    let mut out = Vec::new();
    for (path, v) in found {
        // a program that reads and writes JSON can move the last digit of a number, and that is no change
        let was = path.iter().try_fold(&old, |v, s| match s { Step::Key(k) => v.get(k.as_str()), Step::At(i) => v.get(*i) });
        if was.filter(|w| w.is_f64()).and_then(Value::as_f64).zip(v.as_f64()).is_some_and(|(a, b)| a as f32 == b as f32) {
            continue;
        }
        let to = || v.as_f64().map(|x| x as f32).filter(|x| x.is_finite()).with_context(|| format!("{}{v} where a number belongs", way(&path)));
        // the names and places on the way, whatever is before them
        let steps: Vec<(&str, usize)> = path.iter().map(|s| match s { Step::Key(k) => (k.as_str(), 0), Step::At(i) => ("", *i) }).collect();
        let (of, steps) = match (&asset.kind, &steps[..]) {
            (Kind::Cloth(_), [("mesh", _), rest @ ..]) => (MESH, rest),
            (Kind::Cloth(_), [("coarse", _), rest @ ..]) => (COARSE, rest),
            (Kind::Cloth(_), [("ropes", _), rest @ ..]) => (ROPES, rest),
            (_, all) => (MESH, all),
        };
        let edit = match (&asset.kind, steps) {
            (Kind::Cloth(_) | Kind::Rig(_), [("weight", _)]) => Edit::Weight { of, to: above(to()?, &path)? },
            (Kind::Cloth(_), [("mass", _), (_, point)]) | (Kind::Rig(_), [("bodies", _), (_, point), ("mass", _)]) => {
                let held = particles(&asset, of).is_some_and(|p| p.points[*point][3] == 0.0);
                ensure!(!held && !v.is_null(), "{}a point that is held has null and stays held, and one that moves cannot be held", way(&path));
                Edit::Mass { of, point: *point, to: above(to()?, &path)? }
            }
            (Kind::Cloth(_), [("lengths", _), (_, link), (_, 2)]) => Edit::Length { of, link: *link, to: above(to()?, &path)? },
            (Kind::Rig(_), [("joints", _), (_, record), (side @ ("min" | "max"), _), (_, k)]) => Edit::Number { record: *record, at: if *side == "min" { 0 } else { 0x10 } + 4 * k, to: to()? },
            (Kind::Shapes(_), [("shapes", _), (_, record), ("centre", _), (_, k)]) => Edit::Number { record: *record, at: 4 * k, to: to()? },
            (Kind::Shapes(_), [("shapes", _), (_, record), ("rotation", _), (_, k)]) => Edit::Number { record: *record, at: 0x10 + 4 * k, to: to()? },
            (Kind::Shapes(s), [("shapes", _), (_, record), ("sizes", _), (_, k)]) => {
                let used = match s.shapes[*record].kind { 1 | 4 => 3, 2 => 1, 3 => 2, _ => 0 };
                ensure!(used > 0, "{}how this kind of shape uses its sizes is not known, so they stay as they are", way(&path));
                ensure!(*k < used, "{}this shape has {used} size{}, and the rest is not used", way(&path), if used == 1 { "" } else { "s" });
                Edit::Number { record: *record, at: 0x50 + 4 * k, to: above(to()?, &path)? }
            }
            (Kind::Shapes(_), [("shapes", _), _, ("half", _), ..]) => bail!("{}`half` follows from `sizes`: change those", way(&path)),
            (kind, _) => bail!("{}this cannot be changed: {}", way(&path), takes(kind)),
        };
        out.push(edit);
    }
    Ok(out)
}

/// How many numbers of the file can be changed.
pub fn count(d: &[u8], virt: usize) -> Result<usize> {
    let points = |p: &Particles| p.points.len() + p.links.len();
    Ok(match &cloth::read(d, virt)?.kind {
        Kind::Cloth(c) => c.meshes.iter().map(|m| points(&m.particles)).sum::<usize>() + points(&c.ropes),
        Kind::Rig(r) => r.particles.points.len() + 6 * r.joints.len(),
        Kind::Shapes(s) => 10 * s.shapes.len(),
        Kind::Hair(_) | Kind::Solid(_) => 0,
    })
}

fn above(x: f32, path: &[Step]) -> Result<f32> {
    ensure!(x.is_normal() && x > 0.0 && (1.0 / x).is_normal(), "{}{x} is not a mass, a length or a size: it has to be above 0", way(path));
    Ok(x)
}

fn particles(a: &Asset, of: usize) -> Option<&Particles> {
    match &a.kind {
        Kind::Cloth(c) => Some(match of { MESH => &c.meshes[0].particles, COARSE => &c.meshes[1].particles, _ => &c.ropes }),
        Kind::Rig(r) if of == MESH => Some(&r.particles),
        _ => None,
    }
}

/// Where the pointer at `o` leads. `cloth::read` has seen that it leads into the file.
fn to(d: &[u8], o: usize) -> Result<usize> {
    (u32_at(d, o)? as usize).checked_sub(0x5000_0000).context("no pointer")
}

fn put(out: &mut [u8], o: usize, x: f32) {
    out[o..o + 4].copy_from_slice(&x.to_le_bytes());
}

/// One over a mass, so that it reads as that mass again where a number does.
fn inverse(mass: f32) -> f32 {
    let i = 1.0 / mass;
    [i, i.next_up(), i.next_down()].into_iter().find(|&i| 1.0 / i == mass).unwrap_or(i)
}

/// The file `d` with `edits` in it, as long as it was. Of two edits of one number the last one counts.
pub fn apply(d: &[u8], virt: usize, edits: &[Edit]) -> Result<Vec<u8>> {
    let asset = cloth::read(d, virt)?;
    let mut out = d.to_vec();
    for of in [MESH, COARSE, ROPES] {
        if let Some(p) = particles(&asset, of) {
            points(d, &mut out, p, of, matches!(asset.kind, Kind::Rig(_)), edits).with_context(|| match of { MESH => "the mesh or rig", COARSE => "the coarse mesh", _ => "the ropes" })?;
        }
    }
    let numbers: Vec<(usize, usize, f32)> = edits.iter().filter_map(|e| if let Edit::Number { record, at, to } = e { Some((*record, *at, *to)) } else { None }).collect();
    if !numbers.is_empty() {
        let (first, each) = if matches!(asset.kind, Kind::Shapes(_)) { (to(d, 0x30)?, 0x90) } else { (to(d, 0x180)?, 0x70) };
        numbers.iter().for_each(|&(record, at, x)| put(&mut out, first + record * each + at, x));
        for record in numbers.iter().map(|n| n.0).collect::<std::collections::BTreeSet<_>>() {
            let at = first + record * each;
            let touched = |from: usize, len: usize| numbers.iter().any(|n| n.0 == record && (from..from + len).contains(&n.1));
            match &asset.kind {
                Kind::Rig(_) => for k in 0..3 {
                    let (min, max) = (f32_at(&out, at + 4 * k)?, f32_at(&out, at + 0x10 + 4 * k)?);
                    ensure!(min <= max && min > -6.3 && max < 6.3, "joints/{record}: it turns from {min} to {max}, and an angle is in radians, from -6.3 to 6.3, with `min` not above `max`");
                },
                _ => {
                    let n = [0x10, 0x14, 0x18, 0x1C].iter().map(|o| f32_at(&out, at + o).map(|x| x * x)).sum::<Result<f32>>()?;
                    ensure!(!touched(0x10, 16) || (n - 1.0).abs() < 2e-3, "shapes/{record}/rotation: the squares of its four numbers add up to {n}, and a rotation needs 1");
                    if touched(0x50, 12) {
                        sizes(d, &mut out, at)?;
                    }
                }
            }
        }
    }
    cloth::read(&out, virt)?;
    Ok(out)
}

/// The box around a shape after its sizes, and for a capsule the third size, which is the two together in the files that have it.
fn sizes(d: &[u8], out: &mut [u8], at: usize) -> Result<()> {
    let size = |d: &[u8]| Ok::<_, anyhow::Error>([f32_at(d, at + 0x50)?, f32_at(d, at + 0x54)?, f32_at(d, at + 0x58)?]);
    let ([a, b, c], kind) = (size(out)?, u32_at(d, at + 0x80)?);
    let half = match kind {
        1 => [a, b, c],
        2 => [a; 3],
        3 => [a, a + b, a],
        _ => [a.max(b), a.max(b) + c, a.max(b)],
    };
    let [a0, b0, c0] = size(d)?;
    if kind == 3 && c0 == a0 + b0 {
        put(out, at + 0x58, a + b);
    }
    for (k, h) in half.iter().enumerate() {
        put(out, at + 0x60 + 4 * k, -h);
        put(out, at + 0x70 + 4 * k, *h);
    }
    Ok(())
}

/// The masses and lengths of one lot of points, with what follows from them: the second copy of each mass, the mass of all, and the
/// number of a link that goes with the root of its two masses over its length.
fn points(d: &[u8], out: &mut [u8], p: &Particles, of: usize, rig: bool, edits: &[Edit]) -> Result<()> {
    let (mut weight, mut masses, mut lengths) = (None, BTreeMap::new(), BTreeMap::new());
    for e in edits {
        match e {
            Edit::Weight { of: o, to } if *o == of => weight = Some(*to),
            Edit::Mass { of: o, point, to } if *o == of => drop(masses.insert(*point, *to)),
            Edit::Length { of: o, link, to } if *o == of => drop(lengths.insert(*link, *to)),
            _ => {}
        }
    }
    let mass = |i: usize| if p.points[i][3] > 0.0 { 1.0 / p.points[i][3] as f64 } else { 0.0 };
    let all: f64 = (0..p.points.len()).map(mass).sum();
    if let Some(to) = weight {
        ensure!(masses.is_empty(), "`weight` and `mass` are both changed: change one of them");
        ensure!(all > 0.0, "nothing of it moves, so it has no weight to change");
        masses = (0..p.points.len()).filter(|&i| p.points[i][3] > 0.0).map(|i| (i, (mass(i) * to as f64 / all) as f32)).collect();
        ensure!(masses.values().all(|m| m.is_normal() && (1.0 / m).is_normal()), "with a weight of {to} a point has no mass left, or too much");
    }
    if !masses.is_empty() {
        let first = to(d, of)?;
        let copy = match (rig, of) { (true, _) => None, (_, ROPES) => Some((to(d, 0x748)?, 6)), _ => Some((to(d, of + 0x260)?, 7)) };
        for (&i, &m) in &masses {
            ensure!(i < p.points.len() && p.points[i][3] > 0.0, "point {i} is held or not there");
            put(out, first + 16 * i + 12, inverse(m));
            if let Some((rows, row)) = copy {
                put(out, rows + 4 * (row * p.points.len().next_multiple_of(8) + i), inverse(m));
            }
        }
        let more: f64 = masses.iter().map(|(&i, &m)| m as f64 - mass(i)).sum();
        put(out, of + WEIGHT, weight.unwrap_or((p.weight as f64 + more) as f32));
    }
    let now = |i: u16| masses.get(&(i as usize)).map_or(mass(i as usize), |&m| m as f64);
    let first = if p.links.is_empty() { 0 } else { to(d, of + 0x10)? };
    // the file fills up its eights with links from 0 to 0
    let mut places = (first..).step_by(16).filter(|&at| u16_at(d, at).ok() != u16_at(d, at + 2).ok());
    for (i, &(a, b, rest)) in p.links.iter().enumerate() {
        let at = places.next().context("a link that is not there")?;
        let to = lengths.get(&i).copied().unwrap_or(rest);
        if to == rest && ![a, b].iter().any(|&x| masses.contains_key(&(x as usize))) {
            continue;
        }
        ensure!(rest > 0.0, "the link from {a} to {b} has the length {rest} in the game's file, so it stays as it is");
        put(out, at + 4, to);
        let old = u16_at(d, at + 12)?;
        let was = (mass(a as usize) + mass(b as usize)) / rest as f64;
        if old == 0 || old == LARGEST || was == 0.0 {
            continue;
        }
        let y = half::f16::from_bits(old).to_f64() * ((now(a) + now(b)) / to as f64 / was).sqrt();
        let y = half::f16::from_f64(y);
        ensure!(y.is_finite() && y.to_bits() != 0, "the link from {a} to {b} gets a number that the file has no room for: change its masses and its length less");
        out[at + 12..at + 14].copy_from_slice(&y.to_le_bytes());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloth::tests::{made_cloth, made_rig, made_shapes};
    use serde_json::json;

    fn json_of(d: &[u8]) -> Value {
        serde_json::from_str(&cloth::to_json(&cloth::read(d, d.len()).unwrap(), &Dict(&|_| None))).unwrap()
    }
    /// The file with its JSON changed, and that file's own JSON.
    fn with(d: &[u8], change: impl Fn(&mut Value)) -> Result<(Vec<u8>, Value)> {
        let mut v = json_of(d);
        change(&mut v);
        let out = apply(d, d.len(), &edits(d, d.len(), &v.to_string())?)?;
        assert_eq!(out.len(), d.len());
        let back = json_of(&out);
        Ok((out, back))
    }
    fn refused(d: &[u8], change: impl Fn(&mut Value)) -> String {
        format!("{:#}", with(d, change).unwrap_err())
    }
    /// The half beside the length of the link at `at`.
    fn y(d: &[u8], at: usize) -> f32 {
        half::f16::from_bits(u16_at(d, at + 12).unwrap()).to_f32()
    }

    #[test]
    fn an_unedited_file_keeps_its_bytes() {
        for d in [made_cloth(), made_rig(), made_shapes()] {
            assert_eq!(with(&d, |_| {}).unwrap().0, d);
        }
    }

    #[test]
    fn a_last_digit_that_moved_is_no_change() {
        let last = |v: &mut Value| *v = json!(v.as_f64().unwrap().next_up());
        let (out, _) = with(&made_shapes(), |v| (last(&mut v["shapes"][1]["sizes"][1]), last(&mut v["shapes"][1]["half"][0])).1).unwrap();
        assert_eq!(out, made_shapes());
    }

    #[test]
    fn a_mass_brings_what_follows_from_it() {
        let d = made_cloth();
        for (part, of) in [("mesh", MESH), ("coarse", COARSE)] {
            // 1 is held and 2 and 3 have a mass of 0.5
            assert_eq!((&json_of(&d)[part]["weight"], &json_of(&d)[part]["mass"]), (&json!(1.0), &json!([null, null, 0.5, 0.5])));
            let (out, v) = with(&d, |v| v[part]["mass"][2] = json!(2.0)).unwrap();
            assert_eq!((&v[part]["weight"], &v[part]["mass"]), (&json!(2.5), &json!([null, null, 2.0, 0.5])));
            // the links are 0-1, 2-3, then six that fill up, then 1-2 and 3-0. 100 goes with the root of the masses
            let links = to(&d, of + 0x10).unwrap();
            assert_eq!([0, 1, 8, 9].map(|k| y(&d, links + 16 * k)), [100.0; 4]);
            let got = [0, 1, 8, 9].map(|k| y(&out, links + 16 * k));
            assert!(got[0] == 100.0 && (got[1] - 158.1).abs() < 0.2 && got[2] == 200.0 && got[3] == 100.0, "{got:?}");
            // the mass, its copy, the weight and two links have changed, and nothing else
            let copy = to(&d, of + 0x260).unwrap() + 4 * (7 * 8 + 2);
            let may = [to(&d, of).unwrap() + 44, copy, of + WEIGHT, links + 16 + 12, links + 128 + 12];
            assert!((0..d.len()).filter(|&i| d[i] != out[i]).all(|i| may.iter().any(|m| (*m..m + 4).contains(&i))));
            assert_eq!((f32_at(&out, copy).unwrap(), f32_at(&out, may[0]).unwrap()), (0.5, 0.5));
        }
    }

    #[test]
    fn a_weight_scales_every_mass() {
        let (out, v) = with(&made_cloth(), |v| v["mesh"]["weight"] = json!(4.0)).unwrap();
        assert_eq!((&v["mesh"]["weight"], &v["mesh"]["mass"], &v["coarse"]["weight"]), (&json!(4.0), &json!([null, null, 2.0, 2.0]), &json!(1.0)));
        assert_eq!(y(&out, to(&out, MESH + 0x10).unwrap() + 16), 200.0);
        let (out, v) = with(&made_cloth(), |v| v["ropes"]["weight"] = json!(12.0)).unwrap();
        assert_eq!((&v["ropes"]["weight"], &v["ropes"]["mass"]), (&json!(12.0), &json!([null, 4.0, 8.0])));
        assert_eq!(f32_at(&out, to(&out, 0x748).unwrap() + 4 * (6 * 8 + 2)).unwrap(), 0.125);
        let (out, v) = with(&made_rig(), |v| v["weight"] = json!(6.0)).unwrap();
        assert_eq!((&v["bodies"][0]["mass"], &v["bodies"][1]["mass"]), (&json!(2.0), &json!(4.0)));
        assert!((y(&out, to(&out, MESH + 0x10).unwrap()) - 141.4).abs() < 0.1);
    }

    #[test]
    fn a_length_and_the_angles_of_a_joint_go_back() {
        let (out, v) = with(&made_cloth(), |v| v["mesh"]["lengths"][2][2] = json!(0.25)).unwrap();
        assert_eq!(v["mesh"]["lengths"], json!([[0, 1, 1.0], [2, 3, 1.0], [1, 2, 0.25], [3, 0, 1.0]]));
        assert_eq!(y(&out, to(&out, MESH + 0x10).unwrap() + 128), 200.0);
        let (_, v) = with(&made_rig(), |v| v["joints"][0]["max"][1] = json!(0.75)).unwrap();
        assert_eq!(v["joints"][0], json!({ "bodies": [0, 1], "min": [-0.5, -0.5, -0.5], "max": [0.5, 0.75, 0.5] }));
        assert_eq!(refused(&made_rig(), |v| v["joints"][0]["max"][1] = json!(-1.0)), "joints/0: it turns from -0.5 to -1, and an angle is in radians, from -6.3 to 6.3, with `min` not above `max`");
    }

    #[test]
    fn the_box_of_a_shape_follows_its_sizes() {
        let (_, v) = with(&made_shapes(), |v| {
            v["shapes"][0]["sizes"][1] = json!(5.0);
            v["shapes"][1]["sizes"][0] = json!(0.75);
            v["shapes"][1]["centre"][2] = json!(-4.5);
            v["shapes"][1]["rotation"] = json!([0.0, 0.0, 0.0, 1.0]);
        }).unwrap();
        assert_eq!((&v["shapes"][0]["half"], &v["shapes"][1]["half"]), (&json!([1.0, 5.0, 3.0]), &json!([0.75, 1.75, 0.75])));
        assert_eq!((&v["shapes"][1]["centre"], &v["shapes"][1]["rotation"]), (&json!([10.0, 0.0, -4.5]), &json!([0.0, 0.0, 0.0, 1.0])));
        assert_eq!(refused(&made_shapes(), |v| v["shapes"][0]["rotation"][3] = json!(5.0)), "shapes/0/rotation: the squares of its four numbers add up to 25.5, and a rotation needs 1");
        assert_eq!(refused(&made_shapes(), |v| v["shapes"][1]["sizes"][2] = json!(5.0)), "shapes/1/sizes/2: this shape has 2 sizes, and the rest is not used");
        assert_eq!(refused(&made_shapes(), |v| v["shapes"][1]["half"][0] = json!(5.0)), "shapes/1/half/0: `half` follows from `sizes`: change those");
    }

    #[test]
    fn the_rest_is_refused_by_its_place() {
        let d = made_cloth();
        let only = "this cannot be changed: only `weight`, `mass` and the third number of a row of `lengths` go back into cloth";
        assert_eq!(refused(&d, |v| v["mesh"]["faces"] = json!(2)), format!("mesh/faces: {only}"));
        assert_eq!(refused(&d, |v| v["mesh"]["lengths"][1][0] = json!(1)), format!("mesh/lengths/1/0: {only}"));
        assert_eq!(refused(&d, |v| v["+1C"] = json!("0x00000001")), format!("+1C: {only}"));
        assert!(refused(&d, |v| v["mesh"]["mass"][0] = json!(1.0)).starts_with("mesh/mass/0: a point that is held"));
        assert!(refused(&d, |v| v["mesh"]["mass"][2] = Value::Null).starts_with("mesh/mass/2: a point that is held"));
        assert_eq!(refused(&d, |v| v["mesh"]["mass"][2] = json!(0)), "mesh/mass/2: 0 is not a mass, a length or a size: it has to be above 0");
        assert_eq!(refused(&d, |v| v["mesh"]["mass"][2] = json!("heavy")), "mesh/mass/2: \"heavy\" where a number belongs");
        assert!(refused(&d, |v| drop(v["mesh"]["mass"].as_array_mut().unwrap().pop())).starts_with("mesh/mass: a list of 3 where the game's file has 4"));
        assert!(refused(&d, |v| (v["mesh"]["mass"][2], v["mesh"]["weight"]) = (json!(3), json!(9))).ends_with("`weight` and `mass` are both changed: change one of them"));
        assert!(refused(&d, |v| v["mesh"]["mass"][2] = json!(1e9)).contains("no room for"));
        assert_eq!(refused(&made_rig(), |v| v["bodies"][0]["place"][0] = json!(9)), "bodies/0/place/0: this cannot be changed: only `weight`, `mass`, `min` and `max` go back into a small rig");
    }

    /// The JSON of 0.19.0 had none of the numbers that go back.
    #[test]
    fn json_of_an_older_version_says_what_to_do() {
        let older = |v: &mut Value, parts: &[&str]| {
            for part in parts {
                let o = if part.is_empty() { &mut *v } else { &mut v[*part] }.as_object_mut().unwrap();
                assert!(["weight", "mass", "lengths"].map(|k| o.remove(k).is_some()).contains(&true));
            }
        };
        let does = "is missing. vicerpf 0.19.0 and older left that out of the JSON: convert the entry again and make your change in the new JSON";
        for (d, parts) in [(made_cloth(), &["mesh", "coarse", "ropes"][..]), (made_rig(), &[""])] {
            let said = refused(&d, |v| older(v, parts));
            assert!(said.ends_with(does), "{said}");
        }
        // anything else that is gone wasn't left out by an older version
        assert_eq!(refused(&made_cloth(), |v| drop(v["mesh"].as_object_mut().unwrap().remove("faces"))), "mesh: faces is missing");
    }

    /// Every `.zsm`: unedited it gives its own bytes, and with one number of each sort changed only the bytes that belong to it have
    /// changed, and the file reads with the change. Counts too how often the number of a link goes with its masses and its length.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_cloth_file_goes_back() {
        let counts = std::sync::Mutex::new(BTreeMap::<String, u64>::new());
        crate::tests::every(&["sm"], |_, d, virt| {
            let a = cloth::read(d, virt)?;
            let text = cloth::to_json(&a, &Dict(&|_| None));
            ensure!(edits(d, virt, &text)?.is_empty() && apply(d, virt, &[])? == d, "an unedited JSON gives other bytes");
            let v: Value = serde_json::from_str(&text)?;
            let mut mine: Vec<String> = vec![];
            // the changes: the way to a number and what it becomes
            let mut ways: Vec<(&str, String, f32)> = vec![];
            let mut say = |what: &'static str, way: String, k: f64| {
                if let Some(x) = v.pointer(&way).and_then(Value::as_f64) {
                    ways.push((what, way, (x * k) as f32));
                }
            };
            for part in ["/mesh", "/coarse", "/ropes", ""] {
                say("weight", format!("{part}/weight"), 1.5);
                let n = v.pointer(&format!("{part}/mass")).and_then(Value::as_array).map_or(0, Vec::len);
                (0..n).rev().find(|i| !v.pointer(&format!("{part}/mass/{i}")).unwrap().is_null()).into_iter().for_each(|i| say("mass", format!("{part}/mass/{i}"), 2.0));
                let n = v.pointer(&format!("{part}/lengths")).and_then(Value::as_array).map_or(0, Vec::len);
                say("length", format!("{part}/lengths/{}/2", n / 2), 0.9);
            }
            say("body mass", "/bodies/0/mass".into(), 2.0);
            say("angle", "/joints/0/max/0".into(), 1.0);
            if let Kind::Shapes(s) = &a.kind {
                for i in 0..s.shapes.len() {
                    say("centre", format!("/shapes/{i}/centre/0"), 1.1);
                    if (1..5).contains(&s.shapes[i].kind) {
                        say("size", format!("/shapes/{i}/sizes/0"), 1.1);
                    }
                }
            }
            for (what, way, to) in ways {
                let mut new = v.clone();
                let to = if what == "angle" { v["joints"][0]["max"][0].as_f64().unwrap() as f32 + 0.01 } else { to };
                *new.pointer_mut(&way).unwrap() = json!(to);
                if v.pointer(&way).and_then(Value::as_f64) == Some(to as f64) {
                    mine.push(format!("{what}, 0"));
                    continue;
                }
                if what == "size" && to < 0.0 {
                    ensure!(edits(d, virt, &new.to_string()).is_err(), "{way}: {to} was taken");
                    mine.push("size, refused: below 0 in the game's file".into());
                    continue;
                }
                let e = edits(d, virt, &new.to_string()).with_context(|| way.clone())?;
                let out = match apply(d, virt, &e) {
                    Ok(o) => o,
                    Err(err) => {
                        mine.push(format!("{what}, refused: {}", format!("{err:#}").split(" gets ").last().unwrap_or_default()));
                        continue;
                    }
                };
                let back: Value = serde_json::from_str(&cloth::to_json(&cloth::read(&out, virt)?, &Dict(&|_| None)))?;
                let near = |a: &Value, b: f64| a.as_f64().is_some_and(|a| (a - b).abs() <= 2e-7 * b.abs());
                ensure!(out.len() == d.len() && near(back.pointer(&way).unwrap(), to as f64), "{way}: {to} reads as {}", back.pointer(&way).unwrap());
                // what else reads as something new
                let mut others = vec![];
                changed(&mut vec![], &v, &back, &mut others)?;
                let of = |s: &str| way.rsplit_once(s).map(|x| x.0).unwrap_or_default().trim_start_matches('/').to_string();
                for (p, x) in &others {
                    let p = super::way(p).trim_end_matches(": ").to_string();
                    let fine = match what {
                        "weight" => p.starts_with(&of("weight")) && (p.contains("mass") || p.ends_with("weight")),
                        "mass" | "body mass" => p == way[1..] || p == "weight" || p == format!("{}weight", of("mass")),
                        "size" => p.starts_with(&of("sizes")) && (p.contains("half") || p.contains("sizes")),
                        _ => p == way[1..],
                    };
                    ensure!(fine, "{way} has changed {p} to {x}");
                }
                let bytes = (0..d.len()).filter(|&i| d[i] != out[i]).count();
                ensure!(what == "weight" || bytes <= 24 + 2 * 64, "{way} has changed {bytes} bytes");
                mine.push(what.to_string());
            }
            // the law of the links, in the file as it is
            for of in [MESH, COARSE, ROPES] {
                let Some(p) = particles(&a, of).filter(|p| !p.points.is_empty()) else { continue };
                let what = if matches!(a.kind, Kind::Rig(_)) { "rig" } else if of == ROPES { "ropes" } else { "mesh" };
                let mass = |i: u16| if p.points[i as usize][3] > 0.0 { 1.0 / p.points[i as usize][3] as f64 } else { 0.0 };
                let all: f64 = (0..p.points.len()).map(|i| mass(i as u16)).sum();
                mine.push(format!("{what}: weight is {}the sum", if (p.weight as f64 - all).abs() <= 1e-3 * all { "" } else { "not " }));
                let mut groups = BTreeMap::<(u16, bool), (f64, f64)>::new();
                let first = if p.links.is_empty() { 0 } else { to(d, of + 0x10)? };
                for (at, &(a, b, rest)) in (first..).step_by(16).filter(|&at| u16_at(d, at).ok() != u16_at(d, at + 2).ok()).zip(&p.links) {
                    let (half, class) = (u16_at(d, at + 12)?, u16_at(d, at + 14)?);
                    let m = mass(a) + mass(b);
                    if rest <= 0.0 || half == 0 || half == LARGEST || m == 0.0 {
                        mine.push(format!("{what}: links with {}", if rest <= 0.0 { "no length" } else if m == 0.0 { "two held ends" } else if half == 0 { "0" } else { "the largest number" }));
                        continue;
                    }
                    let c = half::f16::from_bits(half).to_f64() / (m / rest as f64).sqrt();
                    let held = mass(a) == 0.0 || mass(b) == 0.0;
                    let g = groups.entry((class, held)).or_insert((f64::MAX, 0.0));
                    *g = (g.0.min(c), g.1.max(c));
                }
                for ((class, held), g) in &groups {
                    let end = if *held { "one held end" } else { "two free ends" };
                    mine.push(format!("{what}: {end}: {}", if g.1 <= g.0 * 1.005 { "one constant" } else { "no constant" }));
                    if let (true, Some(f)) = (*held, groups.get(&(*class, false))) {
                        mine.push(format!("{what}: held and free: {}", if g.1.max(f.1) <= g.0.min(f.0) * 1.005 { "one constant" } else { "no constant" }));
                    }
                }
            }
            let mut all = counts.lock().unwrap();
            mine.into_iter().for_each(|k| *all.entry(k).or_default() += 1);
            Ok(())
        });
        counts.into_inner().unwrap().iter().for_each(|(k, n)| println!("PASS {k}: {n}"));
    }
}
