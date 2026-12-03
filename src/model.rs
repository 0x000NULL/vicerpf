//! Models: drawables (`.zdr`), drawable dictionaries (`.zdd`) and fragments (`.zft`) to glTF binary
//! (`.glb`), with their diffuse textures from the package's texture stores (`data/ttdb/**/*.ttpf`).
//!
//! What is read (docs/FORMAT.md, "Models", has the layouts):
//! - drawables: pointer to the shader group at +0x10, the high-detail model list at +0x50; found by
//!   that shape, so dictionaries and fragments (whose drawables sit inside other structures) need no
//!   parsing of their own. A drawable without shaders (a fragment's child) uses the first one's.
//! - models: geometries (+0x08, count +0x36) and their shader indices (+0x20, u16 each).
//! - geometries: a vertex buffer (+0x08: data +0x18, declaration +0x40: 52 stream offsets, sizes and
//!   formats) and meshlets (+0x40: buffer with a header, 16-byte meshlets, 32-bit triangles of three
//!   7-bit local indices, and u16 vertex references).
//! - positions: 64 bits a vertex (fields of 24, 24 and 16 bits, offset and scale in the stream
//!   header, axis order by header +0x6C) or three floats; UV set 0 (stream 28): 16-bit integers,
//!   8192 a texture.
//!
//! A `.zvert` is a dictionary of vertex buffers alone (other vertices for a model's triangles); its
//! positions go to glTF as points.
//!
//! shortcut: no normals, tangents, colours, skinning or lower LODs: Blender computes normals; the
//! normal stream's packing is not known yet.

use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// joaat("DiffuseTex"): the shader parameter of the base colour map.
const DIFFUSE: u32 = 0xC8E8_C282;

pub struct Geometry {
    pub positions: Vec<[f32; 3]>,
    pub uvs: Option<Vec<[f32; 2]>>,
    pub indices: Vec<u32>,
    pub shader: usize,
}

pub struct Drawable {
    pub geometries: Vec<Geometry>,
    /// Per shader, its diffuse texture's hash (the texture stores' key).
    pub diffuse: Vec<Option<u64>>,
}

struct R<'a> {
    d: &'a [u8],
    virt: usize,
}

impl R<'_> {
    fn u16(&self, o: usize) -> Result<u16> {
        Ok(u16::from_le_bytes(self.d.get(o..o + 2).context("model: read past the end")?.try_into()?))
    }
    fn u32(&self, o: usize) -> Result<u32> {
        Ok(u32::from_le_bytes(self.d.get(o..o + 4).context("model: read past the end")?.try_into()?))
    }
    fn u64(&self, o: usize) -> Result<u64> {
        Ok(u64::from_le_bytes(self.d.get(o..o + 8).context("model: read past the end")?.try_into()?))
    }
    fn f32(&self, o: usize) -> Result<f32> {
        Ok(f32::from_bits(self.u32(o)?))
    }
    /// The virtual-block offset a pointer at `o` points to.
    fn v(&self, o: usize) -> Option<usize> {
        let p = self.u64(o).ok()?;
        (0x5000_0000..0x5000_0000 + self.virt as u64).contains(&p).then(|| (p - 0x5000_0000) as usize)
    }
    /// The entry offset of the physical-block pointer at `o`.
    fn p(&self, o: usize) -> Option<usize> {
        let p = self.u64(o).ok()?;
        (0x6000_0000..0x6000_0000 + (self.d.len() - self.virt) as u64).contains(&p).then(|| self.virt + (p - 0x6000_0000) as usize)
    }
    fn geometry_like(&self, g: usize) -> bool {
        (|| Some(self.p(self.v(g + 8)? + 0x18)? > 0 && self.v(self.v(g + 8)? + 0x40).is_some() && self.p(self.v(self.v(g + 0x40)?)? + 0x18).is_some()))().unwrap_or(false)
    }
    /// The models of the model list at `l`, when it is one.
    fn models(&self, l: usize) -> Option<Vec<usize>> {
        let (a, n) = (self.v(l)?, self.u16(l + 8).ok()? as usize);
        if n == 0 || n > 64 {
            return None;
        }
        let ms: Option<Vec<usize>> = (0..n).map(|i| self.v(a + 8 * i)).collect();
        let ms = ms?;
        for &m in &ms {
            let (ga, gn) = (self.v(m + 8)?, self.u16(m + 0x36).ok()? as usize);
            if gn == 0 || gn > 1024 || !(0..gn).all(|i| self.v(ga + 8 * i).is_some_and(|g| self.geometry_like(g))) {
                return None;
            }
        }
        Some(ms)
    }
}

/// Every drawable of a decoded `.zdr`, `.zdd` or `.zft` entry whose virtual block is `virt` bytes.
pub fn drawables(d: &[u8], virt: usize) -> Result<Vec<Drawable>> {
    ensure!(virt <= d.len(), "virtual block past the end");
    let r = R { d, virt };
    let mut out = Vec::new();
    let mut first_shaders: Option<Vec<Option<u64>>> = None;
    for o in (0..virt.saturating_sub(0x60)).step_by(16) {
        let Some(models) = r.v(o + 0x50).and_then(|l| r.models(l)) else { continue };
        let sg = r.u64(o + 0x10)?;
        let diffuse = match r.v(o + 0x10) {
            Some(sg) => shaders(&r, sg)?,
            None if sg == 0 => first_shaders.clone().unwrap_or_default(),
            None => continue,
        };
        first_shaders.get_or_insert_with(|| diffuse.clone());
        let mut geometries = Vec::new();
        for m in models {
            let (ga, gn) = (r.v(m + 8).unwrap(), r.u16(m + 0x36)? as usize);
            let map = r.v(m + 0x20);
            for i in 0..gn {
                let shader = match map {
                    Some(s) => r.u16(s + 2 * i)? as usize,
                    None => 0,
                };
                let g = r.v(ga + 8 * i).unwrap();
                geometries.push(geometry(&r, g, shader).with_context(|| format!("geometry at 0x{g:x}"))?);
            }
        }
        out.push(Drawable { geometries, diffuse });
    }
    Ok(out)
}

/// Per shader of the shader group at `sg`, its diffuse texture's hash.
fn shaders(r: &R, sg: usize) -> Result<Vec<Option<u64>>> {
    let (Some(a), n) = (r.v(sg + 0x10), r.u16(sg + 0x18)? as usize) else { return Ok(Vec::new()) };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let found = (|| -> Option<u64> {
            let s = r.v(a + 8 * i)?;
            let (texs, params) = (r.v(s + 0x10)?, r.v(s + 0x20)?);
            let count = *r.d.get(params + 1)? as usize;
            (0..count).find_map(|k| {
                let e = params + 8 + 8 * k;
                (r.u32(e).ok()? == DIFFUSE).then_some(())?;
                let t = r.v(texs + 8 * (r.u32(e + 4).ok()? as usize / 4))?;
                r.u64(r.v(t + 0x30)? + 8).ok() // the texture's name record: its hash
            })
        })();
        out.push(found);
    }
    Ok(out)
}

fn geometry(r: &R, g: usize, shader: usize) -> Result<Geometry> {
    let vb = r.v(g + 8).context("no vertex buffer")?;
    let vd = r.p(vb + 0x18).context("vertex data not in the physical block")?;
    let decl = r.v(vb + 0x40).context("no vertex declaration")?;
    let ml = r.v(r.v(g + 0x40).context("no meshlets")?).context("no meshlet buffer")?;
    let md = r.p(ml + 0x18).context("meshlets not in the physical block")?;
    let md_len = r.u32(ml + 8)? as usize * (r.u16(ml + 0xC)? & 0xFFF) as usize;

    // meshlets: { u16 count, u16, u32 triangles, u32 references }, 16 bytes each, triangles, references
    let (cnt, ntri, nref) = (r.u16(md)? as usize, r.u32(md + 4)? as usize, r.u32(md + 8)? as usize);
    let tris = md + 12 + 16 * cnt;
    let refs = tris + 4 * ntri;
    let wide = 12 + 16 * cnt + 4 * ntri + 2 * nref > md_len.max(1) && md_len > 0;
    let rf = |i: usize| -> Result<u32> { if wide { r.u32(refs + 4 * i) } else { Ok(r.u16(refs + 2 * i)? as u32) } };
    // a meshlet's first reference and triangle, as u16s that wrap
    let (mut starts, mut last) = (Vec::with_capacity(cnt), (0usize, 0usize));
    for k in 0..cnt {
        let (mut v, mut t) = (r.u16(md + 12 + 16 * k + 4)? as usize, r.u16(md + 12 + 16 * k + 6)? as usize);
        while v < last.0 { v += 1 << 16 }
        while t < last.1 { t += 1 << 16 }
        starts.push((v, t));
        last = (v, t);
    }
    let mut indices = Vec::with_capacity(3 * ntri);
    for k in 0..cnt {
        let (vb0, t0) = starts[k];
        let (vb1, t1) = if k + 1 < cnt { starts[k + 1] } else { (nref, ntri) };
        ensure!(t0 <= t1 && t1 <= ntri && vb0 <= vb1 && vb1 <= nref, "meshlet {k} out of range");
        for t in t0..t1 {
            let w = r.u32(tris + 4 * t)?;
            for l in [w & 127, (w >> 7) & 127, (w >> 14) & 127] {
                ensure!((l as usize) < vb1 - vb0, "meshlet {k}: index {l} past its {} vertices", vb1 - vb0);
                indices.push(rf(vb0 + l as usize)?);
            }
        }
    }
    let n = indices.iter().max().map_or(0, |&m| m as usize + 1);
    let positions = positions(r, vd, decl, n)?;
    let (usize_, uty) = (r.d[decl + 0xD0 + 28], r.d[decl + 0x104 + 28]);
    let uv0 = vd + r.u32(decl + 4 * 28)? as usize;
    let uvs = match (usize_, uty) {
        (4, 0x26) => Some((0..n).map(|i| Ok([r.u16(uv0 + 4 * i)? as i16 as f32 / 8192.0, r.u16(uv0 + 4 * i + 2)? as i16 as f32 / 8192.0])).collect::<Result<Vec<_>>>()?),
        (8, 0x10) => Some((0..n).map(|i| Ok([r.f32(uv0 + 8 * i)?, r.f32(uv0 + 8 * i + 4)?])).collect::<Result<Vec<_>>>()?),
        _ => None,
    };
    Ok(Geometry { positions, uvs, indices, shader })
}

/// The first `n` positions of the vertex data at `vd`, laid out by the declaration at `decl`.
fn positions(r: &R, vd: usize, decl: usize, n: usize) -> Result<Vec<[f32; 3]>> {
    ensure!(decl + 0x138 <= r.virt, "vertex declaration past the virtual block");
    let (psize, pty) = (r.d[decl + 0xD0], r.d[decl + 0x104]);
    let pos = vd + r.u32(decl)? as usize;
    let mut positions = Vec::with_capacity(n);
    match (psize, pty) {
        (8, 0x10) => {
            // fields: bits 8-31, bits 32-47 above bits 0-7, bits 48-63; header +0x60 offsets, +0x70 scales
            let o = [r.f32(vd + 0x60)?, r.f32(vd + 0x64)?, r.f32(vd + 0x68)?];
            let s = [r.f32(vd + 0x70)?, r.f32(vd + 0x74)?, r.f32(vd + 0x78)?];
            let order: [usize; 3] = match r.u32(vd + 0x6C)? {
                0 => [2, 1, 0], // fields are z, y, x: the 16-bit one is x
                1 => [1, 2, 0], // z, x, y
                2 => [0, 1, 2], // x, y, z
                m => bail!("position axis order {m} is not known"),
            };
            for i in 0..n {
                let q = r.u64(pos + 8 * i)?;
                let f = [((q >> 8) & 0xFF_FFFF) as f32, (((q >> 32) & 0xFFFF) << 8 | (q & 0xFF)) as f32, (q >> 48) as f32];
                let v: Vec<f32> = (0..3).map(|k| f[k] * s[k] + o[k]).collect();
                positions.push([v[order[0]], v[order[1]], v[order[2]]]);
            }
        }
        (12, 6) => {
            for i in 0..n {
                positions.push([r.f32(pos + 12 * i)?, r.f32(pos + 12 * i + 4)?, r.f32(pos + 12 * i + 8)?]);
            }
        }
        (s, t) => bail!("positions of {s} bytes, format 0x{t:x}, are not known"),
    }
    Ok(positions)
}

/// The vertex buffers of a decoded `.zvert` entry (a dictionary of them: pointers at +0x10, count
/// at +0x18), each as a drawable of points: a `.zvert` has no triangles of its own.
pub fn vertex_sets(d: &[u8], virt: usize) -> Result<Vec<Drawable>> {
    ensure!(virt <= d.len(), "virtual block past the end");
    let r = R { d, virt };
    let (Some(a), n) = (r.v(0x10), r.u16(0x18)? as usize) else { bail!("not a vertex buffer dictionary") };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let vb = r.v(a + 8 * i).context("vertex buffer pointer")?;
        let (vd, decl) = (r.p(vb + 0x18).context("vertex data not in the physical block")?, r.v(vb + 0x40).context("no vertex declaration")?);
        ensure!(decl + 0x138 <= r.virt, "vertex declaration past the virtual block");
        // the positions run to the next stream, or to the end of the buffer
        let start = r.u32(decl)? as usize;
        let bytes = r.u32(vb + 8)? as usize * (r.u16(vb + 0xC)? & 0xFFF) as usize;
        let end = (1..52).filter(|&s| r.d[decl + 0xD0 + s] != 0).filter_map(|s| r.u32(decl + 4 * s).ok()).map(|o| o as usize).filter(|&o| o > start).min().unwrap_or(bytes);
        let size = r.d[decl + 0xD0].max(1) as usize;
        let positions = positions(&r, vd, decl, end.saturating_sub(start) / size).with_context(|| format!("vertex buffer {i}"))?;
        out.push(Drawable { geometries: vec![Geometry { positions, uvs: None, indices: Vec::new(), shader: usize::MAX }], diffuse: Vec::new() });
    }
    Ok(out)
}

/// A store's chunk table and texture index, without its data.
struct Meta {
    vsize: u64,
    chunks: Vec<bcpack::ttpf::Chunk>,
    textures: Vec<bcpack::ttpf::Texture>,
}

/// The package's texture stores, by texture hash. Only a store's tables are read, and then the
/// chunks a wanted texture covers.
pub struct Stores {
    files: Vec<PathBuf>,
    index: HashMap<u64, usize>,
    meta: HashMap<usize, Meta>,
    png: HashMap<u64, Option<Vec<u8>>>,
}

fn read_at(f: &mut std::fs::File, at: u64, len: usize) -> Result<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    f.seek(SeekFrom::Start(at))?;
    let mut b = vec![0u8; len];
    f.read_exact(&mut b)?;
    Ok(b)
}

/// A store's tables: the header and chunk table, then the ETPF index it points to.
fn meta(p: &Path) -> Result<Meta> {
    let mut f = std::fs::File::open(p)?;
    let h = read_at(&mut f, 0, 0x18)?;
    ensure!(&h[..4] == b"RDS5", "not an RDS5 store");
    let n = u32::from_le_bytes(h[4..8].try_into()?) as usize;
    ensure!(n < 1 << 24, "chunk table too large");
    let head = bcpack::ttpf::Store::from_bytes(read_at(&mut f, 0, 0x18 + 8 * n)?)?;
    let e = read_at(&mut f, head.etpf_off, 16)?;
    ensure!(&e[..4] == b"ETPF", "no ETPF index");
    let t = u32::from_le_bytes(e[8..12].try_into()?) as usize;
    ensure!(t < 1 << 20, "ETPF index too large");
    let index = bcpack::ttpf::Store { data: read_at(&mut f, head.etpf_off, 16 + 24 * t)?, vsize: head.vsize, chunks: Vec::new(), etpf_off: 0 };
    Ok(Meta { vsize: head.vsize, textures: index.textures()?, chunks: head.chunks })
}

impl Stores {
    /// The stores under `game`/data/ttdb and `game`/pack/*/data/ttdb.
    pub fn open(game: &Path) -> Stores {
        let mut files = Vec::new();
        let mut dirs = vec![game.join("data").join("ttdb")];
        if let Ok(rd) = std::fs::read_dir(game.join("pack")) {
            dirs.extend(rd.flatten().map(|e| e.path().join("data").join("ttdb")));
        }
        while let Some(d) = dirs.pop() {
            for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    dirs.push(p);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttpf")) {
                    files.push(p);
                }
            }
        }
        files.sort();
        let (mut index, mut metas) = (HashMap::new(), HashMap::new());
        for (i, f) in files.iter().enumerate() {
            match meta(f) {
                Ok(m) => {
                    for t in &m.textures {
                        index.entry(t.hash).or_insert(i);
                    }
                    metas.insert(i, m);
                }
                Err(err) => eprintln!("{}: {err:#}", f.display()),
            }
        }
        Stores { files, index, meta: metas, png: HashMap::new() }
    }

    /// A texture as PNG, when a store has it and it decodes.
    pub fn png(&mut self, hash: u64) -> Option<Vec<u8>> {
        if let Some(p) = self.png.get(&hash) {
            return p.clone();
        }
        let got = self.decode(hash).map_err(|e| eprintln!("texture {hash:016x}: {e:#}")).ok().flatten();
        self.png.insert(hash, got.clone());
        got
    }

    fn decode(&self, hash: u64) -> Result<Option<Vec<u8>>> {
        let Some(&i) = self.index.get(&hash) else { return Ok(None) };
        let m = &self.meta[&i];
        let t = m.textures.iter().find(|t| t.hash == hash).unwrap();
        // the texture's virtual range ends where the next one starts
        let end = m.textures.iter().map(|x| x.vstart).filter(|&v| v > t.vstart).min().unwrap_or(m.vsize);
        let first = m.chunks.partition_point(|c| c.vstart <= t.vstart).checked_sub(1).context("texture before the first chunk")?;
        let last = m.chunks.partition_point(|c| c.vstart < end).max(first + 1);
        let base = m.chunks[first].file_off;
        let len = m.chunks[last - 1].file_off + m.chunks[last - 1].file_len - base;
        ensure!(len < 1 << 30, "texture of {len} stored bytes");
        let mut f = std::fs::File::open(&self.files[i])?;
        let mut chunks = m.chunks.clone();
        for c in &mut chunks {
            // chunks outside the range read are put out of reach
            c.file_off = if (first..last).contains(&c.index) { c.file_off - base } else { u64::MAX / 2 };
        }
        let part = bcpack::ttpf::Store { data: read_at(&mut f, base, len as usize)?, vsize: m.vsize, chunks, etpf_off: 0 };
        Ok(Some(crate::texture::store_png(&part, t)?))
    }
}

/// glTF binary of the drawables: a node and mesh per drawable, a primitive per geometry, a material
/// per shader with its diffuse texture (PNG, from `tex`) when there is one. The game's Z-up axes
/// become glTF's Y-up ones.
pub fn glb(name: &str, ds: &[Drawable], tex: &mut dyn FnMut(u64) -> Option<Vec<u8>>) -> Result<Vec<u8>> {
    let mut bin: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut meshes, mut nodes) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut materials, mut textures, mut images) = (Vec::new(), Vec::new(), Vec::new());
    let mut image_of: HashMap<u64, Option<usize>> = HashMap::new();
    let mut view = |bin: &mut Vec<u8>, bytes: &[u8], target: Option<u32>| -> usize {
        while bin.len() % 4 != 0 {
            bin.push(0);
        }
        let mut v = json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len() });
        if let Some(t) = target {
            v["target"] = t.into();
        }
        bin.extend_from_slice(bytes);
        views.push(v);
        views.len() - 1
    };
    for (di, d) in ds.iter().enumerate() {
        let mat_base = materials.len();
        for (si, h) in d.diffuse.iter().enumerate() {
            let mut m = json!({ "name": format!("drawable{di}_shader{si}"), "doubleSided": true,
                "pbrMetallicRoughness": { "metallicFactor": 0.0, "roughnessFactor": 0.8 } });
            if let Some(h) = *h {
                let img = *image_of.entry(h).or_insert_with(|| {
                    tex(h).map(|png| {
                        let v = view(&mut bin, &png, None);
                        images.push(json!({ "name": format!("{h:016x}"), "bufferView": v, "mimeType": "image/png" }));
                        images.len() - 1
                    })
                });
                if let Some(i) = img {
                    textures.push(json!({ "source": i, "sampler": 0 }));
                    m["pbrMetallicRoughness"]["baseColorTexture"] = json!({ "index": textures.len() - 1 });
                }
            }
            materials.push(m);
        }
        let mut prims = Vec::new();
        for g in &d.geometries {
            if g.positions.is_empty() {
                continue;
            }
            let pos: Vec<[f32; 3]> = g.positions.iter().map(|p| [p[0], p[2], -p[1]]).collect();
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for p in &pos {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
            let pv = view(&mut bin, &pos.iter().flatten().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>(), Some(34962));
            accessors.push(json!({ "bufferView": pv, "componentType": 5126, "count": pos.len(), "type": "VEC3", "min": lo, "max": hi }));
            let mut attrs = json!({ "POSITION": accessors.len() - 1 });
            if let Some(uv) = &g.uvs {
                let uvv = view(&mut bin, &uv.iter().flatten().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>(), Some(34962));
                accessors.push(json!({ "bufferView": uvv, "componentType": 5126, "count": uv.len(), "type": "VEC2" }));
                attrs["TEXCOORD_0"] = (accessors.len() - 1).into();
            }
            let mut p = json!({ "attributes": attrs });
            if g.indices.is_empty() {
                p["mode"] = 0.into(); // points
            } else {
                let iv = view(&mut bin, &g.indices.iter().flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>(), Some(34963));
                accessors.push(json!({ "bufferView": iv, "componentType": 5125, "count": g.indices.len(), "type": "SCALAR" }));
                p["indices"] = (accessors.len() - 1).into();
            }
            if g.shader < d.diffuse.len() {
                p["material"] = (mat_base + g.shader).into();
            }
            prims.push(p);
        }
        if prims.is_empty() {
            continue;
        }
        meshes.push(json!({ "name": format!("{name}_{di}"), "primitives": prims }));
        nodes.push(json!({ "name": format!("{name}_{di}"), "mesh": meshes.len() - 1 }));
    }
    ensure!(!meshes.is_empty(), "no geometry");
    let mut doc = json!({
        "asset": { "version": "2.0", "generator": concat!("vicerpf ", env!("CARGO_PKG_VERSION")) },
        "scene": 0,
        "scenes": [{ "nodes": (0..nodes.len()).collect::<Vec<_>>() }],
        "nodes": nodes, "meshes": meshes, "accessors": accessors, "bufferViews": views,
        "buffers": [{ "byteLength": bin.len() }],
    });
    if !materials.is_empty() {
        doc["materials"] = Value::Array(materials);
    }
    if !images.is_empty() {
        doc["images"] = Value::Array(images);
        doc["textures"] = Value::Array(textures);
        doc["samplers"] = json!([{ "wrapS": 10497, "wrapT": 10497 }]);
    }
    let mut js = serde_json::to_vec(&doc)?;
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + js.len() + 8 + bin.len();
    ensure!(total <= u32::MAX as usize, "the model is over 4 GiB");
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(js.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&js);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(d: &mut [u8], o: usize, b: &[u8]) {
        d[o..o + b.len()].copy_from_slice(b);
    }

    /// A drawable built by hand (one model, one geometry, one meshlet of one triangle, positions
    /// packed with the 16-bit field as z) reads back, and its glTF is well formed.
    #[test]
    fn a_drawable_reads_back_and_makes_gltf() {
        const VIRT: usize = 0x380;
        let v = |o: u64| (0x5000_0000 + o).to_le_bytes();
        let p = |o: u64| (0x6000_0000 + o).to_le_bytes();
        let mut d = vec![0u8; VIRT + 0x130];
        put(&mut d, 0x50, &v(0x100)); // drawable: model list
        put(&mut d, 0x100, &v(0x110));
        put(&mut d, 0x108, &1u16.to_le_bytes());
        put(&mut d, 0x110, &v(0x120)); // the model: geometry pointers, their count (+0x10 and +0x36)
        put(&mut d, 0x128, &v(0x158));
        put(&mut d, 0x130, &1u16.to_le_bytes());
        put(&mut d, 0x156, &1u16.to_le_bytes());
        put(&mut d, 0x158, &v(0x160)); // the geometry
        put(&mut d, 0x168, &v(0x1C0));
        put(&mut d, 0x1A0, &v(0x210));
        put(&mut d, 0x1D8, &p(0)); // vertex buffer: data, declaration
        put(&mut d, 0x200, &v(0x240));
        put(&mut d, 0x210, &v(0x220)); // meshlets: their buffer
        put(&mut d, 0x228, &10u32.to_le_bytes());
        put(&mut d, 0x22C, &4u16.to_le_bytes());
        put(&mut d, 0x238, &p(0x100));
        put(&mut d, 0x240, &0x80u32.to_le_bytes()); // declaration: positions, UV set 0
        put(&mut d, 0x240 + 4 * 28, &0x98u32.to_le_bytes());
        (d[0x240 + 0xD0], d[0x240 + 0x104]) = (8, 0x10);
        (d[0x240 + 0xD0 + 28], d[0x240 + 0x104 + 28]) = (4, 0x26);
        let vd = VIRT;
        for (k, f) in [1.0f32, 2.0, 3.0].iter().enumerate() {
            put(&mut d, vd + 0x60 + 4 * k, &f.to_le_bytes());
        }
        put(&mut d, vd + 0x6C, &2u32.to_le_bytes());
        for (k, f) in [0.5f32, 0.25, 2.0].iter().enumerate() {
            put(&mut d, vd + 0x70 + 4 * k, &f.to_le_bytes());
        }
        let fields = [[2u64, 0x1234, 7], [4, 8, 1], [0xFF_FFFF, 0xFF_FFFF, 0xFFFF]];
        for (i, f) in fields.iter().enumerate() {
            let q = f[0] << 8 | (f[1] >> 8) << 32 | (f[1] & 0xFF) | f[2] << 48;
            put(&mut d, vd + 0x80 + 8 * i, &q.to_le_bytes());
            put(&mut d, vd + 0x98 + 4 * i, &(4096i16 * i as i16).to_le_bytes());
            put(&mut d, vd + 0x9A + 4 * i, &(-8192i16).to_le_bytes());
        }
        let md = VIRT + 0x100;
        put(&mut d, md, &1u16.to_le_bytes());
        put(&mut d, md + 4, &1u32.to_le_bytes());
        put(&mut d, md + 8, &3u32.to_le_bytes());
        put(&mut d, md + 28, &(1u32 << 7 | 2 << 14).to_le_bytes());
        for i in 0..3u16 {
            put(&mut d, md + 32 + 2 * i as usize, &i.to_le_bytes());
        }

        let ds = drawables(&d, VIRT).unwrap();
        assert_eq!(ds.len(), 1);
        let g = &ds[0].geometries[0];
        assert_eq!(g.indices, [0, 1, 2]);
        assert_eq!(g.positions[0], [2.0, 0x1234 as f32 * 0.25 + 2.0, 17.0]);
        assert_eq!(g.positions[2], [0xFF_FFFF as f32 * 0.5 + 1.0, 0xFF_FFFF as f32 * 0.25 + 2.0, 65535.0 * 2.0 + 3.0]);
        assert_eq!(g.uvs.as_ref().unwrap()[1], [0.5, -1.0]);

        let glb = glb("t", &ds, &mut |_| None).unwrap();
        assert_eq!(&glb[..4], b"glTF");
        assert_eq!(u32::from_le_bytes(glb[8..12].try_into().unwrap()) as usize, glb.len());
        let n = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        let doc: Value = serde_json::from_slice(&glb[20..20 + n]).unwrap();
        assert_eq!(doc["accessors"][0]["count"], 3);
        assert_eq!(doc["accessors"][0]["min"][1], 5.0); // z up became y up
    }

    /// Every model and `.zvert` of the package (VICERPF_GAME_DIR; virtual blocks only): a model's
    /// geometry count at +0x10 against the one the game's drawable constructor 0x14054BF10 takes at
    /// +0x36, in the four model lists of every drawable found by its shape (a model list at +0x50, as
    /// `drawables` finds them); and the bits above the low 12 of a buffer's u16 at +0x0C, which the
    /// game's buffer constructor 0x144EC59E0 masks off.
    #[test]
    #[ignore]
    fn the_games_counts_agree_with_the_ones_read() {
        let (mut models, mut counts, mut buffers, mut high) = (0, Vec::new(), 0, Vec::new());
        crate::tests::virtual_blocks(&[2, 3, 4, 18], |name, ty, d, virt| {
            let r = R { d, virt };
            let mut bufs = std::collections::BTreeSet::new();
            if ty == 18 {
                if let Some(a) = r.v(0x10) {
                    bufs.extend((0..r.u16(0x18).unwrap() as usize).filter_map(|i| r.v(a + 8 * i)));
                }
            }
            let mut seen = std::collections::BTreeSet::new();
            for o in (0..virt.saturating_sub(0x60)).step_by(16).filter(|o| ty != 18 && r.v(o + 0x50).and_then(|l| r.models(l)).is_some()) {
                for l in [0x50, 0x58, 0x60, 0x68] {
                    for m in r.v(o + l).and_then(|l| r.models(l)).unwrap_or_default().into_iter().filter(|&m| seen.insert(m)) {
                        let (n, game) = (r.u16(m + 0x10).unwrap(), r.u16(m + 0x36).unwrap());
                        models += 1;
                        if n != game {
                            counts.push(format!("{name}: model at 0x{m:x}: +0x10 {n}, +0x36 {game}"));
                        }
                        for i in 0..n.max(game) as usize {
                            let Some(g) = r.v(r.v(m + 8).unwrap() + 8 * i) else { continue };
                            bufs.extend(r.v(g + 8));
                            bufs.extend(r.v(g + 0x40).and_then(|x| r.v(x)));
                        }
                    }
                }
            }
            for b in bufs {
                buffers += 1;
                let u = r.u16(b + 0xC).unwrap();
                if u >> 12 != 0 {
                    high.push(format!("{name}: buffer at 0x{b:x}: u16 0x{u:04x}"));
                }
            }
        });
        println!("{models} models, {} with +0x10 != +0x36; {buffers} buffers, {} with bits above the low 12 set", counts.len(), high.len());
        for x in counts.iter().take(20).chain(high.iter().take(20)) {
            println!("  {x}");
        }
        assert!(models > 0 && counts.is_empty() && high.is_empty());
    }
}
