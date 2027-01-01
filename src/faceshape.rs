//! `.zfid` (resource type 103): the shape of a face, as an offset for each vertex of the head model all faces share.
//! `.ztsl` (type 101): how the normals of a face follow from its vertices.
//! docs/FORMAT.md, "Face shapes (type 103)" and "Face normals (type 101)".

use std::path::Path;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

use crate::clip::{f32_at, u32_at};
use crate::model::R;

/// Where the root's buffer of 4-byte elements lies in the file.
fn buffer(d: &[u8], virt: usize) -> Result<std::ops::Range<usize>> {
    let u64_ = |o: usize| anyhow::Ok(u32_at(d, o)? as u64 | (u32_at(d, o + 4)? as u64) << 32);
    let buffer = u64_(0x10)?.checked_sub(0x5000_0000).filter(|&b| b + 0x20 <= virt as u64).context("no buffer")? as usize;
    let (n, each) = (u32_at(d, buffer + 8)? as usize, u32_at(d, buffer + 0xC)? & 0xFFF);
    ensure!(each == 4 && n % 2 == 0, "{n} elements of {each} bytes");
    let data = u64_(buffer + 0x18)?.checked_sub(0x6000_0000).and_then(|p| virt.checked_add(p as usize)).context("the buffer is not in the physical block")?;
    let end = n.checked_mul(4).and_then(|len| len.checked_add(data)).filter(|&e| e <= d.len()).context("the buffer runs past the end")?;
    Ok(data..end)
}

/// The largest number the file can hold on each axis.
const TOP: [u64; 3] = [0xFF_FFFF, 0xFF_FFFF, 0xFFFF];

/// The three packed numbers of a row: 24, 24 and 16 bits. The second one's low byte is the lowest of the eight.
fn unpack(c: &[u8]) -> [u64; 3] {
    let v = u64::from_le_bytes(c.try_into().expect("8 bytes"));
    [v >> 8 & 0xFF_FFFF, (v >> 32 & 0xFFFF) << 8 | v & 0xFF, v >> 48]
}

fn pack([x, y, z]: [u64; 3]) -> [u8; 8] {
    (x << 8 | (y >> 8) << 32 | y & 0xFF | z << 48).to_le_bytes()
}

/// The offsets by row, in metres, x to the right and z up. A head's vertex says its row, from 1, in stream 20 at +10.
pub fn read(d: &[u8], virt: usize) -> Result<Vec<[f64; 3]>> {
    let std::ops::Range { start: data, end } = buffer(d, virt)?;
    ensure!(end - data >= 0x20, "no room for the scales");
    let (offset, scale) = grid(d, data)?;
    Ok(d[data + 0x20..end].chunks_exact(8).map(|c| {
        let q = unpack(c);
        std::array::from_fn(|i| offset[i] + q[i] as f64 * scale[i])
    }).collect())
}

/// The lowest offset and the size of a step on each axis, for the data at `data`.
fn grid(d: &[u8], data: usize) -> Result<([f64; 3], [f64; 3])> {
    // The shader takes 0 for three floats an offset. No file has that.
    let kind = u32_at(d, data)?;
    ensure!(kind == 1, "offsets of kind {kind}, only 1 is known");
    let f3 = |o: usize| anyhow::Ok([f32_at(d, o)? as f64, f32_at(d, o + 4)? as f64, f32_at(d, o + 8)? as f64]);
    let (offset, scale) = (f3(data + 4)?, f3(data + 0x10)?);
    ensure!(offset.iter().chain(&scale).all(|x| x.is_finite()), "an offset or a scale that is no number");
    Ok((offset, scale))
}

pub fn to_json(offsets: &[[f64; 3]]) -> String {
    // seven places: a tenth of a micrometre
    let row = |o: &[f64; 3]| format!("[{:.7}, {:.7}, {:.7}]", o[0], o[1], o[2]);
    let rows: Vec<String> = offsets.iter().map(row).collect();
    let order = json!("row n, from 1, moves the vertex of the head with n in vertex stream 20 at byte 10");
    format!("{{\n  \"vertices\": {},\n  \"order\": {order},\n  \"offsets\": [\n    {}\n  ]\n}}\n", offsets.len(), rows.join(",\n    "))
}

/// The furthest an edited offset may be, in metres. The game's own go to 0.181. Half a metre leaves room for faces the
/// game does not have, stops a 3 that was meant as 3 cm, and keeps the 16 bits of z at 0.000015 m a step or finer.
const FURTHEST: f64 = 0.5;

/// An offset that is another one than the game's: the row from 0, the axis and the metres.
pub type Edit = (usize, usize, f64);

/// A number as `to_json` prints it.
fn printed(x: f64) -> f64 {
    format!("{x:.7}").parse().unwrap_or(x)
}

/// What the JSON `text` (as `to_json` writes it) changes in the file `d`. The file holds more than the seven places of the
/// JSON, so an offset is another one when it prints as another one.
pub fn edits(d: &[u8], virt: usize, text: &str) -> Result<Vec<Edit>> {
    let old = read(d, virt)?;
    let new: Value = serde_json::from_str(text).context("this is not JSON, or it has a NaN or an infinite number")?;
    let new = new.as_object().context("this is not the JSON of a face shape")?;
    if let Some(k) = new.keys().find(|k| !["vertices", "order", "offsets"].contains(&k.as_str())) {
        bail!("`{k}` is not a key of a face shape");
    }
    let (n, rows) = (new.get("vertices").context("`vertices` is missing")?, new.get("offsets").context("`offsets` is missing")?);
    let rows = rows.as_array().context("`offsets` is not a list")?;
    ensure!(rows.len() == old.len(), "it has {} offsets and the game's file has {}: rows cannot be added or taken out", rows.len(), old.len());
    ensure!(n.as_u64() == Some(old.len() as u64), "`vertices` is {n} and the game's file has {}: it cannot be changed", old.len());
    let mut out = Vec::new();
    for (i, (old, new)) in old.iter().zip(rows).enumerate() {
        let row = i + 1;
        let new = new.as_array().with_context(|| format!("row {row} of `offsets` is not a list of three numbers"))?;
        ensure!(new.len() == 3, "row {row} of `offsets` has {} numbers and needs three", new.len());
        for (axis, (old, new)) in old.iter().zip(new).enumerate() {
            let to = new.as_f64().filter(|x| x.is_finite()).with_context(|| format!("row {row} of `offsets` has {new} where a number belongs"))?;
            if printed(to) == printed(*old) {
                continue;
            }
            ensure!(to.abs() <= FURTHEST, "row {row} of `offsets` has {new}: an offset is in metres and can be {FURTHEST} at most");
            out.push((i, axis, to));
        }
    }
    Ok(out)
}

/// The file `d` with `edits` in it, as long as it was, and a note for each axis whose range had to grow. An offset in the
/// range of its axis takes the nearest step. For one outside it, the axis gets a new lowest offset and a new step, and all
/// rows of that axis are written again.
pub fn apply(d: &[u8], virt: usize, edits: &[Edit]) -> Result<(Vec<u8>, Vec<String>)> {
    let std::ops::Range { start: data, end } = buffer(d, virt)?;
    let (old, (mut lowest, mut step)) = (read(d, virt)?, grid(d, data)?);
    let mut q: Vec<[u64; 3]> = d[data + 0x20..end].chunks_exact(8).map(unpack).collect();
    let (mut out, mut notes) = (d.to_vec(), Vec::new());
    for axis in 0..3 {
        // two mods can change one offset: the last one wins
        let to: std::collections::BTreeMap<usize, f64> = edits.iter().filter(|e| e.1 == axis).map(|e| (e.0, e.2)).collect();
        if to.is_empty() {
            continue;
        }
        ensure!(to.iter().all(|(row, x)| *row < old.len() && x.is_finite()), "an offset that is no number, or of a row that is not there");
        // the JSON rounds, so the end of the range can print as a little more than it is
        let (slack, top) = (6e-8, TOP[axis] as f64);
        let fits = |x: f64| x >= lowest[axis] - slack && x <= lowest[axis] + top * step[axis] + slack;
        let grown = !to.values().all(|&x| fits(x));
        let at = |row: usize| to.get(&row).copied().unwrap_or(old[row][axis]);
        if grown {
            let (least, most) = (0..old.len()).map(at).fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)));
            // as floats, no higher than the lowest offset and with the last step no lower than the highest one
            let low = Some(least as f32).filter(|l| *l as f64 <= least).unwrap_or_else(|| (least as f32).next_down());
            let each = (most - low as f64) / top;
            let each = Some(each as f32).filter(|s| *s as f64 >= each).unwrap_or_else(|| (each as f32).next_up());
            (lowest[axis], step[axis]) = (low as f64, each as f64);
            out[data + 4 + 4 * axis..][..4].copy_from_slice(&low.to_le_bytes());
            out[data + 0x10 + 4 * axis..][..4].copy_from_slice(&each.to_le_bytes());
        }
        let near = |x: f64| if step[axis] == 0.0 { 0 } else { ((x - lowest[axis]) / step[axis]).round().clamp(0.0, top) as u64 };
        let mut moved = 0f64;
        for (row, q) in q.iter_mut().enumerate().filter(|(row, _)| grown || to.contains_key(row)) {
            q[axis] = near(at(row));
            moved = moved.max((lowest[axis] + q[axis] as f64 * step[axis] - at(row)).abs());
        }
        if grown {
            notes.push(format!(
                "the {} offsets now go from {:.4} to {:.4} m, further than in the game's file, so all of them were written again, each at most {:.7} m off",
                ["x", "y", "z"][axis], lowest[axis], lowest[axis] + top * step[axis], (moved * 1e7).ceil() / 1e7
            ));
        }
    }
    out[data + 0x20..end].chunks_exact_mut(8).zip(&q).for_each(|(c, q)| c.copy_from_slice(&pack(*q)));
    read(&out, virt)?;
    Ok((out, notes))
}

/// The heads that the offsets are added to, without the level of detail at the end, and their archives of packs.rpf. A
/// `.zfid` names its own by joaat at +0x58.
const BASES: [(&str, &str); 8] = [
    ("head_mr1_base_000_m_full", "head_mr"), ("head_fr1_base_000_m_full", "head_fr"), ("head_mo1_base_000_m_full", "head_mo"), ("head_fo1_base_000_m_full", "head_fo"),
    ("head_mb1_base_000_m_full", "head_mb"), ("head_fb1_base_000_m_full", "head_fb"), ("head_mk1_base_000_k_full", "h"), ("head_mi1_base_000_i_full", "h"),
];

/// A base head: where the vertex of each row is, and the lowest and the highest place on each axis that the game can draw.
struct Base {
    places: Vec<[f64; 3]>,
    low: [f64; 3],
    high: [f64; 3],
}

/// The base head in the model `d`, of the level that a `.zfid` with `rows` rows is for: the most detailed one that has no more
/// vertices. 233 of the game's files have five rows more than their base head has vertices. The shader writes a moved vertex with the steps of
/// the base head's own vertices, over their range and a tenth of it on each side, and takes the nearest end for a place
/// outside that.
fn base(d: &[u8], virt: usize, rows: usize) -> Result<Base> {
    let r = R { d, virt };
    for (o, _) in crate::model::locate(d, virt)? {
        // the levels of detail; where there is none, the list does not read
        for model in [0x50, 0x58, 0x60, 0x68].iter().filter_map(|l| r.models(r.v(o + l)?)).flatten() {
            let vb = r.v(model + 8).and_then(|ga| r.v(ga)).and_then(|g| r.v(g + 8)).context("a base head without vertices")?;
            let (at, decl) = (r.p(vb + 0x18).context("vertex data not in the physical block")?, r.v(vb + 0x40).context("vertices without a declaration")?);
            let stream = |s: usize| anyhow::Ok(at + r.u32(decl + 4 * s)? as usize);
            // a row's number is in stream 20, and stream 20 runs to the next one
            let end = (0..52).filter(|s| d.get(decl + 0xD0 + s).is_some_and(|&b| b != 0)).filter_map(|s| stream(s).ok()).filter(|&e| stream(20).is_ok_and(|s| e > s)).min();
            let Some(n) = end.filter(|_| d.get(decl + 0xD0 + 20) == Some(&16)).map(|e| anyhow::Ok((e - stream(20)?) / 16)).transpose()?.filter(|&n| n <= rows) else { continue };
            ensure!((d.get(decl + 0xD0), d.get(decl + 0x104)) == (Some(&8), Some(&0x10)), "a base head whose places are not packed");
            let mut places = vec![None; n];
            for (i, p) in crate::model::positions(&r, at, decl, n)?.iter().enumerate() {
                let row = r.u16(stream(20)? + 16 * i + 10)? as usize;
                *places.get_mut(row.wrapping_sub(1)).with_context(|| format!("row {row} of {n}"))? = Some(p.map(f64::from));
            }
            // the three packed numbers are x, y and z in this order
            let order = match r.u32(at + 0x6C)? {
                0 => [2, 1, 0],
                1 => [1, 2, 0],
                2 => [0, 1, 2],
                n => bail!("axis order {n} is not known"),
            };
            let end = |k: usize, by: f64| anyhow::Ok(r.f32(at + 0x60 + 4 * k)? as f64 + by * TOP[k] as f64 * r.f32(at + 0x70 + 4 * k)? as f64);
            let (mut low, mut high) = ([0.0; 3], [0.0; 3]);
            for i in 0..3 {
                (low[i], high[i]) = (end(order[i], -0.1)?, end(order[i], 1.1)?);
            }
            return Ok(Base { places: places.into_iter().collect::<Option<_>>().context("a row without a vertex")?, low, high });
        }
    }
    bail!("the base head has no level for {rows} rows")
}

/// What `offsets` put outside the place the game can draw: how many vertices, and a text for the one who made the mod.
fn cut_off(base: &Base, offsets: &[[f64; 3]]) -> Option<(usize, String)> {
    let past = |(p, o): (&[f64; 3], &[f64; 3])| (0..3).map(|k| (base.low[k] - p[k] - o[k]).max(p[k] + o[k] - base.high[k])).fold(f64::MIN, f64::max);
    // the steps of the two files put a place at the edge a little off
    let out: Vec<f64> = base.places.iter().zip(offsets).map(past).filter(|&x| x > 1e-4).collect();
    let most = out.iter().copied().fold(0.0, f64::max);
    let axis = |k: usize| format!("{} {:.3} to {:.3}", ["x", "y", "z"][k], base.low[k], base.high[k]);
    (!out.is_empty()).then(|| (out.len(), format!(
        "{} of its {} vertices go past the edge of what the game can draw, by up to {:.1} cm, and come out flat on that edge. It can draw a face in {}, {} and {} m (docs/REFERENCE.md, \"Face shapes\")",
        out.len(), base.places.len(), most * 100.0, axis(0), axis(1), axis(2)
    )))
}

/// A warning when the game cannot draw the whole face that the `.zfid` `d` gives, or when that could not be looked up.
/// `near` is the game folder, or a file in it.
pub fn warning(ctx: &crate::Ctx, near: &Path, name: &str, d: &[u8], virt: u64) -> Option<String> {
    if virt == 0 || !name.ends_with(&ctx.exe.platform.ext("fid")) {
        return None;
    }
    let want = u32_at(d, 0x58).ok()?;
    let named = |b: &str| ["", "_lod", "_lod2", "_lod3"].iter().position(|l| vicerpf_core::hash::joaat(&format!("{b}{l}")) == want);
    // one that names none is no person's face
    let (head, group, level) = BASES.iter().find_map(|&(b, group)| Some((b, group, named(b)?)))?;
    let look = || -> Result<Option<(usize, String)>> {
        let game = near.ancestors().find(|g| ["packs.rpf", "packs_concat.rpf"].iter().any(|p| g.join(p).is_file())).context("no packs.rpf beside it")?;
        let file = format!("packs/base/models/metapeds_{group}.rpf/{head}{}{}", ["+hi", "", "", "+lo"][level], ctx.exe.platform.ext("dd"));
        let (a, e) = crate::catalog::open_top(ctx, game, "packs", &file)?;
        let e = e.context("the base head is an archive")?;
        let offsets = read(d, virt as usize)?;
        Ok(cut_off(&base(&a.read(&ctx.exe, &e)?, e.virt as usize, offsets.len())?, &offsets))
    };
    match look() {
        Ok(cut) => cut.map(|c| c.1),
        Err(err) => Some(format!("could not check whether the game can draw the whole face: {err:#}")),
    }
}

/// The rows of a `.ztsl`: four places a, b, c and d, counted from 0. The normal at a row's place is the direction of
/// (b - a) x (d - c).
pub fn read_normals(d: &[u8], virt: usize) -> Result<Vec<[u16; 4]>> {
    let at = buffer(d, virt)?;
    let rows: Vec<[u16; 4]> = d[at].chunks_exact(8).map(|c| std::array::from_fn(|i| u16::from_le_bytes([c[2 * i], c[2 * i + 1]]))).collect();
    let most = rows.iter().flatten().max().context("no rows")?;
    ensure!((*most as usize) < rows.len(), "place {most} of {}", rows.len());
    Ok(rows)
}

pub fn normals_json(rows: &[[u16; 4]]) -> String {
    let text: Vec<String> = rows.iter().map(|[a, b, c, d]| format!("[{a}, {b}, {c}, {d}]")).collect();
    let how = json!("the normal at a row's place is the direction of (b - a) x (d - c), for the places a, b, c and d");
    format!("{{\n  \"places\": {},\n  \"how\": {how},\n  \"rows\": [\n    {}\n  ]\n}}\n", rows.len(), text.join(",\n    "))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn made_up(offsets: &[[u64; 3]]) -> Vec<u8> {
        let mut d = vec![0; 0xF0];
        let mut put = |o: usize, b: &[u8]| d[o..o + b.len()].copy_from_slice(b);
        put(0x10, &0x5000_0070u64.to_le_bytes());
        put(0x78, &[8 + 2 * offsets.len() as u32, 0x0009_0004].map(u32::to_le_bytes).concat());
        put(0x88, &0x6000_0000u64.to_le_bytes());
        d.extend(1u32.to_le_bytes());
        d.extend([-1.0f32, 0.0, 0.5, 0.5, 0.25, 2.0].map(f32::to_le_bytes).concat());
        d.extend([0; 4]);
        d.extend(offsets.iter().flat_map(|[a, b, c]| (a << 8 | (b >> 8) << 32 | b & 0xFF | c << 48).to_le_bytes()));
        d
    }

    #[test]
    fn packed_offsets_come_back() {
        let d = made_up(&[[0, 0, 0], [2, 0x01_0204, 3], [0xFF_FFFF, 0xFF_FFFF, 0xFFFF]]);
        let o = read(&d, 0xF0).unwrap();
        assert_eq!(o, [[-1.0, 0.0, 0.5], [0.0, 16_513.0, 6.5], [8_388_606.5, 4_194_303.75, 131_070.5]]);
        let v: serde_json::Value = serde_json::from_str(&to_json(&o)).unwrap();
        assert_eq!((&v["vertices"], &v["offsets"][1]), (&json!(3), &json!([0.0, 16_513.0, 6.5])));
    }

    /// `made_up` with `change` made in its JSON, and the notes.
    fn changed(d: &[u8], change: impl Fn(&mut Value)) -> Result<(Vec<u8>, Vec<String>)> {
        let mut v = serde_json::from_str(&to_json(&read(d, 0xF0)?))?;
        change(&mut v);
        apply(d, 0xF0, &edits(d, 0xF0, &v.to_string())?)
    }

    /// Steps small enough for a face: x and y from -0.1 to about 0.07, z to about 0.03.
    pub(crate) fn small() -> Vec<u8> {
        let mut d = made_up(&[[0, 0, 0], [5_000_000, 0x12_3456, 300], [9_000_001, 0x65_4321, 40_000], [0xFF_FFFF, 0xFF_FFFF, 0xFFFF]]);
        d[0xF4..0x10C].copy_from_slice(&[-0.1f32, -0.1, -0.1, 1e-8, 1e-8, 2e-6].map(f32::to_le_bytes).concat());
        d
    }

    #[test]
    fn an_unchanged_shape_keeps_its_bytes() {
        for d in [small(), made_up(&[[1, 2, 3], [0xAB_CDEF, 0x12_3456, 0x789A]])] {
            assert_eq!(changed(&d, |_| ()).unwrap(), (d.clone(), vec![]));
            // a program that saves the JSON can write a number with more places
            let near = changed(&d, |v| v["offsets"][1][1] = json!(v["offsets"][1][1].as_f64().unwrap() + 1e-9)).unwrap();
            assert_eq!(near.0, d);
        }
    }

    #[test]
    fn a_changed_offset_in_the_range_takes_the_nearest_step() {
        let d = small();
        let (new, notes) = changed(&d, |v| {
            v["offsets"][1][0] = json!(0.02);
            v["offsets"][2][1] = json!(-0.05);
            v["offsets"][2][2] = json!(0.0200011);
        }).unwrap();
        assert_eq!((notes.len(), new.len()), (0, d.len()));
        // the head, the grid and the rows that did not change are the same
        assert!(new[..0x118] == d[..0x118] && new[0x128..] == d[0x128..]);
        let row = |d: &[u8], i: usize| unpack(&d[0x110 + 8 * i..][..8]);
        assert_eq!(row(&new, 1), [12_000_000, 0x12_3456, 300]);
        assert_eq!(row(&new, 2), [9_000_001, 5_000_000, 60_001]);
    }

    #[test]
    fn the_highest_offset_as_it_prints_is_in_the_range() {
        // seven places can print it as up to half a place more than the last step: that is no larger range
        let d = small();
        let most = read(&d, 0xF0).unwrap()[3][0];
        let (new, notes) = apply(&d, 0xF0, &[(0, 0, most + 5e-8)]).unwrap();
        assert_eq!((unpack(&new[0x110..0x118]), notes.len()), ([0xFF_FFFF, 0, 0], 0));
        let (new, notes) = apply(&d, 0xF0, &[(0, 0, most + 1e-6)]).unwrap();
        assert!(notes.len() == 1 && (read(&new, 0xF0).unwrap()[0][0] - most - 1e-6).abs() < 1e-8);
    }

    #[test]
    fn an_offset_outside_the_range_makes_it_grow() {
        let d = small();
        for (to, axis) in [(0.3, 0), (-0.3, 0), (0.25, 1), (0.4, 2), (-0.5, 2)] {
            let (new, notes) = changed(&d, |v| v["offsets"][1][axis] = json!(to)).unwrap();
            assert!(notes.len() == 1 && notes[0].contains(["the x ", "the y ", "the z "][axis]), "{notes:?}");
            assert_eq!(new.len(), d.len());
            let (a, b, (low, step)) = (read(&d, 0xF0).unwrap(), read(&new, 0xF0).unwrap(), grid(&new, 0xF0).unwrap());
            for (i, (a, b)) in a.iter().zip(&b).enumerate() {
                for k in 0..3 {
                    let want = if (i, k) == (1, axis) { to } else { a[k] };
                    // on the other axes nothing moves, on this one half a step at most
                    let most = if k == axis { step[k] / 2.0 + 1e-12 } else { 0.0 };
                    assert!((b[k] - want).abs() <= most, "row {i}, axis {k}: {} for {want}", b[k]);
                }
            }
            for k in (0..3).filter(|k| *k != axis) {
                assert_eq!((low[k], step[k]), (grid(&d, 0xF0).unwrap().0[k], grid(&d, 0xF0).unwrap().1[k]));
            }
        }
    }

    #[test]
    fn two_mods_change_one_shape() {
        let d = small();
        let one = |row: usize, axis: usize, to: f64| {
            let mut v: Value = serde_json::from_str(&to_json(&read(&d, 0xF0).unwrap())).unwrap();
            v["offsets"][row][axis] = json!(to);
            edits(&d, 0xF0, &v.to_string()).unwrap()
        };
        let all = [one(0, 0, 0.01), one(1, 0, 0.02), one(0, 0, 0.03)].concat();
        let o = read(&apply(&d, 0xF0, &all).unwrap().0, 0xF0).unwrap();
        assert!((o[0][0] - 0.03).abs() < 1e-8 && (o[1][0] - 0.02).abs() < 1e-8);
    }

    #[test]
    fn a_shape_that_cannot_go_back_says_why() {
        let d = small();
        type Change = fn(&mut Value);
        for (change, says) in [
            ((|v| v["offsets"][2][1] = json!("0.1")) as Change, "row 3 of `offsets` has \"0.1\" where a number belongs"),
            (|v| v["offsets"][2][1] = Value::Null, "row 3 of `offsets` has null where a number belongs"),
            (|v| v["offsets"][0] = json!([0.1, 0.2]), "row 1 of `offsets` has 2 numbers and needs three"),
            (|v| v["offsets"][0] = json!(0.1), "row 1 of `offsets` is not a list of three numbers"),
            (|v| v["offsets"][3][2] = json!(3), "row 4 of `offsets` has 3: an offset is in metres and can be 0.5 at most"),
            (|v| drop(v["offsets"].as_array_mut().unwrap().pop()), "it has 3 offsets and the game's file has 4: rows cannot be added or taken out"),
            (|v| v["offsets"].as_array_mut().unwrap().push(json!([0, 0, 0])), "it has 5 offsets and the game's file has 4: rows cannot be added or taken out"),
            (|v| drop(v.as_object_mut().unwrap().remove("offsets")), "`offsets` is missing"),
            (|v| drop(v.as_object_mut().unwrap().remove("vertices")), "`vertices` is missing"),
            (|v| v["vertices"] = json!(5), "`vertices` is 5 and the game's file has 4: it cannot be changed"),
            (|v| v["offsets"] = json!({}), "`offsets` is not a list"),
            (|v| v["scale"] = json!(2), "`scale` is not a key of a face shape"),
            (|v| *v = json!([]), "this is not the JSON of a face shape"),
        ] {
            assert_eq!(format!("{:#}", changed(&d, change).unwrap_err()), says);
        }
        let text = to_json(&read(&d, 0xF0).unwrap());
        for bad in ["NaN", "Infinity", "1e999", ""] {
            let err = format!("{:#}", edits(&d, 0xF0, &text.replacen("-0.1000000", bad, 1)).unwrap_err());
            assert!(err.starts_with("this is not JSON, or it has a NaN or an infinite number: ") && !err.contains('\n'), "{err}");
        }
    }

    #[test]
    fn a_broken_shape_is_an_error() {
        let good = made_up(&[[1, 2, 3], [4, 5, 6]]);
        for n in 0..good.len() {
            assert!(read(&good[..n], n.min(0xF0)).is_err(), "cut at {n}");
        }
        for (o, v) in [(0x10, 0), (0x10, u32::MAX), (0x78, 7), (0x78, u32::MAX - 1), (0x7C, 8), (0x88, 0), (0x88, u32::MAX), (0xF0, 0), (0xF0, 2), (0xF4, f32::NAN.to_bits())] {
            let mut d = good.clone();
            d[o..o + 4].copy_from_slice(&u32::to_le_bytes(v));
            assert!(read(&d, 0xF0).is_err(), "{v:#x} at {o:#x}");
        }
    }

    /// A flat file has the same offset in all rows and a step of 0. A changed row gives it a range.
    #[test]
    fn a_flat_shape_takes_an_offset() {
        let mut d = made_up(&[[0; 3]; 4]);
        d[0xF4..0x10C].copy_from_slice(&[0.01f32, 0.0, 0.0, 0.0, 0.0, 0.0].map(f32::to_le_bytes).concat());
        assert_eq!(changed(&d, |_| ()).unwrap(), (d.clone(), vec![]));
        let (new, notes) = changed(&d, |v| v["offsets"][2] = json!([0.01, -0.02, 0.0])).unwrap();
        let o = read(&new, 0xF0).unwrap();
        assert!(notes.len() == 1 && (o[2][1] + 0.02).abs() < 1e-8, "{notes:?} {o:?}");
        assert!([0, 1, 3].iter().all(|&i| o[i][1].abs() < 1e-8) && o.iter().all(|r| (r[0], r[2]) == (0.01f32 as f64, 0.0)), "{o:?}");
    }

    /// A `.ztsl`: the buffer object at V+0x20 and the rows at P+0.
    fn made_up_normals(rows: &[[u16; 4]]) -> Vec<u8> {
        let mut d = vec![0; 0xA0];
        let mut put = |o: usize, b: &[u8]| d[o..o + b.len()].copy_from_slice(b);
        put(0x10, &0x5000_0020u64.to_le_bytes());
        put(0x28, &[2 * rows.len() as u32, 0x0009_0004].map(u32::to_le_bytes).concat());
        put(0x38, &0x6000_0000u64.to_le_bytes());
        d.extend(rows.iter().flatten().flat_map(|v| v.to_le_bytes()));
        d
    }

    /// A base head made of four vertices, 1 m on each side of 0 on all axes.
    fn square() -> Base {
        Base { places: vec![[0.0; 3], [0.9, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]], low: [-1.2; 3], high: [1.2; 3] }
    }

    #[test]
    fn a_face_past_the_edge_is_told() {
        let none = [[0.0; 3]; 4];
        assert_eq!(cut_off(&square(), &none), None);
        assert_eq!(cut_off(&square(), &[[1.2, -1.2, 1.2], [0.3, 0.0, 0.0], [0.0, -0.2, 0.0], [0.0, 0.0, 0.2]]), None, "on the edge");
        let (n, text) = cut_off(&square(), &[[0.0; 3], [0.35, 0.0, 0.0], [0.0, -0.23, 0.0], [0.0, 0.0, -2.1]]).unwrap();
        assert_eq!(n, 2);
        assert!(text.starts_with("2 of its 4 vertices go past the edge of what the game can draw, by up to 5.0 cm,"), "{text}");
        assert!(text.contains("x -1.200 to 1.200, y -1.200 to 1.200 and z -1.200 to 1.200 m"), "{text}");
    }

    /// Every face of the game is inside what the game can draw, on the base head it names, and one vertex moved out is told.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_face_fits_its_base_head() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let mut bases = std::collections::BTreeMap::new();
        for (head, group) in BASES {
            for (level, file) in [("", "+hi"), ("_lod", ""), ("_lod2", ""), ("_lod3", "+lo")] {
                let (a, e) = crate::catalog::open_top(&ctx, &dir, "packs", &format!("packs/base/models/metapeds_{group}.rpf/{head}{file}{}", ctx.exe.platform.ext("dd"))).unwrap();
                let e = e.unwrap();
                bases.insert(vicerpf_core::hash::joaat(&format!("{head}{level}")), (a.read(&ctx.exe, &e).unwrap(), e.virt as usize));
            }
        }
        let seen = std::sync::Mutex::new((0, 0));
        crate::tests::every(&["fid"], |_, d, virt| {
            let want = u32_at(d, 0x58)?;
            let Some((b, v)) = bases.get(&want) else {
                ensure!(want == 0, "it names 0x{want:08X}");
                seen.lock().unwrap().1 += 1;
                return Ok(());
            };
            let mut o = read(d, virt)?;
            let b = base(b, *v, o.len())?;
            ensure!(cut_off(&b, &o).is_none(), "{}", cut_off(&b, &o).unwrap().1);
            o[7][1] = b.low[1] - b.places[7][1] - 0.01;
            ensure!(cut_off(&b, &o).is_some_and(|c| c.0 == 1 && c.1.contains("by up to 1.0 cm")), "a vertex 1 cm out is not told");
            seen.lock().unwrap().0 += 1;
            Ok(())
        });
        println!("PASS faces inside what the game can draw, and faces that name no base head: {:?}", seen.into_inner().unwrap());
    }

    #[test]
    fn rows_of_normals_come_back() {
        let rows = [[0, 1, 0, 2], [1, 2, 1, 0], [2, 0, 2, 1]];
        let good = made_up_normals(&rows);
        let r = read_normals(&good, 0xA0).unwrap();
        assert_eq!(r, rows);
        let v: serde_json::Value = serde_json::from_str(&normals_json(&r)).unwrap();
        assert_eq!((&v["places"], &v["rows"][1]), (&json!(3), &json!([1, 2, 1, 0])));
        for n in 0..good.len() {
            assert!(read_normals(&good[..n], n.min(0xA0)).is_err(), "cut at {n}");
        }
        assert!(read_normals(&made_up_normals(&[[0, 1, 0, 2], [1, 0, 1, 0]]), 0xA0).is_err(), "a place past the last row");
        assert!(read_normals(&made_up_normals(&[]), 0xA0).is_err(), "no rows");
    }

    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_row_of_face_normals() {
        crate::tests::every(&["tsl"], |_, d, virt| {
            let rows = read_normals(d, virt)?;
            ensure!(d[virt + 8 * rows.len()..].iter().all(|&b| b == 0), "bytes after the last row");
            serde_json::from_str::<serde_json::Value>(&normals_json(&rows))?;
            Ok(())
        });
    }

    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_face_shape() {
        let most = std::sync::Mutex::new((0.0f64, std::collections::BTreeMap::<usize, usize>::new()));
        crate::tests::every(&["fid"], |_, d, virt| {
            let o = read(d, virt)?;
            ensure!(d[virt + 0x20 + 8 * o.len()..].iter().all(|&b| b == 0), "bytes after the last offset");
            serde_json::from_str::<serde_json::Value>(&to_json(&o))?;
            let mut m = most.lock().unwrap();
            m.0 = o.iter().flatten().fold(m.0, |a, b| a.max(b.abs()));
            *m.1.entry(o.len()).or_default() += 1;
            Ok(())
        });
        println!("PASS largest offset, files by vertices: {:?}", most.into_inner().unwrap());
    }

    /// Every `.zfid`: unedited it gives its own bytes, one changed offset changes its own row alone, and with a range twice as
    /// large on each axis no row is further than half a step from where it was. Prints the largest of those errors.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_face_shape_goes_back() {
        let seen = std::sync::Mutex::new(([0f64; 3], [0f64; 3], 0));
        crate::tests::every(&["fid"], |_, d, virt| {
            let (o, data) = (read(d, virt)?, buffer(d, virt)?.start);
            let (low, step) = grid(d, data)?;
            let text = to_json(&o);
            ensure!(edits(d, virt, &text)?.is_empty(), "an unedited JSON is not the same");
            ensure!(apply(d, virt, &[])? == (d.to_vec(), vec![]), "no change gives other bytes");
            // in a flat file all rows are the same and the step is 0, so it has no other offset in its range
            let (row, flat) = (o.len() / 2, step == [0.0; 3]);
            ensure!(flat || step.iter().all(|s| *s > 0.0), "a step of 0 on some axes only");
            if !flat {
                // the middle of the range, through the JSON, in one row
                let mut v = serde_json::from_str::<Value>(&text)?;
                let to: [f64; 3] = std::array::from_fn(|k| printed(low[k] + step[k] * TOP[k] as f64 * 0.51));
                v["offsets"][row] = json!(to);
                let (new, notes) = apply(d, virt, &edits(d, virt, &v.to_string())?)?;
                let at = data + 0x20 + 8 * row;
                ensure!(notes.is_empty() && new.len() == d.len() && new[..at] == d[..at] && new[at + 8..] == d[at + 8..] && new[at..at + 8] != d[at..at + 8], "another row has changed");
                let back = read(&new, virt)?[row];
                ensure!((0..3).all(|k| (back[k] - to[k]).abs() <= step[k] * 0.5001 || printed(back[k]) == printed(o[row][k])), "{back:?} for {to:?}");
            }
            // the range twice as large, on all three axes
            let far: Vec<Edit> = (0..3).map(|k| (row, k, low[k] + if flat { 0.01 } else { 2.0 * step[k] * TOP[k] as f64 })).collect();
            let (new, notes) = apply(d, virt, &far)?;
            let end = data + 0x20 + 8 * o.len();
            ensure!(notes.len() == 3 && new[..data + 4] == d[..data + 4] && new[data + 0x1C..data + 0x20] == d[data + 0x1C..data + 0x20] && new[end..] == d[end..], "bytes beside the offsets have changed");
            let (back, step) = (read(&new, virt)?, grid(&new, data)?.1);
            let mut most = [0f64; 3];
            for (i, (a, b)) in o.iter().zip(&back).enumerate() {
                for k in 0..3 {
                    let off = (b[k] - if i == row { far[k].2 } else { a[k] }).abs();
                    ensure!(off <= step[k] * 0.5 + 1e-12, "row {i}, axis {k}: {off} off with a step of {}", step[k]);
                    most[k] = most[k].max(off);
                }
            }
            let mut s = seen.lock().unwrap();
            if flat {
                s.2 += 1;
                return Ok(());
            }
            for k in 0..3 {
                s.0[k] = s.0[k].max(most[k]);
                s.1[k] = s.1[k].max(step[k]);
            }
            Ok(())
        });
        println!("PASS largest error and largest step on x, y and z with a range twice as large, and the flat files (0.01 m in one row, not in those numbers): {:?}", seen.into_inner().unwrap());
    }
}
