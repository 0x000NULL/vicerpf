//! GTA V's models (`.ydr`) to glTF binary, with the textures and the collision that are inside them: `vicerpf gta5
//! model`. Code of our own.
//!
//! A `.ydr` is an `RSC7` resource of version 165, in the two blocks of a `.ytd` (src/ytd.rs). The drawable is at 0:
//! - shader group +0x10: texture dictionary +0x08 (null when it has none), shader pointers +0x10, their count u16 +0x18.
//!   A shader: parameters +0x00, their count u8 +0x10. The parameters are 16 bytes each (type u8: 0 a texture, n that
//!   many vectors; pointer +0x08), then come the vectors, then joaat of each parameter's name (u32). A texture's name is
//!   the pointer at +0x28 of it, also when its pixels are in another file.
//! - the most detailed level's model list +0x50: model pointers +0x00, their count u16 +0x08. A model: geometry
//!   pointers +0x08, their count u16 +0x10, each one's shader u16 at +0x20, and u32 +0x28: bits 24 to 31 the bone it
//!   follows, bits 8 to 15 set when it has weights.
//! - a geometry: vertex buffer +0x18, index buffer +0x38, u32 +0x58 indices. The index buffer has a pointer to u16
//!   numbers at +0x10. The vertex buffer: u16 +0x08 bytes a vertex, data +0x10 (or +0x20 when that is null), u32 +0x18
//!   vertices, declaration +0x30: u32 of which parts a vertex has, in the order of the bits, and at +0x08 a u64 with 4
//!   bits a part for its type. Part 0 is the position, 3 the normal, 6 texture coordinate set 0.
//! - collision +0xC8 (null when it has none). A shape's kind is u8 +0x10. 10 holds children: pointers +0x70, a 64-byte
//!   matrix each +0x78, count u16 +0xA0. 4 and 8 are meshes laid out as GTA VI's (src/bound.rs), but a primitive's type
//!   is the low 3 bits of its first byte. A material is a u64 (+0xF0), and its number is the low byte.
//!
//! shortcut: static models only, the most detailed level only, and no vertex colours. Weights and bones come with the
//! first model that needs them.

use crate::bound::{place, then, IDENTITY};
use crate::gta5::u32_at;
use crate::model::{self, Drawable, Geometry};
use crate::world::R;
use crate::ytd;
use anyhow::{bail, ensure, Context, Result};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use vicerpf_core::hash::joaat;
use vicerpf_core::platform::XBOX_SERIES;

/// The version of a GTA V `.ydr`. The 2025 Enhanced edition's has another and another layout.
pub const YDR: u32 = 165;

/// How many bytes of vertices and indices geometries may use more than once, all together.
const MOST_SHARED: usize = 64 << 20;

/// The collision of a `.ydr`, its children's matrices applied.
#[derive(Default)]
pub struct Collision {
    pub positions: Vec<[f32; 3]>,
    /// Corners and the material's number in GTA V.
    pub triangles: Vec<([u32; 3], u8)>,
    /// Shapes that are not triangles, by kind: not converted.
    pub left: BTreeMap<&'static str, usize>,
}

pub struct Model {
    pub drawable: Drawable,
    /// Per shader, its diffuse texture's name.
    pub diffuse: Vec<Option<String>>,
    pub collision: Collision,
}

/// The offset of the texture dictionary inside a `.ydr`, None when it has none.
pub fn dictionary(v: &[u8]) -> Result<Option<usize>> {
    let r = R { d: v, virt: v.len() };
    Ok(match r.ptr(0x10)? {
        Some(group) => r.ptr(group + 8)?,
        None => None,
    })
}

/// The model in the `.ydr` `d`; `name` is what it is called in the glTF.
pub fn read(d: &[u8], name: &str) -> Result<Model> {
    let (mut data, p) = ytd::blocks(d)?;
    ensure!(u32_at(d, 4)? == YDR, "not a .ydr of GTA V Legacy (resource version {YDR})");
    let virt = data.len();
    data.extend(p);
    read_blocks(&R { d: &data, virt }, name)
}

fn read_blocks(r: &R, name: &str) -> Result<Model> {
    let maps = shaders(r)?;
    let list = r.ptr(0x50)?.context("it has no detailed level")?;
    let models = r.ptr(list)?.context("its detailed level has no models")?;
    let (mut geometries, mut used) = (Vec::new(), 0);
    for m in 0..r.u16(list + 8)? as usize {
        let at = r.ptr(models + 8 * m)?.with_context(|| format!("model {m} is missing"))?;
        let bind = r.u32(at + 0x28)?;
        ensure!(bind >> 8 & 0xFF == 0 && bind >> 24 == 0, "model {m} moves with bones, and vicerpf converts only static models so far");
        let (Some(list), Some(of)) = (r.ptr(at + 8)?, r.ptr(at + 0x20)?) else { continue };
        for g in 0..r.u16(at + 0x10)? as usize {
            let read = r.ptr(list + 8 * g)?.context("it is missing").and_then(|o| geometry(r, o, r.u16(of + 2 * g)? as usize, &mut used));
            let read = read.with_context(|| format!("model {m}, geometry {g}"))?;
            ensure!(read.shader < maps.len(), "model {m}, geometry {g} has shader {}, of {}", read.shader, maps.len());
            geometries.push(read);
        }
    }
    let mut collision = Collision::default();
    if let Some(o) = r.ptr(0xC8)? {
        shape(r, o, &IDENTITY, 0, &mut collision).context("its collision")?;
    }
    let key = |n: &Option<String>| n.as_ref().map(|n| joaat(n) as u64);
    let drawable = Drawable { geometries, diffuse: maps.iter().map(|m| key(&m.0)).collect(), bump: maps.iter().map(|m| key(&m.1)).collect(), bones: Vec::new(), name: name.to_string() };
    Ok(Model { drawable, diffuse: maps.into_iter().map(|m| m.0).collect(), collision })
}

/// Each shader's diffuse texture and normal map, by name.
fn shaders(r: &R) -> Result<Vec<(Option<String>, Option<String>)>> {
    let Some(group) = r.ptr(0x10)? else { return Ok(Vec::new()) };
    let Some(list) = r.ptr(group + 0x10)? else { return Ok(Vec::new()) };
    let (diffuse, bump) = (joaat("DiffuseSampler"), joaat("BumpSampler"));
    let one = |i: usize| -> Result<_> {
        let s = r.ptr(list + 8 * i)?.context("it is missing")?;
        let n = r.u8(s + 0x10)? as usize;
        let mut maps = (None, None);
        let Some(at) = r.ptr(s)? else { return Ok(maps) };
        let vectors: usize = (0..n).map(|k| r.u8(at + 16 * k).map(usize::from)).sum::<Result<_>>()?;
        for k in (0..n).filter(|k| r.u8(at + 16 * k).is_ok_and(|t| t == 0)) {
            let named = r.u32(at + 16 * n + 16 * vectors + 4 * k)?;
            let slot = if named == diffuse { &mut maps.0 } else if named == bump { &mut maps.1 } else { continue };
            if let Some(t) = r.ptr(at + 16 * k + 8)? {
                *slot = r.ptr(t + 0x28)?.map(|o| text(r, o));
            }
        }
        Ok(maps)
    };
    (0..r.u16(group + 0x18)? as usize).map(|i| one(i).with_context(|| format!("shader {i}"))).collect()
}

/// The text at `o`, up to 255 bytes of it.
fn text(r: &R, o: usize) -> String {
    String::from_utf8_lossy(r.d[o..].iter().take(255).take_while(|&&b| b != 0).copied().collect::<Vec<u8>>().as_slice()).into_owned()
}

/// Where each part of a vertex is and its type, and the bytes a vertex takes.
fn layout(flags: u32, types: u64) -> Result<([Option<(usize, u8)>; 16], usize)> {
    let (mut parts, mut at) = ([None; 16], 0);
    for (k, part) in parts.iter_mut().enumerate().filter(|(k, _)| flags >> k & 1 == 1) {
        let t = (types >> (4 * k) & 15) as u8;
        *part = Some((at, t));
        at += match t {
            1 | 2 | 8 | 9 | 10 => 4,
            3 | 5 => 8,
            6 => 12,
            7 => 16,
            _ => bail!("part {k} of its vertices has type {t}, which vicerpf does not know"),
        };
    }
    Ok((parts, at))
}

fn geometry(r: &R, o: usize, shader: usize, used: &mut usize) -> Result<Geometry> {
    let vb = r.ptr(o + 0x18)?.context("it has no vertices")?;
    let ib = r.ptr(o + 0x38)?.context("it has no triangles")?;
    let (stride, n) = (r.u16(vb + 8)? as usize, r.u32(vb + 0x18)? as usize);
    let data = match r.ptr(vb + 0x10)? {
        Some(at) => at,
        None => r.ptr(vb + 0x20)?.context("its vertices are missing")?,
    };
    let decl = r.ptr(vb + 0x30)?.context("its vertices have no layout")?;
    let (parts, size) = layout(r.u32(decl)?, r.u32(decl + 8)? as u64 | (r.u32(decl + 12)? as u64) << 32)?;
    ensure!(size == stride, "its vertices take {stride} bytes each, and their layout says {size}");
    let count = r.u32(o + 0x58)? as usize;
    let numbers = r.ptr(ib + 0x10)?.context("its triangles are missing")?;
    ensure!(count % 3 == 0, "{count} corners are not whole triangles");
    let (vertices, indices) = (r.bytes(data, n * stride)?, r.bytes(numbers, 2 * count)?);
    *used += vertices.len() + indices.len();
    ensure!(*used <= r.d.len() + MOST_SHARED, "the geometries use the same vertices over and over");
    let floats = |k: usize, want: u8, what: &str| -> Result<Option<usize>> {
        let Some((at, t)) = parts[k] else { return Ok(None) };
        ensure!(t == want, "its {what} are of type {t}, and vicerpf reads type {want}");
        Ok(Some(at))
    };
    let f = |v: &[u8], at: usize| f32::from_le_bytes(v[at..at + 4].try_into().unwrap());
    let f3 = |at: usize| vertices.chunks_exact(stride).map(|v| [f(v, at), f(v, at + 4), f(v, at + 8)]).collect::<Vec<_>>();
    let position = floats(0, 6, "positions")?.context("its vertices have no position")?;
    let normals = floats(3, 6, "normals")?.map(f3).unwrap_or_default();
    let uvs = floats(6, 5, "texture coordinates")?.map(|at| vertices.chunks_exact(stride).map(|v| [f(v, at), f(v, at + 4)]).collect());
    let indices: Vec<u32> = indices.chunks_exact(2).map(|i| u16::from_le_bytes([i[0], i[1]]) as u32).collect();
    ensure!(indices.iter().all(|&i| (i as usize) < n), "a triangle names a vertex past the {n}");
    let positions = f3(position);
    ensure!(positions.iter().flatten().all(|c| c.is_finite()), "a position is not a number");
    Ok(Geometry { positions, uvs, more_uvs: Vec::new(), normals, indices, shader, joints: Vec::new(), weights: Vec::new() })
}

fn shape(r: &R, o: usize, m: &[f32; 16], depth: usize, out: &mut Collision) -> Result<()> {
    ensure!(depth < 16, "shapes nested deeper than 16");
    let kind = r.u8(o + 0x10)?;
    match kind {
        10 => {
            let Some(children) = r.ptr(o + 0x70)? else { return Ok(()) };
            let matrices = r.ptr(o + 0x78)?;
            for i in 0..r.u16(o + 0xA0)? as usize {
                let Some(c) = r.ptr(children + 8 * i)? else { continue };
                let mut own = IDENTITY;
                if let Some(at) = matrices {
                    for (k, f) in own.iter_mut().enumerate() {
                        *f = r.f32(at + 64 * i + 4 * k)?;
                    }
                }
                shape(r, c, &then(&own, m), depth + 1, out)?;
            }
        }
        4 | 8 => mesh(r, o, m, out)?,
        _ => {
            let kind = match kind { 0 => "sphere", 1 => "capsule", 3 => "box", 12 => "disc", 13 => "cylinder", 15 => "cloth", k => bail!("a shape of kind {k}, which vicerpf does not know") };
            *out.left.entry(kind).or_default() += 1;
        }
    }
    Ok(())
}

fn mesh(r: &R, o: usize, m: &[f32; 16], out: &mut Collision) -> Result<()> {
    let (nv, np) = (r.u32(o + 0xD0)? as usize, r.u32(o + 0xD4)? as usize);
    let (scale, offset) = (r.f3(o + 0x90)?, r.f3(o + 0xA0)?);
    let (Some(vertices), Some(primitives)) = (r.ptr(o + 0xB0)?, r.ptr(o + 0x88)?) else { return Ok(()) };
    let (materials, index) = (r.ptr(o + 0xF0)?, r.ptr(o + 0x118)?);
    let first = out.positions.len();
    let (vertices, primitives) = (r.bytes(vertices, 6 * nv)?, r.bytes(primitives, 16 * np)?);
    ensure!(6 * (first + nv) + 16 * (out.triangles.len() + np) <= r.d.len() + MOST_SHARED, "its shapes use the same triangles over and over");
    out.positions.extend(vertices.chunks_exact(6).map(|v| place(m, std::array::from_fn(|k| i16::from_le_bytes([v[2 * k], v[2 * k + 1]]) as f32 * scale[k] + offset[k]))));
    for (i, p) in primitives.chunks_exact(16).enumerate() {
        let kind = match p[0] & 7 {
            0 => {
                let t = [4, 6, 8].map(|k| (u16::from_le_bytes([p[k], p[k + 1]]) & 0x7FFF) as usize);
                ensure!(t.iter().all(|&v| v < nv), "triangle {i} names a vertex past the {nv}");
                let material = match (materials, index) {
                    (Some(list), Some(index)) => r.u8(list + 8 * r.u8(index + i)? as usize)?,
                    _ => 0,
                };
                out.triangles.push((t.map(|v| (first + v) as u32), material));
                continue;
            }
            1 => "sphere",
            2 => "capsule",
            3 => "box",
            4 => "cylinder",
            k => bail!("primitive {i} is of type {k}, not 0 to 4"),
        };
        *out.left.entry(kind).or_default() += 1;
    }
    Ok(())
}

impl Collision {
    /// The triangles as a drawable, one geometry a material, whose number is the shader's.
    fn drawable(&self, name: &str) -> Drawable {
        let mut by: BTreeMap<u8, Vec<u32>> = BTreeMap::new();
        for (t, m) in &self.triangles {
            by.entry(*m).or_default().extend(t);
        }
        let geometry = |(m, corners): (u8, Vec<u32>)| {
            // only the vertices its triangles use
            let (mut slot, mut positions) = (HashMap::new(), Vec::new());
            let indices = corners.iter().map(|&c| *slot.entry(c).or_insert_with(|| {
                positions.push(self.positions[c as usize]);
                positions.len() as u32 - 1
            })).collect();
            Geometry { positions, uvs: None, more_uvs: Vec::new(), normals: Vec::new(), indices, shader: m as usize, joints: Vec::new(), weights: Vec::new() }
        };
        Drawable { geometries: by.into_iter().map(geometry).collect(), diffuse: vec![None; 256], bump: Vec::new(), bones: Vec::new(), name: name.to_string() }
    }
}

/// `vicerpf gta5 model`: writes the glTF, and the collision's when asked, and says what was left out.
pub fn print(ydr: &Path, out: &Path, collision: Option<&Path>, json: bool) -> Result<()> {
    let shown = || ydr.display().to_string();
    let bytes = std::fs::read(ydr).with_context(shown)?;
    let name = ydr.file_stem().context("no file name")?.to_string_lossy();
    let m = read(&bytes, &name).with_context(shown)?;
    for o in [Some(out), collision].into_iter().flatten() {
        ensure!(o.extension().is_some_and(|e| e.eq_ignore_ascii_case("glb")), "{}: give the .glb file to write", o.display());
        ensure!(!o.exists(), "{} is there already: give another name", o.display());
    }
    ensure!(collision != Some(out), "the model and its collision need two files");
    let others: Vec<String> = m.collision.left.iter().map(|(kind, n)| format!("{n} of kind {kind}")).collect();
    let others = if others.is_empty() { String::new() } else { format!(", only shapes vicerpf does not convert yet ({})", others.join(", ")) };
    ensure!(collision.is_none() || !m.collision.triangles.is_empty(), "{} has no triangles of collision inside{others}: leave out --collision", ydr.display());
    // a model with no textures inside is a good one: a .ytd has them
    let (mut pngs, mut left) = (HashMap::new(), Vec::new());
    if dictionary(&ytd::blocks(&bytes)?.0)?.is_some() {
        match ytd::convert(&bytes) {
            Ok(c) => {
                let (virt, z) = crate::modpack::sized(&c.file).context("the textures do not read back")?;
                for t in crate::texture::dictionary(&XBOX_SERIES, z, virt as usize)? {
                    pngs.insert(joaat(&t.name) as u64, crate::texture::level0(&t).and_then(|l| crate::texture::png(&t, &l))?);
                }
                left = c.left;
            }
            Err(e) => left.push(("its textures".to_string(), format!("{e:#}"))),
        }
    }
    let write = |to: &Path, d: Drawable, tex: &mut dyn FnMut(u64) -> Option<Vec<u8>>| -> Result<()> {
        let glb = model::glb(&name, &[d], tex)?;
        if let Some(dir) = to.parent() {
            std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
        }
        std::fs::write(to, glb).with_context(|| to.display().to_string())
    };
    let count = |f: fn(&Geometry) -> usize| m.drawable.geometries.iter().map(f).sum::<usize>();
    let (vertices, triangles) = (count(|g| g.positions.len()), count(|g| g.indices.len() / 3));
    let (geometries, inside) = (m.drawable.geometries.len(), pngs.len());
    let mut away: Vec<&String> = m.drawable.geometries.iter().filter_map(|g| m.diffuse[g.shader].as_ref()).filter(|n| !pngs.contains_key(&(joaat(n) as u64))).collect();
    away.sort();
    away.dedup();
    write(out, m.drawable, &mut |h| pngs.get(&h).cloned())?;
    if let Some(to) = collision {
        write(to, m.collision.drawable(&name), &mut |_| None)?;
    }
    let mut materials: BTreeMap<u8, usize> = BTreeMap::new();
    for (_, k) in &m.collision.triangles {
        *materials.entry(*k).or_default() += 1;
    }
    if json {
        println!("{}", serde_json::json!({ "file": out, "geometries": geometries, "vertices": vertices, "triangles": triangles, "textures": inside,
            "textures_elsewhere": away, "left_out": left.iter().map(|(n, why)| serde_json::json!({ "name": n, "why": why })).collect::<Vec<_>>(),
            "collision": { "file": collision, "triangles": m.collision.triangles.len(), "materials": materials, "not_converted": m.collision.left } }));
        return Ok(());
    }
    println!("{}: {triangles} triangles, {vertices} vertices, {geometries} geometries, {inside} textures", out.display());
    for n in away {
        println!("  {n}: its pixels are not in the .ydr, look for a .ytd that has it");
    }
    for (n, why) in &left {
        println!("  left out: {n}: {why}");
    }
    if !m.collision.triangles.is_empty() {
        let each: Vec<String> = materials.iter().map(|(k, n)| format!("{n} of material {k}")).collect();
        println!("collision: {} triangles ({}){}", m.collision.triangles.len(), each.join(", "), collision.map_or(", --collision writes them".to_string(), |c| format!(", in {}", c.display())));
    }
    for (kind, n) in &m.collision.left {
        println!("  left out: {n} collision shapes of kind {kind}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `.ydr` made here: a square of two triangles on a shader with the texture inside and a square on one whose
    /// texture is not, a second set of collision shapes under a matrix, and the pixels of the texture.
    fn made() -> (Vec<u8>, Vec<u8>) {
        let (mut v, mut p) = (vec![0u8; 0x100], Vec::new());
        fn put(v: &mut [u8], o: usize, b: &[u8]) {
            v[o..o + b.len()].copy_from_slice(b);
        }
        fn add(v: &mut Vec<u8>, b: &[u8]) -> usize {
            v.resize(v.len().next_multiple_of(16), 0);
            v.extend(b);
            v.len() - b.len()
        }
        let ptr = |o: usize| (0x5000_0000 + o as u64).to_le_bytes();
        let floats = |f: &[f32]| f.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
        // the texture, 16 x 16 A8R8G8B8, one colour, and one that is only named
        let name = add(&mut v, b"Planks\0");
        let texture = add(&mut v, &[0; 0x90]);
        put(&mut v, texture + 0x28, &ptr(name));
        put(&mut v, texture + 0x50, &[16u16, 16, 1, 64].map(u16::to_le_bytes).concat());
        put(&mut v, texture + 0x58, &21u32.to_le_bytes());
        v[texture + 0x5D] = 1;
        put(&mut v, texture + 0x70, &0x6000_0000u64.to_le_bytes());
        p.extend([10u8, 20, 30, 255].repeat(256));
        let list = add(&mut v, &ptr(texture));
        let dictionary = add(&mut v, &[0; 0x40]);
        put(&mut v, dictionary + 0x30, &ptr(list));
        put(&mut v, dictionary + 0x38, &1u16.to_le_bytes());
        let name = add(&mut v, b"far_away\0");
        let named = add(&mut v, &[0; 0x90]);
        put(&mut v, named + 0x28, &ptr(name));
        // two shaders: a parameter of two vectors, then the texture
        let shaders = [texture, named].map(|t| {
            let at = add(&mut v, &[0; 16 * 2 + 16 * 2 + 8]);
            v[at] = 2;
            put(&mut v, at + 8, &ptr(at + 32));
            put(&mut v, at + 24, &ptr(t));
            put(&mut v, at + 64, &[joaat("hardAlphaBlend"), joaat("DiffuseSampler")].map(u32::to_le_bytes).concat());
            let s = add(&mut v, &[0; 0x20]);
            put(&mut v, s, &ptr(at));
            v[s + 0x10] = 2;
            s
        });
        let list = add(&mut v, &shaders.map(ptr).concat());
        let group = add(&mut v, &[0; 0x20]);
        put(&mut v, group + 8, &ptr(dictionary));
        put(&mut v, group + 0x10, &ptr(list));
        put(&mut v, group + 0x18, &2u16.to_le_bytes());
        put(&mut v, 0x10, &ptr(group));
        // two geometries: position, normal, colour, texture coordinates; the second's vertices are at +0x20
        let geometries = [0x10, 0x20].map(|at| {
            let mut data = Vec::new();
            for (x, y) in [(0.0, 0.0), (2.0, 0.0), (2.0, 3.0), (0.0, 3.0)] {
                data.extend(floats(&[x, y, at as f32, 0.0, 0.0, 1.0]));
                data.extend([255; 4]);
                data.extend(floats(&[x / 2.0, y / 3.0]));
            }
            let data = add(&mut v, &data);
            let decl = add(&mut v, &[&0x59u32.to_le_bytes()[..], &36u32.to_le_bytes(), &0x7755_5555_5599_6996u64.to_le_bytes()].concat());
            let vb = add(&mut v, &[0; 0x40]);
            put(&mut v, vb + 8, &36u16.to_le_bytes());
            put(&mut v, vb + at, &ptr(data));
            put(&mut v, vb + 0x18, &4u32.to_le_bytes());
            put(&mut v, vb + 0x30, &ptr(decl));
            let numbers = add(&mut v, &[0u16, 1, 2, 0, 2, 3].map(u16::to_le_bytes).concat());
            let ib = add(&mut v, &[0; 0x20]);
            put(&mut v, ib + 8, &6u32.to_le_bytes());
            put(&mut v, ib + 0x10, &ptr(numbers));
            let g = add(&mut v, &[0; 0x70]);
            put(&mut v, g + 0x18, &ptr(vb));
            put(&mut v, g + 0x38, &ptr(ib));
            put(&mut v, g + 0x58, &[6u32, 2].map(u32::to_le_bytes).concat());
            g
        });
        let list = add(&mut v, &geometries.map(ptr).concat());
        let of = add(&mut v, &[1u16, 0].map(u16::to_le_bytes).concat());
        let model = add(&mut v, &[0; 0x30]);
        put(&mut v, model + 8, &ptr(list));
        put(&mut v, model + 0x10, &2u16.to_le_bytes());
        put(&mut v, model + 0x20, &ptr(of));
        let list = add(&mut v, &ptr(model));
        let level = add(&mut v, &[&ptr(list)[..], &1u64.to_le_bytes()].concat());
        put(&mut v, 0x50, &ptr(level));
        // collision: a mesh of a triangle and a sphere, moved by its matrix, and a box beside it
        let mesh = add(&mut v, &[0; 0x150]);
        v[mesh + 0x10] = 8;
        put(&mut v, mesh + 0x90, &floats(&[0.5, 0.5, 0.5]));
        put(&mut v, mesh + 0xA0, &floats(&[1.0, 2.0, 3.0]));
        put(&mut v, mesh + 0xD0, &[3u32, 2].map(u32::to_le_bytes).concat());
        let primitives = add(&mut v, &[0; 32]);
        // a triangle's area with its low 3 bits clear, and corner 2 with the flag bit
        put(&mut v, primitives, &0x3F80_0008u32.to_le_bytes());
        put(&mut v, primitives + 4, &[0u16, 1, 0x8002].map(u16::to_le_bytes).concat());
        v[primitives + 16] = 1;
        let corners = add(&mut v, &[0i16, 0, 0, 4, 0, 0, 0, -6, 0].map(i16::to_le_bytes).concat());
        let materials = add(&mut v, &[0x0010_0007u64, 0x38].map(u64::to_le_bytes).concat());
        let index = add(&mut v, &[1, 0]);
        for (at, to) in [(0x88, primitives), (0xB0, corners), (0xF0, materials), (0x118, index)] {
            put(&mut v, mesh + at, &ptr(to));
        }
        v[mesh + 0x120] = 2;
        let cube = add(&mut v, &[0; 0x80]);
        v[cube + 0x10] = 3;
        // the files have any number in a matrix's fourth column
        let moved = floats(&[1.0, 0.0, 0.0, f32::NAN, 0.0, 1.0, 0.0, f32::NAN, 0.0, 0.0, 1.0, f32::NAN, 100.0, 0.0, 0.0, f32::NAN]);
        let matrices = add(&mut v, &moved.repeat(2));
        let list = add(&mut v, &[mesh, cube].map(ptr).concat());
        let root = add(&mut v, &[0; 0xB0]);
        v[root + 0x10] = 10;
        put(&mut v, root + 0x70, &ptr(list));
        put(&mut v, root + 0x78, &ptr(matrices));
        put(&mut v, root + 0xA0, &2u16.to_le_bytes());
        put(&mut v, 0xC8, &ptr(root));
        (v, p)
    }

    /// The model, both textures' names and the collision come out where the file has them.
    #[test]
    fn a_ydr_gives_its_model_and_collision() {
        let (v, p) = made();
        let m = read(&ytd::resource(YDR, v, p), "bridge").unwrap();
        let g = &m.drawable.geometries;
        assert_eq!(g.iter().map(|g| (g.shader, g.positions.len(), g.indices.clone())).collect::<Vec<_>>(), [(1, 4, vec![0, 1, 2, 0, 2, 3]), (0, 4, vec![0, 1, 2, 0, 2, 3])]);
        assert_eq!((g[1].positions[2], g[1].normals[2], g[1].uvs.as_ref().unwrap()[2]), ([2.0, 3.0, 32.0], [0.0, 0.0, 1.0], [1.0, 1.0]));
        assert_eq!(m.diffuse, [Some("Planks".to_string()), Some("far_away".to_string())]);
        let c = &m.collision;
        assert_eq!(c.positions, [[101.0, 2.0, 3.0], [103.0, 2.0, 3.0], [101.0, -1.0, 3.0]]);
        assert_eq!(c.triangles, [([0, 1, 2], 0x38)]);
        assert_eq!(c.left, BTreeMap::from([("box", 1), ("sphere", 1)]));
    }

    /// The command writes a glTF that our own reader takes, with the texture in it, and the collision as a second one.
    /// It does not write over a file.
    #[test]
    fn the_command_writes_the_model_with_its_texture() {
        let dir = std::env::temp_dir().join(format!("vicerpf-ydr-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (from, to, solid) = (dir.join("bridge.ydr"), dir.join("bridge.glb"), dir.join("solid.glb"));
        let (v, p) = made();
        std::fs::write(&from, ytd::resource(YDR, v, p)).unwrap();
        let _ = (std::fs::remove_file(&to), std::fs::remove_file(&solid));
        print(&from, &to, Some(&solid), false).unwrap();
        let glb = std::fs::read(&to).unwrap();
        let t = crate::modeledit::model_triangles(&glb).unwrap();
        assert_eq!(t.len(), 4);
        assert_eq!((t[2][1].pos, t[2][1].normal), ([2.0, 0.0, 32.0], [0.0, 0.0, 1.0]));
        assert_eq!(glb.windows(8).filter(|w| w == b"\x89PNG\r\n\x1a\n").count(), 1);
        let t = crate::modeledit::model_triangles(&std::fs::read(&solid).unwrap()).unwrap();
        assert_eq!((t.len(), t[0][2].pos), (1, [101.0, -1.0, 3.0]));
        assert!(print(&from, &to, None, false).unwrap_err().to_string().contains("there already"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What is not handled stops with why, and no changed byte makes it panic.
    #[test]
    fn a_bad_ydr_is_refused() {
        let (v, p) = made();
        let says = |v: &[u8], what: &str| {
            let e = format!("{:#}", read(&ytd::resource(YDR, v.to_vec(), p.clone()), "x").err().unwrap());
            assert!(e.contains(what), "{e}");
        };
        let at = |r: &R, path: &[usize]| path.iter().fold(0, |o, &k| r.ptr(o + k).unwrap().unwrap());
        let r = R { d: &v, virt: v.len() };
        let model = at(&r, &[0x50, 0, 0]);
        let mut skinned = v.clone();
        skinned[model + 0x29] = 1;
        says(&skinned, "moves with bones");
        let mut short = v.clone();
        short[at(&r, &[0x50, 0, 0, 8, 0, 0x18]) + 8] = 40;
        says(&short, "their layout says 36");
        let mut past = v.clone();
        past[at(&r, &[0x50, 0, 0, 8, 0, 0x38, 0x10])] = 9;
        says(&past, "past the 4");
        for i in 0..v.len() {
            let mut v = v.clone();
            v[i] ^= 0xFF;
            let whole = [&v[..], &p].concat();
            let _ = read_blocks(&R { d: &whole, virt: v.len() }, "x");
        }
    }
}
