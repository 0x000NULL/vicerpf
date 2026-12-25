//! Fragments (type 3, `.zft`): the pieces a prop, a vehicle or a ped is made of. Each piece has a bone, a weight, what
//! it takes to break it off and how far it turns or slides. The layout is in docs/FORMAT.md, "Type 3 (zft): the pieces".
//! The drawables of the same file are src/model.rs. Read only.

use crate::jointlimit::{self, Limit};
use crate::world::R;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write;

pub struct Fragment {
    pub name: String,
    /// The weight of all its pieces, in kg by the look of it. None when it has no pieces, only drawables.
    pub mass: Option<f32>,
    pub bones: Vec<Bone>,
    /// It has a second model for when it is damaged.
    pub damaged: bool,
    pub groups: Vec<Group>,
    /// Ties between two groups that need not be parent and child.
    pub links: Vec<[u16; 2]>,
    /// Shapes of their own on a bone. They are not pieces.
    pub shapes: Vec<BoneShape>,
}

pub struct Bone {
    pub name: String,
    hash: u32,
    /// Which axes it may turn round (the low 3 bits) and slide along (bits 4 to 6).
    free: u32,
}

/// What comes off in one piece.
pub struct Group {
    pub bone: usize,
    pub parent: Option<usize>,
    /// What it takes to break it off. None when it never does.
    pub strength: Option<f32>,
    /// The share of a force that goes on to its parent, and from the parent to it.
    pub pass: [f32; 2],
    pub health: f32,
    /// Damage below this does nothing.
    pub least_damage: f32,
    /// The number of its glass pane.
    pub pane: Option<u16>,
    pub joint: Joint,
    pub parts: Vec<Part>,
}

/// How a group moves on its parent. With none of them it is fixed until it breaks off.
#[derive(Default)]
pub struct Joint {
    pub turn: Option<Range>,
    pub slide: Option<Range>,
    pub swing: Option<Limit>,
}

/// The least and the most on X, Y and Z, and the axes that are free.
pub struct Range {
    pub axes: String,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

pub struct Part {
    /// 0 for a normal part. A part of state 1 is not in the whole object and its weight does not count.
    pub state: u8,
    pub mass: f32,
    pub rotation: [f32; 4],
    pub position: [f32; 3],
    pub shape: Shape,
    /// The columns and rows of a vehicle's window.
    pub window: Option<[u16; 2]>,
}

pub struct Shape {
    pub kind: u8,
    pub radius: f32,
    pub min: [f32; 3],
    pub max: [f32; 3],
}

pub struct BoneShape {
    pub bone: usize,
    pub rotation: [f32; 4],
    pub position: [f32; 3],
    pub shape: Shape,
}

fn quat(r: &R, o: usize) -> Result<[f32; 4]> {
    Ok([r.f32(o)?, r.f32(o + 4)?, r.f32(o + 8)?, r.f32(o + 12)?])
}

fn half(r: &R, o: usize) -> Result<f32> {
    Ok(half::f16::from_bits(r.u16(o)?).to_f32())
}

fn text(r: &R, o: usize) -> Result<String> {
    let b = r.d.get(o..).context("a name past the end")?;
    let n = b.iter().take(256).position(|&c| c == 0).context("a name of more than 255 bytes")?;
    Ok(std::str::from_utf8(&b[..n]).context("a name that is not text")?.to_string())
}

/// The `n` elements of `size` bytes that the pointer at `o` leads to. They are all there.
fn array(r: &R, o: usize, n: usize, size: usize, what: &str) -> Result<usize> {
    if n == 0 {
        return Ok(0);
    }
    let at = r.ptr(o)?.with_context(|| format!("{n} {what} that point nowhere"))?;
    r.bytes(at, n * size).with_context(|| format!("its {n} {what}"))?;
    Ok(at)
}

fn shape(r: &R, o: usize) -> Result<Shape> {
    let at = r.ptr(o)?.context("a part with no shape")?;
    Ok(Shape { kind: r.u8(at + 0x10)?, radius: r.f32(at + 0x14)?, min: r.f3(at + 0x30)?, max: r.f3(at + 0x20)? })
}

/// The bones of the first drawable, at `d`.
fn bones(r: &R, d: usize) -> Result<Vec<Bone>> {
    let Some(s) = r.ptr(d + 0x18)? else { return Ok(Vec::new()) };
    let n = r.u16(s + 0x6C)? as usize;
    let at = array(r, s + 0x28, n, 0x50, "bones")?;
    (at..at + 0x50 * n).step_by(0x50).map(|b| {
        let name = r.ptr(b + 0x30)?.context("a bone with no name")?;
        Ok(Bone { name: text(r, name)?, hash: r.u32(b + 0x1C)?, free: r.u32(b + 0x40)? })
    }).collect()
}

/// The joints of the drawable at `d`, by the hash of their bone.
fn joints(r: &R, d: usize, bones: &[Bone]) -> Result<HashMap<u32, Joint>> {
    let mut out: HashMap<u32, Joint> = HashMap::new();
    let Some(j) = r.ptr(d + 0x90)? else { return Ok(out) };
    let free: HashMap<u32, u32> = bones.iter().map(|b| (b.hash, b.free)).collect();
    let (n, size) = (r.u32(j + 0x1C)? as usize, 0x90);
    let first = array(r, j + 0x20, n, size, "ball joints")?;
    for i in 0..n {
        let l = jointlimit::limit(r.d, first + size * i).with_context(|| format!("ball joint {i}"))?;
        out.entry(l.bone).or_default().swing.get_or_insert(l);
    }
    for (o, first_axis, what) in [(0x2C, 0, "turn limits"), (0x3C, 4, "slide limits")] {
        let n = r.u32(j + o)? as usize;
        let at = array(r, j + o + 4, n, 0x30, what)?;
        for e in (0..n).map(|i| at + 0x30 * i) {
            let bone = r.u32(e + 0x20)?;
            let free = free.get(&bone).context("a joint of no bone")? >> first_axis;
            let axes = ['x', 'y', 'z'].into_iter().enumerate().filter(|(k, _)| free >> k & 1 != 0).map(|(_, c)| c).collect();
            let range = Range { axes, min: r.f3(e)?, max: r.f3(e + 0x10)? };
            let joint = out.entry(bone).or_default();
            if o == 0x2C { joint.turn.get_or_insert(range) } else { joint.slide.get_or_insert(range) };
        }
    }
    Ok(out)
}

/// The columns and rows of each window of a vehicle, by the number of its part.
fn windows(r: &R) -> Result<HashMap<u32, [u16; 2]>> {
    let Some(w) = r.ptr(0xF0)? else { return Ok(HashMap::new()) };
    ensure!(r.bytes(w, 4)? == b"HWGV", "its windows do not start with HWGV");
    (0..r.u16(w + 6)? as usize).map(|i| {
        let at = w + r.u32(w + 0x10 + 8 * i)? as usize;
        ensure!(r.bytes(at + 0x40, 4)? == b"CWGV", "window {i} has no CWGV");
        Ok((r.u32(w + 0xC + 8 * i)?, [r.u16(at + 0x48)?, r.u16(at + 0x4A)?]))
    }).collect()
}

pub fn read(d: &[u8], virt: usize) -> Result<Fragment> {
    let r = R { d, virt };
    let drawables = r.u16(0x30)? as usize;
    let first = array(&r, 0x18, drawables.max(1), 0x110, "drawables")?;
    let bones = bones(&r, first)?;
    let by_hash: HashMap<u32, usize> = bones.iter().enumerate().rev().map(|(i, b)| (b.hash, i)).collect();
    let named = |i: usize, name: &str| Ok::<_, anyhow::Error>(r.ptr(first + 0x110 * i + 0xC0)?.map(|n| text(&r, n)).transpose()?.is_some_and(|n| n == name));

    let (ng, np) = (r.i16(0x34)?.max(0) as usize, r.u16(0x36)? as usize);
    let mut joints = joints(&r, first, &bones)?;
    let windows = windows(&r)?;
    let (at, parts) = (array(&r, 0x20, ng, 0x70, "groups")?, array(&r, 0x28, np, 0x50, "parts")?);
    let (mut groups, mut next) = (Vec::with_capacity(ng), 0);
    for (i, g) in (0..ng).map(|i| (i, at + 0x70 * i)) {
        let bone = r.i16(g + 0x10)? as usize;
        ensure!(bones.get(bone).is_some_and(|b| b.hash == r.u32(g + 8).unwrap_or(!b.hash)), "group {i} is not on the bone it names");
        let parent = r.i16(g + 0x16)?;
        ensure!((parent as i64) < i as i64, "group {i} comes before its parent");
        let ends = [r.u16(g + 0x1A)?, r.u16(g + 0x1C)?, r.u16(g + 0x1E)?, r.u16(g + 0x20)?].map(usize::from);
        ensure!(ends[0] == next && ends.is_sorted() && ends[3] <= np, "group {i} has the parts {ends:?} of {np}, after {next}");
        next = ends[3];
        let parts = (ends[0]..ends[3]).map(|k| {
            let p = parts + 0x50 * k;
            ensure!(r.u16(p + 0x48)? as usize == i, "part {k} is of another group");
            Ok(Part {
                state: (k >= ends[1]) as u8 + (k >= ends[2]) as u8, mass: r.f32(p + 0x2C)?, rotation: quat(&r, p)?, position: r.f3(p + 0x10)?,
                shape: shape(&r, p + 0x30)?, window: windows.get(&(k as u32)).copied(),
            })
        }).collect::<Result<_>>().with_context(|| format!("group {i}"))?;
        let strength = half(&r, g + 0x28)?;
        groups.push(Group {
            bone, parent: usize::try_from(parent).ok(), strength: (strength >= 0.0).then_some(strength), pass: [half(&r, g + 0x2A)?, half(&r, g + 0x2C)?],
            health: half(&r, g + 0x32)?, least_damage: half(&r, g + 0x30)?, pane: if r.u32(g)? & 2 != 0 { Some(r.u16(g + 0x62)?) } else { None },
            joint: joints.remove(&bones[bone].hash).unwrap_or_default(), parts,
        });
    }
    ensure!(next == np, "{next} of its {np} parts are in a group");

    let (mut links, mut shapes) = (Vec::new(), Vec::new());
    if let Some(l) = r.ptr(0x50)? {
        let n = r.u16(l + 8)? as usize;
        let at = array(&r, l, n, 0x18, "links")?;
        for e in (0..n).map(|i| at + 0x18 * i) {
            let ends = [r.u16(e + 0x10)?, r.u16(e + 0x12)?];
            ensure!(ends.iter().all(|&g| (g as usize) < ng), "a link to no group");
            links.push(ends);
        }
    }
    if let Some(s) = r.ptr(0x38)? {
        let n = r.u16(s + 0x10)? as usize;
        let at = array(&r, s, n, 0x40, "shapes")?;
        for e in (0..n).map(|i| at + 0x40 * i) {
            let bone = *by_hash.get(&r.u32(e + 0x38)?).context("a shape on no bone")?;
            shapes.push(BoneShape { bone, rotation: quat(&r, e)?, position: r.f3(e + 0x10)?, shape: shape(&r, e + 0x20)? });
        }
    }
    let mass = match r.ptr(0x10)? {
        Some(p) => Some(r.f32(p + 0x4C)?),
        None => None,
    };
    let name = text(&r, r.ptr(0xA8)?.context("it has no name")?)?;
    Ok(Fragment { name, mass, damaged: drawables > 1 && named(1, "damaged")?, bones, groups, links, shapes })
}

/// `v` to four places; what is no number is null.
fn num(v: f32) -> String {
    if v.is_finite() { ((v as f64 * 1e4).round() / 1e4 + 0.0).to_string() } else { "null".into() }
}

fn list(v: &[f32]) -> String {
    format!("[{}]", v.iter().map(|&v| num(v)).collect::<Vec<_>>().join(", "))
}

/// Where something is: its position, and its rotation unless it has none.
fn place(position: &[f32; 3], rotation: &[f32; 4]) -> String {
    let turned = if *rotation == [0.0, 0.0, 0.0, 1.0] { String::new() } else { format!(", \"rotation\": {}", list(rotation)) };
    format!("\"position\": {}{turned}", list(position))
}

impl Shape {
    fn json(&self) -> String {
        let kind = match self.kind {
            0 => "\"sphere\"",
            3 => "\"box\"",
            5 => "\"mesh\"",
            6 => "\"several\"",
            k => &k.to_string(),
        };
        format!("\"shape\": {{\"kind\": {kind}, \"radius\": {}, \"min\": {}, \"max\": {}}}", num(self.radius), list(&self.min), list(&self.max))
    }
}

impl Joint {
    fn json(&self) -> String {
        let range = |r: &Range| format!("{{\"axes\": \"{}\", \"min\": {}, \"max\": {}}}", r.axes, list(&r.min), list(&r.max));
        let all = [("turn", self.turn.as_ref().map(range)), ("slide", self.slide.as_ref().map(range)), ("swing", self.swing.as_ref().map(|l| format!("{{{}}}", l.json())))];
        all.into_iter().filter_map(|(k, v)| v.map(|v| format!("\"{k}\": {v}"))).collect::<Vec<_>>().join(", ")
    }
}

/// `"name": [` and a line for each of `v`, or nothing when there are none.
fn lines(s: &mut String, name: &str, v: Vec<String>) {
    if !v.is_empty() {
        let _ = write!(s, ",\n  \"{name}\": [\n    {}\n  ]", v.join(",\n    "));
    }
}

/// What a fragment has besides its drawables as JSON. A group names its parent by its number in the list, from 0.
pub fn to_json(f: &Fragment) -> String {
    let q = |s: &str| Value::from(s).to_string();
    let bone = |i: usize| q(&f.bones[i].name);
    let mut s = format!("{{\n  \"name\": {}", q(&f.name));
    if let Some(m) = f.mass {
        let _ = write!(s, ",\n  \"mass\": {}", num(m));
    }
    let _ = write!(s, ",\n  \"damaged_model\": {}", f.damaged);
    lines(&mut s, "groups", f.groups.iter().map(|g| {
        let mut l = format!("{{\"bone\": {}, \"parent\": {}, \"strength\": {}, ", bone(g.bone), g.parent.map_or("null".into(), |p| p.to_string()), g.strength.map_or("null".into(), num));
        let _ = write!(l, "\"pass_up\": {}, \"pass_down\": {}, \"health\": {}, \"least_damage\": {}", num(g.pass[0]), num(g.pass[1]), num(g.health), num(g.least_damage));
        if let Some(p) = g.pane {
            let _ = write!(l, ", \"pane\": {p}");
        }
        let _ = write!(l, ", \"joint\": {{{}}}, \"parts\": [", g.joint.json());
        for (i, p) in g.parts.iter().enumerate() {
            let _ = write!(l, "{}\n      {{", if i > 0 { "," } else { "" });
            if p.state > 0 {
                let _ = write!(l, "\"state\": {}, ", p.state);
            }
            let _ = write!(l, "\"mass\": {}, {}, {}", num(p.mass), place(&p.position, &p.rotation), p.shape.json());
            if let Some([x, y]) = p.window {
                let _ = write!(l, ", \"window\": [{x}, {y}]");
            }
            l.push('}');
        }
        l + if g.parts.is_empty() { "]}" } else { "\n    ]}" }
    }).collect());
    lines(&mut s, "links", f.links.iter().map(|l| format!("{l:?}")).collect());
    lines(&mut s, "bone_shapes", f.shapes.iter().map(|b| format!("{{\"bone\": {}, {}, {}}}", bone(b.bone), place(&b.position, &b.rotation), b.shape.json())).collect());
    s + "\n}\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A door of three groups: the frame, the leaf that turns on it and its pane, with a spare part, a tie and a shape.
    fn made_up() -> Vec<u8> {
        let mut d = vec![0u8; 0x1000];
        let mut put = |o: usize, b: &[u8]| d[o..o + b.len()].copy_from_slice(b);
        let to = |o: usize| (0x5000_0000 + o as u64).to_le_bytes();
        let h = |v: f32| half::f16::from_f32(v).to_bits().to_le_bytes();
        for (o, at) in [(0x10, 0x100), (0x18, 0x200), (0x20, 0x500), (0x28, 0x680), (0x38, 0x900), (0x50, 0x980), (0xA8, 0xA00), (0xF0, 0xA40)] {
            put(o, &to(at));
        }
        put(0x30, &[2, 0, 1, 0, 3, 0, 4, 0]);
        put(0xA00, b"made_up_door\0damaged\0frame\0leaf\0pane\0");
        put(0x14C, &14.5f32.to_le_bytes());
        // the drawables: the skeleton and the joints of the first, the name of the second
        put(0x218, &to(0x420));
        put(0x290, &to(0x800));
        put(0x3D0, &to(0xA0D));
        put(0x448, &to(0xB00));
        put(0x48C, &[3, 0]);
        for (i, (name, free)) in [(0xA15, 0), (0xA1B, 4), (0xA20, 0)].into_iter().enumerate() {
            let b = 0xB00 + 0x50 * i;
            put(b + 0x1C, &(100 + i as u32).to_le_bytes());
            put(b + 0x30, &to(name));
            put(b + 0x40, &[free]);
        }
        for (i, (parent, ends, strength)) in [(-1i16, [0u16, 1, 1, 1], -1.0), (0, [1, 2, 3, 3], 250.0), (1, [3, 4, 4, 4], 100.0)].into_iter().enumerate() {
            let g = 0x500 + 0x70 * i;
            put(g, &[if i == 2 { 2 } else { 0 }]);
            put(g + 8, &(100 + i as u32).to_le_bytes());
            put(g + 0x10, &(i as u16).to_le_bytes());
            put(g + 0x16, &parent.to_le_bytes());
            for (k, e) in ends.iter().enumerate() {
                put(g + 0x1A + 2 * k, &e.to_le_bytes());
            }
            for (o, v) in [(0x28, strength), (0x2A, 0.25), (0x2C, 0.5), (0x30, 100.0), (0x32, 1000.0)] {
                put(g + o, &h(v));
            }
        }
        for (i, (group, mass)) in [(0u8, 2.0f32), (1, 10.0), (1, 3.0), (2, 2.5)].into_iter().enumerate() {
            let p = 0x680 + 0x50 * i;
            put(p + 0xC, &1f32.to_le_bytes());
            put(p + 0x10, &(i as f32).to_le_bytes());
            put(p + 0x2C, &mass.to_le_bytes());
            put(p + 0x30, &to(0xC00));
            put(p + 0x48, &[group]);
        }
        put(0xC10, &[3]);
        for (o, v) in [(0x14, 1.5f32), (0x20, 1.0), (0x30, -1.0)] {
            put(0xC00 + o, &v.to_le_bytes());
        }
        // the leaf turns about Z and swings
        put(0x81C, &[1]);
        put(0x820, &to(0xD00));
        put(0x82C, &[1]);
        put(0x830, &to(0xE00));
        put(0xD0C, &1f32.to_le_bytes());
        put(0xD78, &[1, 0, 0, 0, 0, 2]);
        put(0xD80, &[101]);
        put(0xE08, &(-1.5f32).to_le_bytes());
        put(0xE18, &1.5f32.to_le_bytes());
        put(0xE20, &[101]);
        put(0x900, &to(0x920));
        put(0x910, &[1]);
        put(0x92C, &1f32.to_le_bytes());
        put(0x940, &to(0xC00));
        put(0x958, &[102]);
        put(0x980, &to(0x9A0));
        put(0x988, &[1]);
        put(0x9B0, &[2, 0, 0, 0]);
        // the pane's window, 4 by 6
        put(0xA40, b"HWGV");
        put(0xA46, &[1, 0, 0, 0, 0, 0, 3, 0, 0, 0, 0x20]);
        put(0xAA0, b"CWGV");
        put(0xAA8, &[4, 0, 6]);
        d
    }

    #[test]
    fn a_fragment_gives_its_pieces() {
        let d = made_up();
        let f = read(&d, d.len()).unwrap();
        assert_eq!((f.name.as_str(), f.mass, f.damaged, f.bones.len(), f.groups.len()), ("made_up_door", Some(14.5), true, 3, 3));
        let v: Value = serde_json::from_str(&to_json(&f)).unwrap();
        let g = &v["groups"];
        assert_eq!((&g[0]["parent"], &g[0]["strength"], &g[0]["joint"]), (&Value::Null, &Value::Null, &serde_json::json!({})));
        assert_eq!((&g[1]["bone"], &g[1]["parent"], &g[1]["strength"], &g[1]["pass_down"]), (&"leaf".into(), &0.into(), &250.into(), &0.5.into()));
        assert_eq!(g[1]["joint"]["turn"], serde_json::json!({"axes": "z", "min": [0, 0, -1.5], "max": [0, 0, 1.5]}));
        assert_eq!(g[1]["joint"]["swing"]["axis"], "z");
        assert_eq!((&g[1]["parts"][0]["state"], &g[1]["parts"][1]["state"], &g[1]["parts"][1]["mass"]), (&Value::Null, &1.into(), &3.into()));
        assert_eq!((&g[2]["pane"], &g[2]["parts"][0]["window"]), (&0.into(), &serde_json::json!([4, 6])));
        assert_eq!(g[2]["parts"][0]["shape"], serde_json::json!({"kind": "box", "radius": 1.5, "min": [-1, 0, 0], "max": [1, 0, 0]}));
        assert_eq!((&v["links"], &v["bone_shapes"][0]["bone"]), (&serde_json::json!([[2, 0]]), &"pane".into()));
    }

    #[test]
    fn a_fragment_cut_short_is_an_error_or_reads() {
        let d = made_up();
        let says = |o: usize, v: &[u8], text: &str| {
            let mut b = d.clone();
            b[o..o + v.len()].copy_from_slice(v);
            let e = format!("{:#}", read(&b, b.len()).err().expect(text));
            assert!(e.contains(text), "{text}: {e}");
        };
        says(0x586, &[1, 0], "before its parent");
        says(0x58A, &[2, 0], "after 1");
        says(0x5FC, &[3, 0, 3, 0, 3, 0], "3 of its 4 parts");
        says(0x36, &[0xFF, 0xFF], "its 65535 parts");
        says(0x578, &[9], "not on the bone");
        for i in 0..d.len() {
            for v in [0, 0xFF, d[i] ^ 0x80] {
                let mut b = d.clone();
                b[i] = v;
                let _ = read(&b, b.len()).map(|f| serde_json::from_str::<Value>(&to_json(&f)).unwrap());
            }
            let _ = read(&d[..i], i);
        }
    }

    /// Every fragment of the game reads, and what it says fits together.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn every_fragment() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        const WHAT: [&str; 14] = ["with groups", "groups", "that never break", "with a pane", "parts", "of another state", "windows", "turn", "slide", "swing", "links", "bone shapes", "damaged models", "bones"];
        let n: [AtomicUsize; 14] = Default::default();
        crate::tests::every(&["ft"], |_, d, virt| {
            let f = read(d, virt)?;
            let unit = |q: &[f32; 4]| (q.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 2e-3;
            let parts = || f.groups.iter().flat_map(|g| &g.parts);
            ensure!(f.mass.is_some() != f.groups.is_empty(), "groups and no weight, or a weight and no groups");
            if let Some(m) = f.mass {
                let sum: f32 = parts().filter(|p| p.state == 0).map(|p| p.mass).sum();
                ensure!((sum - m).abs() <= 5e-3 * m.max(1.0), "its parts weigh {sum}, the whole {m}");
            }
            ensure!(parts().all(|p| p.mass >= 0.0 && unit(&p.rotation)) && f.shapes.iter().all(|s| unit(&s.rotation)), "a part's weight or rotation");
            let boxes = || parts().map(|p| &p.shape).chain(f.shapes.iter().map(|s| &s.shape));
            ensure!(boxes().all(|s| (0..3).all(|k| s.min[k] <= s.max[k])), "a shape's box is inside out");
            for j in f.groups.iter().map(|g| &g.joint) {
                ensure!([&j.turn, &j.slide].into_iter().flatten().all(|r| (0..3).all(|k| r.min[k] <= r.max[k] + 1e-6)), "a joint's least is over its most");
            }
            ensure!(f.groups.iter().all(|g| g.strength.is_none_or(|s| s.is_finite()) && g.health.is_finite() && g.least_damage.is_finite()), "a group's numbers");
            let v: Value = serde_json::from_str(&to_json(&f))?;
            ensure!(v["groups"].as_array().map_or(0, |g| g.len()) == f.groups.len(), "other groups in its JSON");
            let g = |p: fn(&Group) -> bool| f.groups.iter().filter(|g| p(g)).count();
            let some = [
                !f.groups.is_empty() as usize, f.groups.len(), g(|g| g.strength.is_none()), g(|g| g.pane.is_some()), parts().count(), parts().filter(|p| p.state > 0).count(),
                parts().filter(|p| p.window.is_some()).count(), g(|g| g.joint.turn.is_some()), g(|g| g.joint.slide.is_some()), g(|g| g.joint.swing.is_some()),
                f.links.len(), f.shapes.len(), f.damaged as usize, f.bones.len(),
            ];
            n.iter().zip(some).for_each(|(n, k)| { n.fetch_add(k, Relaxed); });
            Ok(())
        });
        println!("PASS {}", n.iter().zip(WHAT).map(|(n, w)| format!("{w} {}", n.load(Relaxed))).collect::<Vec<_>>().join(", "));
        assert!(n[0].load(Relaxed) > 0);
    }
}
