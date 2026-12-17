//! Animation clips (`.zcd`, type 67) to glTF animations. The format is in docs/FORMAT.md, "Clips"; in short:
//!
//! - A clip holds one or more animations (0x70 bytes each: frames at +0x14, frames a sequence at +0x16, the
//!   duration at +0x18, the name at +0x20, the sequences at +0x40 with their count at +0x48, the tracks at +0x50
//!   with theirs at +0x58), each sampled at its own rate over the same time: (frames - 1) / duration.
//! - A track is 12 bytes: the bone (joaat of its lowercase name), the kind (joaat: `bonerotation`,
//!   `bonetranslation`, ...) and the format (0 quaternion, 2 vec3, 4 float). Track i owns slots 4i to 4i+3.
//! - A sequence: a 32-byte header (frames at +0x1A, frame length at +0x1C, frame data at +0x20 + the u32 at
//!   +0x0C), the channel data from +0x20, the frames, then 11 u16 counts and a list of slots for each channel
//!   type (each list padded to a multiple of 4). Types: 0 static quaternion (w rebuilt), 1 static vec3, 2 static
//!   float, 4 quantized float, 5 indirect quantized float, 7 quaternion from three stored values (the list entry
//!   is 4 x track + the rebuilt component), 8 quaternion of four stored values, 10 linear float.
//! - Sequence k starts at frame k x (frames a sequence); neighbours share a frame.

use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};

const BASE: u64 = 0x5000_0000;
pub const ROTATION: u32 = 0x98E1_750C;
pub const TRANSLATION: u32 = 0xF791_A95F;

/// One animation of a clip: its frames, duration, tracks (bone, kind, format) and the decoded slots,
/// `frames` rows of 4 x tracks values (NaN where nothing writes).
pub struct Animation {
    pub frames: usize,
    pub duration: f32,
    pub tracks: Vec<(u32, u32, u32)>,
    pub slots: Vec<Vec<f32>>,
}

fn u16_at(d: &[u8], o: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(d.get(o..o + 2).context("clip: read past the end")?.try_into()?))
}
fn u32_at(d: &[u8], o: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(d.get(o..o + 4).context("clip: read past the end")?.try_into()?))
}
fn f32_at(d: &[u8], o: usize) -> Result<f32> {
    Ok(f32::from_bits(u32_at(d, o)?))
}
fn ptr(d: &[u8], o: usize) -> Option<usize> {
    let v = u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?);
    (BASE..BASE + d.len() as u64).contains(&v).then(|| (v - BASE) as usize)
}

/// Bits of a little-endian bit string held in 32-bit words, word `w(i)` the i-th.
fn bits(w: &dyn Fn(usize) -> u32, p: usize, n: u32) -> u64 {
    let mut v = 0u64;
    for k in 0..n as usize {
        let b = p + k;
        v |= ((w(b / 32) >> (b % 32)) as u64 & 1) << k;
    }
    v
}

/// The animations of a decoded clip, found by their shape: two pointers and two matching counts each.
pub fn animations(d: &[u8]) -> Result<Vec<Animation>> {
    let mut out = Vec::new();
    let mut x = 0;
    while x + 0x60 <= d.len() {
        if let (Some(ps), Some(pt)) = (ptr(d, x + 0x40), ptr(d, x + 0x50)) {
            let (ns, ns2, nt, nt2) = (u16_at(d, x + 0x48)?, u16_at(d, x + 0x4A)?, u16_at(d, x + 0x58)?, u16_at(d, x + 0x5A)?);
            let seqs: Option<Vec<usize>> = (ns == ns2 && nt == nt2 && (1..1000).contains(&ns) && (1..5000).contains(&nt)).then(|| (0..ns as usize).map(|i| ptr(d, ps + 8 * i)).collect()).flatten();
            if let Some(seqs) = seqs {
                let (frames, per) = (u16_at(d, x + 0x14)? as usize, u16_at(d, x + 0x16)? as usize);
                let duration = f32_at(d, x + 0x18)?;
                let tracks = (0..nt as usize).map(|i| Ok((u32_at(d, pt + 12 * i)?, u32_at(d, pt + 12 * i + 4)?, u32_at(d, pt + 12 * i + 8)?))).collect::<Result<Vec<_>>>()?;
                let mut slots = vec![vec![f32::NAN; 4 * tracks.len()]; frames];
                for (k, &h) in seqs.iter().enumerate() {
                    let s = sequence(d, h, tracks.len())?;
                    for (f, row) in s.into_iter().enumerate().take(frames.saturating_sub(k * per)) {
                        slots[k * per + f] = row;
                    }
                }
                out.push(Animation { frames, duration, tracks, slots });
            }
        }
        x += 8;
    }
    Ok(out)
}

/// One sequence's frames of slots.
fn sequence(d: &[u8], h: usize, ntracks: usize) -> Result<Vec<Vec<f32>>> {
    let (foff, nf, flen) = (u32_at(d, h + 12)? as usize, u16_at(d, h + 0x16)? as usize, u16_at(d, h + 0x18)? as usize);
    let data = h + 0x20;
    let f0 = data + foff;
    let fend = f0 + nf * flen;
    let mut lists: Vec<Vec<usize>> = Vec::new();
    let mut o = fend + 22;
    for t in 0..11 {
        let c = u16_at(d, fend + 2 * t)? as usize;
        lists.push((0..c).map(|i| u16_at(d, o + 2 * i).map(|v| v as usize)).collect::<Result<_>>()?);
        o += c.div_ceil(4) * 4 * 2;
    }
    for t in [3, 6, 9] {
        ensure!(lists[t].is_empty(), "clip channel type {t}, which vicerpf does not decode yet");
    }
    let n = 4 * ntracks;
    let mut s = vec![vec![f32::NAN; n]; nf];
    let set = |s: &mut Vec<Vec<f32>>, slot: usize, f: usize, v: f32| -> Result<()> {
        *s.get_mut(f).and_then(|r| r.get_mut(slot)).context("clip slot out of range")? = v;
        Ok(())
    };
    let mut o = data;
    for &sl in &lists[0] {
        let q = [f32_at(d, o)?, f32_at(d, o + 4)?, f32_at(d, o + 8)?];
        let w = (1.0 - q.iter().map(|c| c * c).sum::<f32>()).max(0.0).sqrt();
        for f in 0..nf {
            for (c, v) in q.iter().chain([&w]).enumerate() {
                set(&mut s, sl + c, f, *v)?;
            }
        }
        o += 12;
    }
    for &sl in &lists[1] {
        for c in 0..3 {
            let v = f32_at(d, o + 4 * c)?;
            for f in 0..nf {
                set(&mut s, sl + c, f, v)?;
            }
        }
        o += 12;
    }
    for &sl in &lists[2] {
        let v = f32_at(d, o)?;
        for f in 0..nf {
            set(&mut s, sl, f, v)?;
        }
        o += 4;
    }
    let mut quant = Vec::new();
    for &sl in &lists[4] {
        quant.push((sl, u32_at(d, o)?, f32_at(d, o + 4)?, f32_at(d, o + 8)?));
        o += 12;
    }
    let mut indirect = Vec::new();
    for &sl in &lists[5] {
        let (ib, vb, n, sc, of) = (u32_at(d, o)?, u32_at(d, o + 4)?, u32_at(d, o + 8)? as usize, f32_at(d, o + 12)?, f32_at(d, o + 16)?);
        ensure!(vb > 0 && vb <= 32 && ib <= 32, "clip: indirect channel of {vb}-bit values");
        let pal = o + 20;
        let w = |i: usize| u32_at(d, pal + 4 * i).unwrap_or(0);
        let values: Vec<f32> = (0..n * 32 / vb as usize).map(|k| bits(&w, k * vb as usize, vb) as f32 * sc + of).collect();
        indirect.push((sl, ib, values));
        o += 20 + 4 * n;
    }
    let mut linear = Vec::new();
    for &sl in &lists[10] {
        let n = u32_at(d, o)? as usize;
        let words = (0..n).map(|i| u32_at(d, o + 4 * i)).collect::<Result<Vec<_>>>()?;
        linear.push((sl, words));
        o += 4 * n;
    }
    ensure!(o == f0, "clip: the channel data ends at 0x{o:x}, the frames start at 0x{f0:x}");
    for f in 0..nf {
        let base = f0 + f * flen;
        let w = |i: usize| u32_at(d, base + 4 * i).unwrap_or(0);
        let mut p = 0;
        for &(sl, b, sc, of) in &quant {
            set(&mut s, sl, f, bits(&w, p, b) as f32 * sc + of)?;
            p += b as usize;
        }
        for (sl, ib, values) in &indirect {
            let i = bits(&w, p, *ib) as usize;
            set(&mut s, *sl, f, *values.get(i).context("clip: palette index out of range")?)?;
            p += *ib as usize;
        }
    }
    for (sl, words) in &linear {
        for (f, v) in linear_float(words, nf)?.into_iter().enumerate() {
            set(&mut s, *sl, f, v)?;
        }
    }
    // 7: three stored, the fourth (component k of the entry) rebuilt; 8: four stored; both normalized
    for (t, &e) in lists[7].iter().map(|e| (7, e)).chain(lists[8].iter().map(|e| (8, e))) {
        let (tr, k) = (e >> 2, e & 3);
        for row in s.iter_mut() {
            let q = row.get_mut(4 * tr..4 * tr + 4).context("clip quaternion out of range")?;
            if t == 7 {
                let abc = [q[0], q[1], q[2]];
                let r = (1.0 - abc.iter().map(|c| c * c).sum::<f32>()).max(0.0).sqrt();
                let mut it = abc.into_iter();
                for (c, v) in q.iter_mut().enumerate() {
                    *v = if c == k { r } else { it.next().unwrap() };
                }
            }
            let l = q.iter().map(|c| c * c).sum::<f32>().sqrt();
            if l > 0.0 {
                q.iter_mut().for_each(|c| *c /= l);
            }
        }
    }
    Ok(s)
}

/// A linear float channel: chunks of 64 frames, each with a lane bit offset and a start value; a field width per
/// 8 frames (unary); frame f's field in lane f % 8 (8 lanes, word-interleaved); a field is a zigzag second
/// difference, summed twice.
fn linear_float(words: &[u32], nf: usize) -> Result<Vec<f32>> {
    ensure!(words.len() >= 4, "clip: a linear float channel of {} words", words.len());
    let (b0, b1, rows) = ((words[1] & 255) as u32, ((words[1] >> 8) & 255) as u32, (words[1] >> 16) as usize);
    let (scale, offset) = (f32::from_bits(words[2]), f32::from_bits(words[3]));
    let nh = words.len().checked_sub(4 + 8 * rows).context("clip: a linear float channel shorter than its lanes")?;
    let head = |i: usize| words.get(4 + i).copied().unwrap_or(0);
    let lane = |l: usize| move |i: usize| words.get(4 + nh + l + 8 * i).copied().unwrap_or(0);
    let nc = nf.div_ceil(64);
    let mut p = 0;
    let mut offs = Vec::new();
    let mut starts = Vec::new();
    for _ in 0..nc {
        offs.push(bits(&head, p, b0) as usize);
        p += b0 as usize;
    }
    for _ in 0..nc {
        starts.push(bits(&head, p, b1) as i64);
        p += b1 as usize;
    }
    let mut widths = Vec::new();
    for c in 0..nc {
        let n = (nf - 64 * c).min(64) - 1;
        for _ in 0..n.div_ceil(8) {
            let mut k = 0;
            while bits(&head, p, 1) == 0 {
                p += 1;
                k += 1;
                ensure!(p < nh * 32, "clip: a linear float header runs out");
            }
            p += 1;
            widths.push(k as u32);
        }
    }
    let mut out = vec![0f32; nf];
    let mut g = 0;
    for c in 0..nc {
        let end = nf.min(64 * c + 64);
        let (mut v, mut vel, mut lp) = (starts[c], 0i64, offs[c]);
        for f in 64 * c..end {
            out[f] = v as f32 * scale + offset;
            let i = f - 64 * c;
            if f == end - 1 {
                break;
            }
            let k = widths[g + i / 8];
            let n = bits(&lane(i % 8), lp, k) as i64;
            vel += (n >> 1) ^ -(n & 1);
            v += vel;
            if i % 8 == 7 {
                lp += k as usize;
            }
        }
        g += (end - 64 * c - 1).div_ceil(8);
    }
    Ok(out)
}

/// `glb` (a model with named bone nodes, as `convert` writes it) with `anims` added as one glTF animation named
/// `name`: each bone rotation and translation track of a bone the model has (but the root's and the mover's), the game's axes (z up) turned to
/// glTF's (y up) as `convert` turns the bones, each quaternion kept in the hemisphere of the frame before it.
/// Returns the new file and how many channels went in.
pub fn add_to_glb(glb: &[u8], anims: &[Animation], name: &str) -> Result<(Vec<u8>, usize)> {
    ensure!(glb.len() >= 20 && &glb[..4] == b"glTF", "not a glTF binary");
    let jl = u32::from_le_bytes(glb[12..16].try_into()?) as usize;
    let mut j: Value = serde_json::from_slice(&glb[20..20 + jl])?;
    let mut bin = match glb.get(20 + jl..20 + jl + 8) {
        Some(h) if &h[4..8] == b"BIN\0" => glb[28 + jl..28 + jl + u32::from_le_bytes(h[..4].try_into()?) as usize].to_vec(),
        _ => Vec::new(),
    };
    let nodes: std::collections::HashMap<u32, usize> = j["nodes"].as_array().into_iter().flatten().enumerate().filter_map(|(i, n)| Some((vicerpf_core::hash::joaat(&n["name"].as_str()?.to_ascii_lowercase()), i))).collect();
    let (mut samplers, mut channels) = (Vec::<Value>::new(), Vec::<Value>::new());
    let push = |bin: &mut Vec<u8>, j: &mut Value, data: &[f32], ty: &str, minmax: bool| -> usize {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let off = bin.len();
        bin.extend(data.iter().flat_map(|v| v.to_le_bytes()));
        let views = j["bufferViews"].as_array_mut().unwrap();
        views.push(json!({ "buffer": 0, "byteOffset": off, "byteLength": data.len() * 4 }));
        let n = match ty { "SCALAR" => 1, "VEC3" => 3, _ => 4 };
        let mut acc = json!({ "bufferView": views.len() - 1, "componentType": 5126, "count": data.len() / n, "type": ty });
        if minmax {
            let (lo, hi) = data.iter().fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
            acc["min"] = json!([lo]);
            acc["max"] = json!([hi]);
        }
        let accs = j["accessors"].as_array_mut().unwrap();
        accs.push(acc);
        accs.len() - 1
    };
    for key in ["bufferViews", "accessors"] {
        if !j[key].is_array() {
            j[key] = json!([]);
        }
    }
    for a in anims {
        let fps = if a.duration > 0.0 && a.frames > 1 { (a.frames - 1) as f32 / a.duration } else { 30.0 };
        let times: Vec<f32> = (0..a.frames).map(|f| f as f32 / fps).collect();
        let mut input = None;
        for (i, &(bone, kind, fmt)) in a.tracks.iter().enumerate() {
            // the root and the mover carry the clip's facing and root motion, not the body's pose: applied to a
            // model's skeleton they turn it 180 degrees from its parts, so the model animates in place
            if [vicerpf_core::hash::joaat("skel_root"), vicerpf_core::hash::joaat("oh_mover")].contains(&bone) {
                continue;
            }
            let Some(&node) = nodes.get(&bone) else { continue };
            let (path, n) = match (kind, fmt) {
                (ROTATION, 0) => ("rotation", 4),
                (TRANSLATION, 2) => ("translation", 3),
                _ => continue,
            };
            let mut out = Vec::with_capacity(a.frames * n);
            let mut prev: Option<[f32; 4]> = None;
            for row in &a.slots {
                let v = &row[4 * i..4 * i + n];
                if v.iter().any(|x| !x.is_finite()) {
                    break;
                }
                // z up to y up: (x, y, z) -> (x, z, -y), a quaternion's vector part the same
                let mut q = [v[0], v[2], -v[1], if n == 4 { v[3] } else { 0.0 }];
                if n == 4 {
                    if prev.is_some_and(|p| p.iter().zip(&q).map(|(a, b)| a * b).sum::<f32>() < 0.0) {
                        q.iter_mut().for_each(|c| *c = -*c);
                    }
                    prev = Some(q);
                }
                out.extend(&q[..n]);
            }
            if out.len() != a.frames * n {
                continue;
            }
            let inp = *input.get_or_insert_with(|| push(&mut bin, &mut j, &times, "SCALAR", true));
            let outp = push(&mut bin, &mut j, &out, if n == 4 { "VEC4" } else { "VEC3" }, false);
            samplers.push(json!({ "input": inp, "output": outp, "interpolation": "LINEAR" }));
            channels.push(json!({ "sampler": samplers.len() - 1, "target": { "node": node, "path": path } }));
        }
    }
    if channels.is_empty() {
        bail!("none of the clip's tracks is a bone of this model");
    }
    let n = channels.len();
    let anims_json = j["animations"].as_array().cloned().unwrap_or_default().into_iter().chain([json!({ "name": name, "samplers": samplers, "channels": channels })]).collect::<Vec<_>>();
    j["animations"] = json!(anims_json);
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    if j["buffers"].as_array().is_none_or(|b| b.is_empty()) {
        j["buffers"] = json!([{}]);
    }
    j["buffers"][0]["byteLength"] = json!(bin.len());
    let mut js = serde_json::to_vec(&j)?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let mut out = b"glTF".to_vec();
    out.extend(2u32.to_le_bytes());
    out.extend(((12 + 8 + js.len() + 8 + bin.len()) as u32).to_le_bytes());
    out.extend((js.len() as u32).to_le_bytes());
    out.extend(b"JSON");
    out.extend(&js);
    out.extend((bin.len() as u32).to_le_bytes());
    out.extend(b"BIN\0");
    out.extend(&bin);
    Ok((out, n))
}

/// `convert --clip`: the clip `entry` added to each `.glb` under `out` written since `since`.
pub fn add_to_written(ctx: &crate::Ctx, entry: &str, out: &std::path::Path, since: std::time::SystemTime) -> Result<()> {
    let (a, e) = ctx.open(entry)?;
    let e = e.with_context(|| format!("{entry} is an archive, not a clip"))?;
    let anims = animations(&a.read(&ctx.exe, &e)?)?;
    ensure!(!anims.is_empty(), "{entry} holds no animation vicerpf reads");
    let name = entry.rsplit(['/', '\\']).next().unwrap_or(entry).trim_end_matches(".zcd").to_string();
    let mut n = 0;
    for (_, p) in crate::modpack::files(out)? {
        let fresh = std::fs::metadata(&p).and_then(|m| m.modified()).is_ok_and(|t| t >= since);
        if !fresh || !p.extension().is_some_and(|x| x.eq_ignore_ascii_case("glb")) {
            continue;
        }
        let (glb, channels) = add_to_glb(&std::fs::read(&p)?, &anims, &name).with_context(|| p.display().to_string())?;
        std::fs::write(&p, glb)?;
        println!("{}: animation {name}, {channels} channels ({} parts, {:.2} s)", p.display(), anims.len(), anims.iter().map(|a| a.duration).fold(0.0, f32::max));
        n += 1;
    }
    ensure!(n > 0, "no model was written to add {name} to");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With VICERPF_GAME_DIR: a female walk clip decodes into its three parts (body 30 fps, neck, head and toes
    /// 15 fps, fingers 10 fps), every frame of every rotation a unit quaternion and no slot of a track left unset.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn a_walk_clip_decodes_into_its_parts() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let (a, e) = ctx.open(&format!("{}/anim.rpf/anim/ingame/gameplay/locomotion/clip_female_generic.rpf/gameplay@locomotion@female_generic@normal@standing@high_heel@var_01@walk@stance_neutral.zcd", dir.display())).unwrap();
        let anims = animations(&a.read(&ctx.exe, &e.unwrap()).unwrap()).unwrap();
        let shape: Vec<(usize, usize)> = anims.iter().map(|a| (a.tracks.len(), a.frames)).collect();
        assert_eq!(shape, [(142, 565), (6, 285), (38, 195)]);
        let fps: Vec<f32> = anims.iter().map(|a| ((a.frames - 1) as f32 / a.duration).round()).collect();
        assert_eq!(fps, [30.0, 15.0, 10.0]);
        let mut quats = 0;
        for a in &anims {
            for (i, &(_, kind, fmt)) in a.tracks.iter().enumerate() {
                let n = match fmt { 0 => 4, 2 => 3, _ => 1 };
                for row in &a.slots {
                    assert!(row[4 * i..4 * i + n].iter().all(|v| v.is_finite()), "track {i} has an unset slot");
                    if kind == ROTATION && fmt == 0 {
                        let l: f32 = row[4 * i..4 * i + 4].iter().map(|v| v * v).sum::<f32>().sqrt();
                        assert!((l - 1.0).abs() < 0.01, "track {i}: a quaternion of length {l}");
                        quats += 1;
                    }
                }
            }
        }
        println!("{shape:?}, {quats} rotations, all unit length");
    }

    /// A linear float channel of 3 frames: start 5, then second differences +2 and -1 (zigzag 4 and 1) in lanes 0
    /// and 1, widths 3 (one group): 5, 7, 8.
    #[test]
    fn a_linear_float_channel_sums_its_differences_twice() {
        // header bits: offset (b0 = 4) 0, start (b1 = 4) 5, then the group's width 3 in unary (0001)
        let head: u32 = 5 << 4 | 0b1000 << 8;
        let mut words = vec![0u32, 4 | 4 << 8 | 1 << 16, 1f32.to_bits(), 0f32.to_bits(), head];
        // 8 lanes, one row: lane 0 holds 4 (zigzag +2), lane 1 holds 1 (zigzag -1)
        words.extend([4, 1, 0, 0, 0, 0, 0, 0]);
        words[0] = words.len() as u32;
        assert_eq!(linear_float(&words, 3).unwrap(), vec![5.0, 7.0, 8.0]);
    }
}
