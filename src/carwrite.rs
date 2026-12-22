//! Writes one geometry of a vehicle model anew, with its own numbers of vertices, triangles and meshlets, which
//! `modeledit` does not do. The geometry has to follow one bone as a whole. A new vertex takes what the mesh
//! does not say (colours, a texture coordinate set left out) from the closest vertex of the entry's own. The
//! new buffers go to the end of the physical block and the old ones stay where they are, unused, so every other
//! part of the entry keeps its bytes. The result has another physical length: `to_sized` stores it with both
//! lengths (docs/FORMAT.md, "Writing a geometry with other counts").

use crate::model::R;
use crate::modeledit::{encode_normal, field_axes, fields, pack, FIELD_MAX};
use anyhow::{ensure, Context, Result};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The most vertices and the most triangles of a meshlet.
const MESHLET: usize = 128;
/// The texture coordinate sets' slots in the declaration.
const UV: [usize; 4] = [28, 29, 30, 31];
/// The physical block is stored in blocks of this size and a rest; no buffer may lie across the two.
const BLOCK: usize = 0x10000;

#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub level: usize,
    pub model: usize,
    pub geometry: usize,
}

#[derive(Clone, Debug)]
pub struct Vertex {
    pub position: [f64; 3],
    pub normal: [f64; 3],
    pub tangent: [f64; 3],
    /// Texture coordinate sets 0 to 3; one left out is the closest vertex's.
    pub uv: [Option<[f64; 2]>; 4],
}

/// A triangle's corners run so that `cross(b - a, c - a)` points out of the body.
#[derive(Clone, Debug, Default)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub triangles: Vec<[u32; 3]>,
}

struct Meshlet {
    triangles: Vec<[u32; 3]>,
    /// Vertex numbers, in the order the triangles first name them.
    references: Vec<u32>,
}

/// The entry of `virt` virtual bytes with `mesh` in the geometry at `at`; `keep` leaves the geometry's own
/// triangles in it and adds the mesh to them, else the mesh replaces them.
pub fn write(data: &[u8], virt: usize, at: Place, mesh: &Mesh, keep: bool) -> Result<Vec<u8>> {
    ensure!(virt <= data.len(), "virtual block past the end");
    check(mesh)?;
    let r = R { d: data, virt };
    let drawable = r.v(0x18).context("the entry has no drawable")?;
    let models = model_list(&r, drawable, at.level)?.with_context(|| format!("the entry has no level {}", at.level))?;
    let model = *models.get(at.model).with_context(|| format!("level {} has no model {}", at.level, at.model))?;
    let count = r.u16(model + 0x36)? as usize;
    ensure!(at.geometry < count, "the model has {count} geometries, no geometry {}", at.geometry);
    let g = r.v(r.v(model + 8).context("model without geometries")? + 8 * at.geometry).context("geometry pointer")?;
    let vb = r.v(g + 8).context("no vertex buffer")?;
    let decl = r.v(vb + 0x40).context("no vertex declaration")?;
    let vd = r.p(vb + 0x18).context("vertex data not in the physical block")?;
    let mo = r.v(g + 0x40).context("no meshlets")?;
    let mb = r.v(mo).context("no meshlet buffer")?;
    let md = r.p(mb + 0x18).context("meshlets not in the physical block")?;
    ensure!(r.u16(vb + 0xC)? & 0xFFF == 4 && r.u16(mb + 0xC)? & 0xFFF == 4, "the geometry's buffers are not counted in units of 4 bytes");
    not_shared(&r, drawable, g, [vb, decl, mo, mb])?;

    // the entry's own meshlets
    let flags = r.u16(md + 2)?;
    ensure!(flags >> 13 == 7, "the geometry does not follow one bone as a whole (meshlet flags 0x{flags:04x})");
    let bone = flags >> 1 & 0xFFF;

    // the streams
    let word = r.u32(decl + 0x138)?;
    let n = (word >> 10) as usize;
    ensure!(n > 0, "the geometry has no vertices of its own to take the rest from");
    let streams: BTreeMap<usize, (usize, usize)> =
        (0..52).filter(|&s| data[decl + 0xD0 + s] != 0).map(|s| Ok((s, (r.u32(decl + 4 * s)? as usize, data[decl + 0xD0 + s] as usize)))).collect::<Result<_>>()?;
    ensure!(!streams.contains_key(&20), "the geometry's vertices follow bones of their own");
    for (s, size, format) in [(0, 8, 0x10), (4, 4, 0x29), (9, 4, 0x18), (28, 4, 0x26), (29, 4, 0x26), (30, 4, 0x26), (31, 4, 0x26)] {
        let (z, f) = (data[decl + 0xD0 + s], data[decl + 0x104 + s]);
        ensure!((z, f) == (size, format) || z == 0 && s > 4, "vertex stream {s} of {z} bytes, format 0x{f:x}, is not handled");
    }
    for (s, (o, z)) in &streams {
        ensure!(vd + o + n * z <= data.len(), "vertex stream {s} runs past the end");
    }
    ensure!(vd + 128 <= data.len(), "the vertex data's header runs past the end");
    let own = if keep { read_meshlets(&r, md, n)? } else { Vec::new() };
    let raw = |s: usize, i: usize| -> &[u8] {
        let (o, z) = streams[&s];
        &data[vd + o + i * z..vd + o + (i + 1) * z]
    };

    // positions: the entry's grid, and on an axis where a vertex leaves it a grid of the new extent
    let axes = field_axes(r.u32(vd + 0x6C)?)?;
    let mut grid = Grid { offset: [r.f32(vd + 0x60)?, r.f32(vd + 0x64)?, r.f32(vd + 0x68)?], scale: [r.f32(vd + 0x70)?, r.f32(vd + 0x74)?, r.f32(vd + 0x78)?], axes };
    ensure!(grid.offset.iter().chain(&grid.scale).all(|c| c.is_finite()), "the geometry's position grid is not a number");
    let stored: Vec<u64> = (0..n).map(|i| r.u64(vd + streams[&0].0 + 8 * i)).collect::<Result<_>>()?;
    let old: Vec<[f64; 3]> = stored.iter().map(|&q| grid.unpack(q)).collect();
    let first = if keep { n } else { 0 };
    let total = first + mesh.vertices.len();
    ensure!(total <= 65_536, "{total} vertices are more than the 65,536 a geometry can hold");
    let wanted: Vec<[f64; 3]> = old[..first].iter().copied().chain(mesh.vertices.iter().map(|v| v.position)).collect();
    let refitted = grid.refit(&wanted);
    let packed: Vec<u64> = (0..total).map(|i| if i < first && !refitted { stored[i] } else { grid.pack(wanted[i]) }).collect();
    let positions: Vec<[f64; 3]> = packed.iter().map(|&q| grid.unpack(q)).collect();

    // the triangles
    limits(own.iter().map(|m| m.triangles.len()).sum::<usize>() + mesh.triangles.len(), 0)?;
    let mut meshlets = own;
    meshlets.extend(group(mesh, &positions[first..]).into_iter().map(|ts| meshlet(ts.iter().map(|&t| mesh.triangles[t].map(|v| v + first as u32)).collect())));
    let triangles: usize = meshlets.iter().map(|m| m.triangles.len()).sum();
    let references: usize = meshlets.iter().map(|m| m.references.len()).sum();
    limits(triangles, references)?;

    // the vertex data
    let near = Nearest::new(&old);
    let donors: Vec<usize> = mesh.vertices.iter().map(|v| near.find(v.position)).collect();
    let mut vertex_data = data[vd..vd + 128].to_vec();
    for k in 0..3 {
        put(&mut vertex_data, 0x60 + 4 * k, &grid.offset[k].to_le_bytes());
        put(&mut vertex_data, 0x70 + 4 * k, &grid.scale[k].to_le_bytes());
    }
    let mut offsets = BTreeMap::new();
    for &s in streams.keys() {
        vertex_data.resize(vertex_data.len().next_multiple_of(4), 0);
        offsets.insert(s, vertex_data.len());
        for i in 0..first {
            if s == 0 {
                vertex_data.extend(packed[i].to_le_bytes());
            } else {
                vertex_data.extend(raw(s, i));
            }
        }
        for (i, v) in mesh.vertices.iter().enumerate() {
            let donor = raw(s, donors[i]);
            let old_word = || u32::from_le_bytes(donor.try_into().unwrap());
            match (s, UV.iter().position(|&u| u == s).and_then(|u| v.uv[u])) {
                (0, _) => vertex_data.extend(packed[first + i].to_le_bytes()),
                (4, _) => vertex_data.extend(encode_normal(0x29, 1 << 31, unit(v.normal).map(|c| c as f32)).unwrap().to_le_bytes()),
                (9, _) => {
                    let f = unit(v.tangent).map(|c| ((c * 0.5 + 0.5) * 1023.0).round_ties_even() as u32);
                    vertex_data.extend((old_word() & 0xC000_0000 | f[0] | f[1] << 10 | f[2] << 20).to_le_bytes());
                }
                (_, Some(uv)) => {
                    for c in uv {
                        let q = (c * 8192.0).round_ties_even();
                        ensure!((-32768.0..=32767.0).contains(&q), "vertex {i}: the texture coordinate {c} is outside -4 to 4");
                        vertex_data.extend((q as i16).to_le_bytes());
                    }
                }
                _ => vertex_data.extend(donor),
            }
        }
    }
    // the header names each stream again, by half its offset
    for k in 0..23 {
        let w = r.u32(vd + 4 * k)?;
        if w != 0 {
            let s = streams.iter().find(|(_, (o, _))| *o == 2 * (w >> 8) as usize).with_context(|| format!("word {k} of the vertex data names no stream"))?.0;
            put(&mut vertex_data, 4 * k, &((offsets[s] as u32 / 2) << 8 | w & 0xFF).to_le_bytes());
        }
    }
    let meshlet_data = meshlet_block(&meshlets, &positions, flags, bone)?;

    // both buffers, after everything the physical block holds
    let (places, length) = lay_out(data.len() - virt, [vertex_data.len(), meshlet_data.len()]);
    let mut out = data.to_vec();
    out.resize(virt + length, 0);
    for (buffer, (bytes, start)) in [(vb, (&vertex_data, places[0])), (mb, (&meshlet_data, places[1]))] {
        put(&mut out, virt + start, bytes);
        put(&mut out, buffer + 0x18, &(0x6000_0000 + start as u64).to_le_bytes());
        put(&mut out, buffer + 8, &(bytes.len().div_ceil(4) as u32).to_le_bytes());
    }
    for (s, o) in &offsets {
        put(&mut out, decl + 4 * s, &(*o as u32).to_le_bytes());
    }
    put(&mut out, decl + 0x138, &((total as u32) << 10 | word & 0x3FF).to_le_bytes());
    put(&mut out, mo + 8, &(meshlets.len() as u16).to_le_bytes());
    put(&mut out, mo + 0xA, &(triangles as u16).to_le_bytes());
    put(&mut out, mo + 0xC, &((references as u32) << 8 | r.u32(mo + 0xC)? & 0x8000_00FF).to_le_bytes());

    // the bounds; the box is that of the vertices the triangles use
    let used: BTreeSet<u32> = meshlets.iter().flat_map(|m| m.references.iter().copied()).collect();
    let (lo, hi) = bounds(used.iter().map(|&v| positions[v as usize]));
    let (lo, hi) = (lo.map(|c| c as f32), hi.map(|c| c as f32));
    put_bounds(&mut out, &r, drawable, model, count, at.geometry, lo, hi)?;
    for b in tilted_boxes(&r, drawable, at)? {
        let rows = [[lo[0], lo[1], lo[2], 0.0], [hi[0], hi[1], hi[2], 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
        put(&mut out, b, &rows.iter().flatten().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>());
    }
    Ok(out)
}

/// The blocks as a sized resource file, which may have another physical length than the package's entry
/// (`modpack::sized` reads it).
pub fn to_sized(blocks: &[u8], virt: usize) -> Vec<u8> {
    let mut out = b"VRES".to_vec();
    for w in [1, virt as u32, (blocks.len() - virt) as u32] {
        out.extend(w.to_le_bytes());
    }
    out.extend(blocks);
    out
}

/// The triangles are a u16 of the meshlet object, a meshlet's first reference has 17 bits.
fn limits(triangles: usize, references: usize) -> Result<()> {
    ensure!(triangles <= 65_535, "{triangles} triangles are more than the 65,535 a geometry can hold");
    ensure!(references <= 131_071, "{references} vertex references are more than the 131,071 a geometry can hold");
    Ok(())
}

fn check(mesh: &Mesh) -> Result<()> {
    ensure!(!mesh.triangles.is_empty(), "the mesh has no triangles");
    ensure!(mesh.triangles.len() <= 65_535, "{} triangles are more than the 65,535 a geometry can hold", mesh.triangles.len());
    for (i, v) in mesh.vertices.iter().enumerate() {
        let numbers = v.position.iter().chain(&v.normal).chain(&v.tangent).chain(v.uv.iter().flatten().flatten());
        ensure!(numbers.clone().all(|c| c.is_finite()), "vertex {i} has a value that is not a number");
        ensure!(v.position.iter().all(|c| c.abs() < 127.0), "vertex {i} is more than 127 m from the model's origin");
        ensure!([v.normal, v.tangent].iter().all(|n| dot(*n, *n) > 1e-12), "vertex {i} has a normal or tangent without length");
    }
    for (i, t) in mesh.triangles.iter().enumerate() {
        ensure!(t.iter().all(|&v| (v as usize) < mesh.vertices.len()), "triangle {i} names a vertex the mesh does not have");
        ensure!(t[0] != t[1] && t[1] != t[2] && t[2] != t[0], "triangle {i} names a vertex twice");
    }
    Ok(())
}

/// The models of a level of the drawable at `d`; none when it has no such level.
fn model_list(r: &R, d: usize, level: usize) -> Result<Option<Vec<usize>>> {
    ensure!(level < 4, "a drawable has levels 0 to 3, no level {level}");
    match r.v(d + 0x50 + 8 * level) {
        Some(l) => Ok(Some(r.models(l).with_context(|| format!("the model list of level {level} does not read"))?)),
        None => Ok(None),
    }
}

/// Refuses a geometry that shares one of `parts` with another geometry: writing it would break the other.
fn not_shared(r: &R, drawable: usize, own: usize, parts: [usize; 4]) -> Result<()> {
    let mut seen = 0;
    for level in 0..4 {
        for m in model_list(r, drawable, level)?.unwrap_or_default() {
            let ga = r.v(m + 8).context("model without geometries")?;
            for i in 0..r.u16(m + 0x36)? as usize {
                let g = r.v(ga + 8 * i).context("geometry pointer")?;
                seen += (g == own) as usize;
                let vb = r.v(g + 8).context("no vertex buffer")?;
                let mo = r.v(g + 0x40).context("no meshlets")?;
                let theirs = [Some(vb), r.v(vb + 0x40), Some(mo), r.v(mo)];
                ensure!(g == own || !theirs.iter().zip(parts).any(|(a, b)| *a == Some(b)), "the geometry shares its buffers with another one");
            }
        }
    }
    ensure!(seen == 1, "the geometry is in {seen} places of the entry");
    Ok(())
}

/// The meshlets of the block at `md`, a triangle's corners as numbers of the geometry's `n` vertices.
fn read_meshlets(r: &R, md: usize, n: usize) -> Result<Vec<Meshlet>> {
    let (count, triangles, references) = (r.u16(md)? as usize, r.u32(md + 4)? as usize, r.u32(md + 8)? as usize);
    let (tris, refs) = (md + 12 + 16 * count, md + 12 + 16 * count + 4 * triangles);
    // before any memory is asked for by these counts
    ensure!(refs + 2 * references <= r.d.len(), "the meshlets run past the end");
    let mut starts = Vec::with_capacity(count + 1);
    for k in 0..count {
        let (w, f) = (r.u16(md + 12 + 16 * k)? as usize, r.u16(md + 16 + 16 * k)? as usize);
        starts.push((f | (w >> 14 & 1) << 16, r.u16(md + 18 + 16 * k)? as usize));
    }
    starts.push((references, triangles));
    let mut out = Vec::with_capacity(count);
    for (k, w) in starts.windows(2).enumerate() {
        let ((r0, t0), (r1, t1)) = (w[0], w[1]);
        ensure!(r0 <= r1 && t0 <= t1 && r1 <= references && t1 <= triangles, "meshlet {k} is out of range");
        let mut ts = Vec::with_capacity(t1 - t0);
        for t in t0..t1 {
            let w = r.u32(tris + 4 * t)? as usize;
            let mut corners = [0; 3];
            for (c, l) in corners.iter_mut().zip([w & 127, w >> 7 & 127, w >> 14 & 127]) {
                ensure!(l < r1 - r0, "meshlet {k}: index {l} past its {} vertices", r1 - r0);
                let v = r.u16(refs + 2 * (r0 + l))?;
                ensure!((v as usize) < n, "meshlet {k} names vertex {v}, the geometry has {n}");
                *c = v as u32;
            }
            ts.push(corners);
        }
        if !ts.is_empty() {
            out.push(meshlet(ts));
        }
    }
    Ok(out)
}

fn meshlet(triangles: Vec<[u32; 3]>) -> Meshlet {
    let mut seen = BTreeSet::new();
    let references = triangles.iter().flatten().copied().filter(|&v| seen.insert(v)).collect();
    Meshlet { triangles, references }
}

/// The mesh's triangles in groups of up to 128 triangles and 128 vertices. A group starts at the first triangle
/// left and grows by the triangle next to it that adds the fewest vertices, then the closest one; with none next
/// to it, by the closest one left. Vertices at one position count as neighbours (a hard edge has two of each).
/// The triangles of a group are in the mesh's order.
fn group(mesh: &Mesh, positions: &[[f64; 3]]) -> Vec<Vec<usize>> {
    let key = |v: u32| positions[v as usize].map(f64::to_bits);
    let mut around: HashMap<[u64; 3], Vec<usize>> = HashMap::new();
    for (t, c) in mesh.triangles.iter().enumerate() {
        for &v in c {
            around.entry(key(v)).or_default().push(t);
        }
    }
    let centre: Vec<[f64; 3]> = mesh.triangles.iter().map(|t| [0, 1, 2].map(|k| t.iter().map(|&v| positions[v as usize][k]).sum::<f64>() / 3.0)).collect();
    let mut left: BTreeSet<usize> = (0..mesh.triangles.len()).collect();
    let mut out = Vec::new();
    while let Some(&start) = left.iter().next() {
        let (mut ts, mut vs, mut next, mut sum) = (Vec::new(), BTreeSet::new(), BTreeSet::new(), [0.0; 3]);
        let mut take = Some(start);
        while let Some(t) = take {
            left.remove(&t);
            next.remove(&t);
            ts.push(t);
            for k in 0..3 {
                sum[k] += centre[t][k];
            }
            for &v in &mesh.triangles[t] {
                if vs.insert(v) {
                    next.extend(around[&key(v)].iter().copied().filter(|t| left.contains(t)));
                }
            }
            if ts.len() == MESHLET {
                break;
            }
            let middle = sum.map(|s| s / ts.len() as f64);
            let added = |t: usize| mesh.triangles[t].iter().filter(|v| !vs.contains(v)).count();
            let better = |a: &usize, b: &usize| distance(centre[*a], middle).total_cmp(&distance(centre[*b], middle)).then(a.cmp(b));
            take = next.iter().copied().min_by(|a, b| added(*a).cmp(&added(*b)).then(better(a, b)));
            if take.is_none() {
                take = left.iter().copied().min_by(better);
            }
            take = take.filter(|&t| vs.len() + added(t) <= MESHLET);
        }
        ts.sort_unstable();
        out.push(ts);
    }
    out
}

/// The meshlet buffer of a geometry that follows `bone` as a whole: the header, a record a meshlet, the
/// triangles, the references and the bone table.
fn meshlet_block(meshlets: &[Meshlet], positions: &[[f64; 3]], flags: u16, bone: u16) -> Result<Vec<u8>> {
    ensure!(meshlets.len() <= 65_535, "{} meshlets are more than the 65,535 a geometry can hold", meshlets.len());
    let triangles: usize = meshlets.iter().map(|m| m.triangles.len()).sum();
    let references: usize = meshlets.iter().map(|m| m.references.len()).sum();
    let mut out = Vec::new();
    out.extend((meshlets.len() as u16).to_le_bytes());
    out.extend(flags.to_le_bytes());
    out.extend((triangles as u32).to_le_bytes());
    out.extend((references as u32).to_le_bytes());
    let (mut r0, mut t0) = (0usize, 0usize);
    for (k, m) in meshlets.iter().enumerate() {
        ensure!(m.references.len() <= MESHLET && m.triangles.len() <= MESHLET, "meshlet {k} is too large");
        let points = m.references.iter().map(|&v| positions[v as usize]);
        let (lo, hi) = bounds(points.clone());
        // the centre is a cell of a sixteenth of a metre
        let cell = [0, 1, 2].map(|a| ((lo[a] + hi[a]) / 2.0 * 16.0).floor());
        ensure!(cell.iter().all(|c| (-2048.0..2048.0).contains(c)), "meshlet {k} is more than 128 m from the model's origin");
        let centre = cell.map(|c| (c + 0.5) / 16.0);
        let radius = points.map(|p| distance(centre, p)).fold(0.0, f64::max).sqrt();
        let cell = cell.map(|c| (c + 2048.0) as u32);
        out.extend(((m.triangles.len() as u16 - 1) << 7 | (m.references.len() as u16 - 1) | ((r0 >> 16) as u16) << 14).to_le_bytes());
        out.extend(half_up(radius).to_le_bytes());
        out.extend((r0 as u16).to_le_bytes());
        out.extend((t0 as u16).to_le_bytes());
        out.extend((cell[0] | cell[1] << 12).to_le_bytes());
        out.extend((cell[2] as u16).to_le_bytes());
        // no cone of normals: the meshlet draws from every side
        out.extend(0u16.to_le_bytes());
        r0 += m.references.len();
        t0 += m.triangles.len();
    }
    for (k, m) in meshlets.iter().enumerate() {
        let local: HashMap<u32, u32> = m.references.iter().enumerate().map(|(i, &v)| (v, i as u32)).collect();
        for t in &m.triangles {
            let [a, b, c] = t.map(|v| local[&v]);
            out.extend((a | b << 7 | c << 14 | (k as u32 & 0x7FF) << 21).to_le_bytes());
        }
    }
    for m in meshlets {
        out.extend(m.references.iter().flat_map(|&v| (v as u16).to_le_bytes()));
    }
    // the table follows the references at once; the buffer's length counts it from a multiple of 4
    let length = (out.len().next_multiple_of(4) + 2 * meshlets.len()).next_multiple_of(16);
    out.extend(meshlets.iter().flat_map(|_| bone.to_le_bytes()));
    out.resize(length, 0);
    Ok(out)
}

/// `x` as a half-float, rounded up.
fn half_up(x: f64) -> u16 {
    let e = if x > 0.0 { (x.log2().floor() as i32).max(-14) } else { return 0 };
    let f = ((x / 2f64.powi(e) - 1.0) * 1024.0).ceil() as i32;
    (((e + 15) << 10) + f) as u16
}

/// Where buffers of `sizes` bytes go after `old` bytes, on multiples of 16, and the block's new length. None lies
/// across the last multiple of 64 KiB, where the stored blocks end and the rest begins; the shortest such block.
/// The entry's page map has a slot for each memory block of the old length, one for its whole 64 KiB blocks and one
/// for the rest, so the new length has as many: whole blocks alone stay whole blocks alone.
fn lay_out(old: usize, sizes: [usize; 2]) -> ([usize; 2], usize) {
    let mut best: Option<([usize; 2], usize)> = None;
    for choice in 0..8 {
        let step = |bit: usize| if choice >> bit & 1 == 1 { BLOCK } else { 16 };
        let a = old.next_multiple_of(step(0));
        let b = (a + sizes[0]).next_multiple_of(step(1));
        let end = (b + sizes[1]).next_multiple_of(step(2));
        let rest = end / BLOCK * BLOCK;
        let whole = |start: usize, size: usize| start >= rest || start + size <= rest;
        if whole(a, sizes[0]) && whole(b, sizes[1]) && best.is_none_or(|(_, l)| end < l) {
            best = Some(([a, b], end));
        }
    }
    let (starts, mut end) = best.expect("a block without a rest has no buffer across it");
    let blocks = |v: usize| (v & 0xFFFF_0000 != 0) as usize + (v & 0xFFF0 != 0) as usize;
    if blocks(end) > blocks(old) {
        end = end.next_multiple_of(BLOCK);
    } else if blocks(end) < blocks(old) {
        end += 16;
    }
    (starts, end)
}

/// Writes the geometry's own box; the model's box, the drawable's box and its sphere only grow. The entry's root
/// has a copy of the sphere at +0x80, which stays one.
#[allow(clippy::too_many_arguments)]
fn put_bounds(out: &mut [u8], r: &R, drawable: usize, model: usize, count: usize, geometry: usize, lo: [f32; 3], hi: [f32; 3]) -> Result<()> {
    let boxes = r.v(model + 0x18).context("the model has no box")?;
    let read = |at: usize| -> Result<([f32; 3], [f32; 3])> { Ok(([r.f32(at)?, r.f32(at + 4)?, r.f32(at + 8)?], [r.f32(at + 16)?, r.f32(at + 20)?, r.f32(at + 24)?])) };
    let copy = r.d.get(0x80..0x90) == r.d.get(drawable + 0x20..drawable + 0x30);
    let mut write = |at: usize, lo: [f32; 3], hi: [f32; 3], own: bool| {
        for k in 0..3 {
            put(out, at + 4 * k, &lo[k].to_le_bytes());
            put(out, at + 16 + 4 * k, &hi[k].to_le_bytes());
        }
        if own {
            put(out, at + 12, &lo[0].to_le_bytes());
            put(out, at + 28, &hi[0].to_le_bytes());
        }
    };
    let grown = |(a, b): ([f32; 3], [f32; 3])| {
        let new = ([0, 1, 2].map(|k| a[k].min(lo[k])), [0, 1, 2].map(|k| b[k].max(hi[k])));
        (new != (a, b)).then_some(new)
    };
    if count == 1 {
        read(boxes)?;
        write(boxes, lo, hi, true);
    } else {
        read(boxes + 32 * (geometry + 1))?;
        write(boxes + 32 * (geometry + 1), lo, hi, true);
        if let Some((a, b)) = grown(read(boxes)?) {
            write(boxes, a, b, true);
        }
    }
    if let Some((a, b)) = grown(read(drawable + 0x30)?) {
        write(drawable + 0x30, a, b, false);
        let half = [0, 1, 2].map(|k| (b[k] as f64 - a[k] as f64) / 2.0);
        for k in 0..3 {
            put(out, drawable + 0x20 + 4 * k, &((a[k] as f64 + half[k]) as f32).to_le_bytes());
        }
        put(out, drawable + 0x2C, &(dot(half, half).sqrt() as f32).to_le_bytes());
        if copy {
            out.copy_within(drawable + 0x20..drawable + 0x30, 0x80);
        }
    }
    Ok(())
}

/// Where the tilted boxes of the geometry lie: the drawable's extension (+0xB0) numbers its models over all
/// levels, their geometries, and each geometry's boxes. None without an extension.
fn tilted_boxes(r: &R, drawable: usize, at: Place) -> Result<Vec<usize>> {
    let Some(e) = r.v(drawable + 0xB0) else { return Ok(Vec::new()) };
    let first = |list: usize, i: usize, inner: usize| -> Result<usize> {
        let a = r.v(e + list).context("the drawable's numbers of models and geometries do not read")?;
        let (start, end) = (r.u16(a + 4 * i)? as usize, r.u16(a + 4 * i + 2)? as usize);
        ensure!(start + inner < end, "the drawable's numbers of models and geometries do not fit its models");
        Ok(start + inner)
    };
    let geometry = first(0x20, first(0x10, at.level, at.model)?, at.geometry)?;
    let (Some(ranges), Some(boxes)) = (r.v(e + 0x30), r.v(e + 0x40)) else { return Ok(Vec::new()) };
    let (start, end) = (r.u16(ranges + 4 * geometry)? as usize, r.u16(ranges + 4 * geometry + 2)? as usize);
    ensure!(start <= end && boxes + 0x50 * end <= r.virt, "the geometry's tilted boxes are out of range");
    Ok((start..end).map(|i| boxes + 0x50 * i).collect())
}

/// The grid the packed positions lie on; `axes` is the axis each of the three fields holds.
struct Grid {
    offset: [f32; 3],
    scale: [f32; 3],
    axes: [usize; 3],
}

impl Grid {
    fn unpack(&self, q: u64) -> [f64; 3] {
        let (f, mut p) = (fields(q), [0.0; 3]);
        for k in 0..3 {
            p[self.axes[k]] = f[k] as f64 * self.scale[k] as f64 + self.offset[k] as f64;
        }
        p
    }

    fn cell(&self, k: usize, p: [f64; 3]) -> f64 {
        ((p[self.axes[k]] - self.offset[k] as f64) / self.scale[k] as f64).round_ties_even()
    }

    fn pack(&self, p: [f64; 3]) -> u64 {
        pack([0, 1, 2].map(|k| self.cell(k, p).clamp(0.0, FIELD_MAX[k]) as u64))
    }

    /// Fits the fields that do not hold every one of `points` to them; whether any changed.
    fn refit(&mut self, points: &[[f64; 3]]) -> bool {
        let mut any = false;
        for k in 0..3 {
            if points.iter().all(|&p| (0.0..=FIELD_MAX[k]).contains(&self.cell(k, p))) {
                continue;
            }
            let (lo, hi) = points.iter().map(|p| p[self.axes[k]]).fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(v), h.max(v)));
            self.offset[k] = lo as f32;
            self.scale[k] = (((hi - lo) / FIELD_MAX[k]) as f32).max(1e-9);
            any = true;
        }
        any
    }
}

/// Finds the closest of some points; of several as close, the first.
struct Nearest<'a> {
    points: &'a [[f64; 3]],
    /// By x, then number.
    sorted: Vec<usize>,
}

impl<'a> Nearest<'a> {
    fn new(points: &'a [[f64; 3]]) -> Self {
        let mut sorted: Vec<usize> = (0..points.len()).collect();
        sorted.sort_by(|&a, &b| points[a][0].total_cmp(&points[b][0]).then(a.cmp(&b)));
        Nearest { points, sorted }
    }

    fn find(&self, p: [f64; 3]) -> usize {
        let middle = self.sorted.partition_point(|&i| self.points[i][0] < p[0]);
        let mut best = (f64::MAX, usize::MAX);
        let mut look = |i: usize| {
            if (self.points[i][0] - p[0]).powi(2) > best.0 {
                return false;
            }
            let d = distance(self.points[i], p);
            if (d, i) < best {
                best = (d, i);
            }
            true
        };
        let _ = self.sorted[middle..].iter().all(|&i| look(i));
        let _ = self.sorted[..middle].iter().rev().all(|&i| look(i));
        best.1
    }
}

fn put(d: &mut [u8], at: usize, bytes: &[u8]) {
    d[at..at + bytes.len()].copy_from_slice(bytes);
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The square of the distance.
fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    dot(d, d)
}

fn unit(v: [f64; 3]) -> [f64; 3] {
    let l = dot(v, v).sqrt();
    v.map(|c| c / l)
}

fn bounds(points: impl Iterator<Item = [f64; 3]>) -> ([f64; 3], [f64; 3]) {
    points.fold(([f64::MAX; 3], [f64::MIN; 3]), |(lo, hi), p| ([0, 1, 2].map(|k| lo[k].min(p[k])), [0, 1, 2].map(|k| hi[k].max(p[k]))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model;

    const VIRT: usize = 0x1000;
    const DRAWABLE: usize = 0x320;
    const SECOND: Place = Place { level: 0, model: 0, geometry: 1 };
    /// slot, bytes, format, header word, header code
    const STREAMS: [(usize, usize, u8, usize, u32); 6] = [(0, 8, 0x10, 0, 0x42), (4, 4, 0x29, 2, 0x21), (9, 4, 0x18, 11, 0x27), (24, 4, 0x1C, 1, 0x26), (28, 4, 0x26, 3, 0x28), (33, 2, 0x0E, 17, 0x42)];

    /// A box of six sides with hard edges, as a mesh.
    fn cuboid(lo: [f64; 3], hi: [f64; 3]) -> Mesh {
        let mut mesh = Mesh::default();
        for axis in 0..3 {
            for side in [-1.0, 1.0] {
                let (mut n, mut u) = ([0.0; 3], [0.0; 3]);
                (n[axis], u[(axis + 1) % 3]) = (side, 1.0);
                let w = [n[1] * u[2] - n[2] * u[1], n[2] * u[0] - n[0] * u[2], n[0] * u[1] - n[1] * u[0]];
                let first = mesh.vertices.len() as u32;
                for (a, b) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                    let position = [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0 + (hi[k] - lo[k]) / 2.0 * (n[k] + a * u[k] + b * w[k]));
                    let uv = [1.0, 1.0 / 7.0, 1.0 / 5.5, 1.0 / 6.0].map(|c| Some([a * 0.15 * c, b * 0.15 * c]));
                    mesh.vertices.push(Vertex { position, normal: n, tangent: u, uv });
                }
                mesh.triangles.extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
            }
        }
        mesh
    }

    /// A ball of `rings` by `around` squares, its vertices shared.
    fn ball(rings: u32, around: u32, middle: [f64; 3], radius: f64) -> Mesh {
        let mut mesh = Mesh::default();
        for i in 0..=rings {
            for j in 0..around {
                let (p, t) = ((i as f64 + 0.5) / (rings + 1) as f64 * std::f64::consts::PI, j as f64 / around as f64 * std::f64::consts::TAU);
                let normal = [p.sin() * t.cos(), p.sin() * t.sin(), p.cos()];
                mesh.vertices.push(Vertex { position: [0, 1, 2].map(|k| middle[k] + radius * normal[k]), normal, tangent: [-t.sin(), t.cos(), 0.0], uv: [None; 4] });
            }
        }
        for (i, j) in (0..rings).flat_map(|i| (0..around).map(move |j| (i, j))) {
            let [a, b, c, d] = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)].map(|(i, j)| i * around + j % around);
            mesh.triangles.extend([[a, b, c], [a, c, d]]);
        }
        mesh
    }

    /// An entry of one drawable: one model of two geometries, each a square of four vertices on bone 5, with
    /// boxes, the numbers of the extension and a tilted box for each geometry.
    fn fixture() -> Vec<u8> {
        let v = |o: usize| (0x5000_0000 + o as u64).to_le_bytes();
        let p = |o: usize| (0x6000_0000 + o as u64).to_le_bytes();
        let f = |a: &[f32]| a.iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
        let mut d = vec![0u8; VIRT + 0x400];
        // the page map says one virtual block and one physical one
        put(&mut d, 0x08, &v(0x40));
        put(&mut d, 0x48, &[1, 1]);
        put(&mut d, 0x18, &v(DRAWABLE));
        put(&mut d, 0x80, &f(&[0.5, 0.5, 0.0, 1.5]));
        put(&mut d, DRAWABLE + 0x20, &f(&[0.5, 0.5, 0.0, 1.5]));
        put(&mut d, DRAWABLE + 0x30, &f(&[-1.0, -1.0, -1.0, 0.0, 1.0, 1.0, 1.0, 0.0]));
        put(&mut d, DRAWABLE + 0x50, &v(0x100));
        put(&mut d, DRAWABLE + 0xB0, &v(0x200));
        put(&mut d, 0x100, &v(0x110));
        put(&mut d, 0x108, &1u16.to_le_bytes());
        put(&mut d, 0x110, &v(0x120));
        put(&mut d, 0x128, &v(0x160));
        put(&mut d, 0x138, &v(0x180));
        put(&mut d, 0x156, &2u16.to_le_bytes());
        put(&mut d, 0x180, &f(&[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0].repeat(3)));
        for (list, at, pairs) in [(0x10, 0x250, vec![0u16, 1]), (0x20, 0x258, vec![0, 2]), (0x30, 0x260, vec![0, 1, 1, 2])] {
            put(&mut d, 0x200 + list, &v(at));
            put(&mut d, at, &pairs.iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>());
        }
        put(&mut d, 0x240, &v(0x280));
        for i in 0..2 {
            let g = 0x400 + 0x400 * i;
            let (vb, decl, mo, mb) = (g + 0x80, g + 0x100, g + 0x280, g + 0x2C0);
            put(&mut d, 0x160 + 8 * i, &v(g));
            put(&mut d, g + 8, &v(vb));
            put(&mut d, g + 0x40, &v(mo));
            put(&mut d, vb + 8, &0x40u32.to_le_bytes());
            put(&mut d, vb + 0xC, &4u16.to_le_bytes());
            put(&mut d, vb + 0x18, &p(0x200 * i));
            put(&mut d, vb + 0x40, &v(decl));
            put(&mut d, mo, &v(mb));
            put(&mut d, mo + 8, &1u16.to_le_bytes());
            put(&mut d, mo + 0xA, &2u16.to_le_bytes());
            put(&mut d, mo + 0xC, &(4u32 << 8 | 0x8000_0080).to_le_bytes());
            put(&mut d, mb + 8, &0x10u32.to_le_bytes());
            put(&mut d, mb + 0xC, &4u16.to_le_bytes());
            put(&mut d, mb + 0x18, &p(0x200 * i + 0x180));
            let vd = VIRT + 0x200 * i;
            for s in 0..52 {
                put(&mut d, decl + 4 * s, &0x80u32.to_le_bytes());
            }
            put(&mut d, decl + 0x138, &(4u32 << 10 | 26 << 2 | 1).to_le_bytes());
            let mut at = 0x80;
            for (s, size, format, word, code) in STREAMS {
                put(&mut d, decl + 4 * s, &(at as u32).to_le_bytes());
                (d[decl + 0xD0 + s], d[decl + 0x104 + s]) = (size as u8, format);
                put(&mut d, vd + 4 * word, &((at as u32 / 2) << 8 | code).to_le_bytes());
                at += 4 * size;
            }
            put(&mut d, vd + 23 * 4, &0x200u32.to_le_bytes());
            put(&mut d, vd + 0x60, &f(&[-1.0, -1.0, -1.0]));
            put(&mut d, vd + 0x6C, &2u32.to_le_bytes());
            put(&mut d, vd + 0x70, &f(&[2.0 / 16_777_215.0, 2.0 / 16_777_215.0, 2.0 / 65_535.0, 4.0]));
            let grid = Grid { offset: [-1.0; 3], scale: [2.0 / 16_777_215.0, 2.0 / 16_777_215.0, 2.0 / 65_535.0], axes: [0, 1, 2] };
            for (k, q) in [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]].into_iter().enumerate() {
                put(&mut d, vd + 0x80 + 8 * k, &grid.pack(q).to_le_bytes());
                put(&mut d, vd + 0xA0 + 4 * k, &(1u32 << 31 | 511 | 511 << 10).to_le_bytes());
                put(&mut d, vd + 0xB0 + 4 * k, &((k as u32) << 30 | 1023 | 511 << 10 | 511 << 20).to_le_bytes());
                put(&mut d, vd + 0xC0 + 4 * k, &(0x1111_1111 * (k as u32 + 1)).to_le_bytes());
                put(&mut d, vd + 0xD0 + 4 * k, &(k as u32 * 0x0400_0200).to_le_bytes());
                put(&mut d, vd + 0xE0 + 2 * k, &(k as u16 + 7).to_le_bytes());
            }
            let block = meshlet_block(&[meshlet(vec![[0, 1, 2], [0, 2, 3]])], &[[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], 0xE00A, 5).unwrap();
            put(&mut d, vd + 0x180, &block);
        }
        for i in 0..2 {
            put(&mut d, 0x280 + 0x50 * i, &f(&[9.0; 20]));
        }
        d
    }

    // read here and not through the writer's own readers
    fn word16(d: &[u8], at: usize) -> u16 {
        u16::from_le_bytes(d[at..at + 2].try_into().unwrap())
    }

    fn word32(d: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(d[at..at + 4].try_into().unwrap())
    }

    fn float(d: &[u8], at: usize) -> f64 {
        f32::from_bits(word32(d, at)) as f64
    }

    fn error(d: &[u8], at: Place, mesh: &Mesh) -> String {
        format!("{:#}", write(d, VIRT, at, mesh, true).unwrap_err())
    }

    /// Every vertex is in its meshlet's sphere, its geometry's box and its tilted box, and the bones are the block's.
    fn check_bounds(d: &[u8], meshlets: usize) {
        let r = R { d, virt: VIRT };
        let geometry = &model::drawables(d, VIRT).unwrap()[0].geometries[1];
        let (vb, mb) = (0x880, 0xAC0);
        let md = r.p(mb + 0x18).unwrap();
        assert_eq!(r.u16(md).unwrap() as usize, meshlets);
        let read = read_meshlets(&r, md, geometry.positions.len()).unwrap();
        for (k, m) in read.iter().enumerate() {
            let at = md + 12 + 16 * k;
            let xy = r.u32(at + 8).unwrap();
            let centre = [xy & 0xFFF, xy >> 12, r.u16(at + 12).unwrap() as u32].map(|c| (c as f64 - 2047.5) / 16.0);
            let radius = half::f16::from_bits(r.u16(at + 2).unwrap()).to_f64();
            for &v in &m.references {
                let p = geometry.positions[v as usize].map(|c| c as f64);
                assert!(distance(centre, p).sqrt() <= radius + 1e-6);
                for (lo, hi) in [(0x180 + 64, 0x180 + 80), (0x280 + 0x50, 0x280 + 0x60), (DRAWABLE + 0x30, DRAWABLE + 0x40)] {
                    for c in 0..3 {
                        assert!(p[c] >= r.f32(lo + 4 * c).unwrap() as f64 - 1e-6 && p[c] <= r.f32(hi + 4 * c).unwrap() as f64 + 1e-6);
                    }
                }
            }
            let table = md + 12 + 16 * read.len() + 4 * r.u32(md + 4).unwrap() as usize + 2 * r.u32(md + 8).unwrap() as usize;
            assert_eq!(r.u16(table + 2 * k).unwrap(), 5);
        }
        for b in [vb, mb] {
            let (start, size) = (r.p(b + 0x18).unwrap() - VIRT, 4 * r.u32(b + 8).unwrap() as usize);
            let rest = (d.len() - VIRT) / BLOCK * BLOCK;
            assert!(start >= rest || start + size <= rest);
        }
    }

    #[test]
    fn a_box_joins_a_geometry() {
        let d = fixture();
        let mesh = cuboid([-0.25, -0.5, 0.25], [0.5, 0.25, 0.75]);
        let out = write(&d, VIRT, SECOND, &mesh, true).unwrap();
        assert_eq!(out, write(&d, VIRT, SECOND, &mesh, true).unwrap());
        let gs = &model::drawables(&out, VIRT).unwrap()[0].geometries;
        assert_eq!((gs[0].positions.len(), gs[0].indices.len()), (4, 6));
        assert_eq!((gs[1].positions.len(), gs[1].indices.len()), (28, 42));
        for (i, v) in mesh.vertices.iter().enumerate() {
            for k in 0..3 {
                assert!((gs[1].positions[4 + i][k] as f64 - v.position[k]).abs() < 2e-5);
                assert!((gs[1].normals[4 + i][k] as f64 - v.normal[k]).abs() < 3e-3);
            }
            assert!((gs[1].uvs.as_ref().unwrap()[4 + i][0] as f64 - v.uv[0].unwrap()[0]).abs() < 1e-4);
        }
        check_bounds(&out, 2);
        // the streams the header names are the declaration's, a vertex takes the rest of the closest one
        let r = R { d: &out, virt: VIRT };
        let vd = r.p(0x880 + 0x18).unwrap();
        for (s, size, _, word, code) in STREAMS {
            let o = r.u32(0x900 + 4 * s).unwrap();
            assert_eq!((r.u32(vd + 4 * word).unwrap(), o % 4), ((o / 2) << 8 | code, 0));
            assert_eq!(&out[vd + o as usize..][..4 * size], &d[VIRT + 0x200 + R { d: &d, virt: VIRT }.u32(0x900 + 4 * s).unwrap() as usize..][..4 * size]);
        }
        let near = (0..4).min_by(|a, b| distance(gs[1].positions[*a].map(f64::from), mesh.vertices[1].position).total_cmp(&distance(gs[1].positions[*b].map(f64::from), mesh.vertices[1].position))).unwrap();
        let colour = vd + r.u32(0x900 + 4 * 24).unwrap() as usize;
        assert_eq!(r.u32(colour + 4 * 5).unwrap(), 0x1111_1111 * (near as u32 + 1));
        // the counts: two triangles and twelve, four references and 24, in the meshlet object and in the block
        assert_eq!((word16(&out, 0xA80 + 8), word16(&out, 0xA80 + 0xA)), (2, 14));
        assert_eq!(word32(&out, 0xA80 + 0xC), 28 << 8 | 0x8000_0080);
        let md = VIRT + word32(&out, 0xAC0 + 0x18) as usize - 0x6000_0000;
        assert_eq!((word16(&out, md), word32(&out, md + 4), word32(&out, md + 8)), (2, 14, 28));
        // the tilted box: the square and the box in it, not tilted, the fourth floats 0
        let tilted = [[-0.25, -0.5, 0.0, 0.0], [1.0, 1.0, 0.75, 0.0], [1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
        for (i, want) in tilted.into_iter().flatten().enumerate() {
            let near = if i < 8 { 2e-5 } else { 0.0 };
            assert!((float(&out, 0x2D0 + 4 * i) - want).abs() <= near, "float {i} of the tilted box");
        }
        // everything else keeps its bytes: the old physical block, the first geometry, the drawable's bounds
        assert_eq!(out[VIRT..d.len()], d[VIRT..]);
        let own = |o: usize| (0x180..0x1A0).contains(&o) || (0x1C0..0x1E0).contains(&o) || (0x2D0..0x320).contains(&o) || (0x880..0xAE0).contains(&o);
        assert!((0..VIRT).all(|o| own(o) || out[o] == d[o]));
    }

    #[test]
    fn the_axis_with_sixteen_bits_stays_the_donors() {
        // the word at +0x6C: 0 stores (z, y, x), 1 stores (z, x, y), the last one with 16 bits
        for (mode, axes) in [(0u32, [2usize, 1, 0]), (1, [2, 0, 1])] {
            let (mut d, vd) = (fixture(), VIRT + 0x200);
            put(&mut d, vd + 0x6C, &mode.to_le_bytes());
            let old = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]];
            for (k, p) in old.into_iter().enumerate() {
                let cells = [0, 1, 2].map(|f| ((p[axes[f]] + 1.0) / 2.0 * FIELD_MAX[f]).round() as u64);
                put(&mut d, vd + 0x80 + 8 * k, &pack(cells).to_le_bytes());
            }
            // the first box fits the donor's grid, the second leaves it on every axis
            for mesh in [cuboid([-0.25, -0.5, 0.25], [0.5, 0.25, 0.75]), cuboid([-1.25, -2.5, 0.25], [0.5, 0.25, 3.75])] {
                let out = write(&d, VIRT, SECOND, &mesh, true).unwrap();
                let r = R { d: &out, virt: VIRT };
                assert_eq!(r.u32(r.p(0x880 + 0x18).unwrap() + 0x6C).unwrap(), mode);
                let g = &model::drawables(&out, VIRT).unwrap()[0].geometries[1];
                for (got, want) in g.positions.iter().zip(old.into_iter().chain(mesh.vertices.iter().map(|v| v.position))) {
                    assert!((0..3).all(|k| (got[k] as f64 - want[k]).abs() < 4e-5), "{mode}: {got:?} for {want:?}");
                }
                check_bounds(&out, 2);
            }
        }
        let mut d = fixture();
        put(&mut d, VIRT + 0x200 + 0x6C, &3u32.to_le_bytes());
        assert_eq!(error(&d, SECOND, &cuboid([0.0; 3], [0.5; 3])), "position axis order 3 is not known");
    }

    #[test]
    fn a_ball_replaces_a_geometry_and_widens_the_bounds() {
        let d = fixture();
        let mesh = ball(39, 64, [0.0, -2.0, 0.5], 1.5);
        let out = write(&d, VIRT, SECOND, &mesh, false).unwrap();
        let g = &model::drawables(&out, VIRT).unwrap()[0].geometries[1];
        assert_eq!((g.positions.len(), g.indices.len()), (2560, 3 * 4992));
        // the same triangles, in another order
        let turn = |t: [u32; 3]| { let k = (0..3).min_by_key(|&k| t[k]).unwrap(); [t[k], t[(k + 1) % 3], t[(k + 2) % 3]] };
        let mut a: Vec<_> = mesh.triangles.iter().map(|&t| turn(t)).collect();
        let mut b: Vec<_> = g.indices.chunks(3).map(|t| turn([t[0], t[1], t[2]])).collect();
        (a.sort_unstable(), b.sort_unstable());
        assert_eq!(a, b);
        let r = R { d: &out, virt: VIRT };
        let count = r.u16(0xA80 + 8).unwrap() as usize;
        assert!((39..80).contains(&count), "{count} meshlets");
        check_bounds(&out, count);
        for at in [0x180, DRAWABLE + 0x30] {
            assert!((r.f32(at + 4).unwrap() + 3.5).abs() < 0.01 && r.f32(at + 0x14).unwrap() == 1.0);
        }
        // the counts, from the first word of each meshlet
        let md = VIRT + word32(&out, 0xAC0 + 0x18) as usize - 0x6000_0000;
        let words: Vec<u32> = (0..count).map(|k| word16(&out, md + 12 + 16 * k) as u32).collect();
        assert_eq!(words.iter().map(|w| (w >> 7 & 127) + 1).sum::<u32>(), 4992);
        assert_eq!((word16(&out, 0xA80 + 0xA), word32(&out, md + 4)), (4992, 4992));
        let references: u32 = words.iter().map(|w| (w & 127) + 1).sum();
        assert_eq!((word32(&out, 0xA80 + 0xC), word32(&out, md + 8)), (references << 8 | 0x8000_0080, references));
        // the drawable's box was -1 to 1 on each axis; the sphere is the middle and half the diagonal of the new one
        let mut square = 0.0;
        for k in 0..3 {
            let lo = mesh.vertices.iter().map(|v| v.position[k]).fold(-1.0, f64::min);
            let hi = mesh.vertices.iter().map(|v| v.position[k]).fold(1.0, f64::max);
            assert!((float(&out, DRAWABLE + 0x20 + 4 * k) - (lo + hi) / 2.0).abs() < 1e-4);
            square += (hi - lo) * (hi - lo) / 4.0;
        }
        assert!(square > 9.0 && (float(&out, DRAWABLE + 0x2C) - square.sqrt()).abs() < 1e-4);
        // the root's copy of it follows, but not one that was something else
        assert_eq!(out[0x80..0x90], out[DRAWABLE + 0x20..DRAWABLE + 0x30]);
        let mut other = d.clone();
        other[0x84] ^= 1;
        let out = write(&other, VIRT, SECOND, &mesh, false).unwrap();
        assert_eq!(out[0x80..0x90], other[0x80..0x90]);
        assert_ne!(out[DRAWABLE + 0x20..DRAWABLE + 0x30], d[DRAWABLE + 0x20..DRAWABLE + 0x30]);
    }

    /// The memory blocks the game makes of a physical block of `length` bytes.
    fn memory_blocks(length: usize) -> usize {
        [length / 0x1_0000, length % 0x1_0000 / 16].iter().filter(|&&n| n > 0).count()
    }

    #[test]
    fn the_page_map_has_a_slot_for_every_block() {
        let mesh = cuboid([-0.25, -0.5, 0.25], [0.5, 0.25, 0.75]);
        // whole blocks, a rest alone that grows past 64 KiB, and both
        for (old, new) in [(0x3_0000, 0x4_0000), (0xFF00, 0x2_0000), (0x400, 0x900), (0x3_0400, 0x3_0900)] {
            let mut d = fixture();
            d.resize(VIRT + old, 0);
            let out = write(&d, VIRT, SECOND, &mesh, true).unwrap();
            assert_eq!(memory_blocks(out.len() - VIRT), memory_blocks(old), "0x{old:x}");
            assert!((new - 0x200..=new).contains(&(out.len() - VIRT)), "0x{old:x} grew to 0x{:x}", out.len() - VIRT);
            check_bounds(&out, 2);
        }
    }

    #[test]
    fn a_count_past_the_file_is_refused() {
        let mesh = cuboid([0.0; 3], [0.5; 3]);
        for at in [4, 8] {
            let mut d = fixture();
            d[VIRT + 0x380 + at + 3] = 0xFF;
            assert_eq!(error(&d, SECOND, &mesh), "the meshlets run past the end");
        }
    }

    #[test]
    fn a_vertex_header_past_the_end_is_refused() {
        // the streams fit in the last 64 bytes, the 128 bytes of the header do not
        let mut d = fixture();
        let last = d.len() - VIRT - 64;
        put(&mut d, 0x880 + 0x18, &(0x6000_0000 + last as u64).to_le_bytes());
        for (s, ..) in STREAMS {
            put(&mut d, 0x900 + 4 * s, &0u32.to_le_bytes());
        }
        assert_eq!(error(&d, SECOND, &cuboid([0.0; 3], [0.5; 3])), "the vertex data's header runs past the end");
    }

    #[test]
    fn a_box_past_the_end_is_refused() {
        // no file `write` takes gets here, its vertex data lies behind the box
        let mut d = fixture()[..VIRT].to_vec();
        put(&mut d, 0x138, &(0x5000_0000 + VIRT as u64 - 16).to_le_bytes());
        let mut out = d.clone();
        let result = put_bounds(&mut out, &R { d: &d, virt: VIRT }, DRAWABLE, 0x120, 1, 0, [0.0; 3], [1.0; 3]);
        assert_eq!(result.unwrap_err().to_string(), "model: read past the end");
        assert!(out == d);
    }

    #[test]
    fn a_grid_that_is_not_a_number_is_refused() {
        for at in [0x60, 0x74] {
            let mut d = fixture();
            put(&mut d, VIRT + 0x200 + at, &f32::NAN.to_le_bytes());
            assert_eq!(error(&d, SECOND, &cuboid([0.0; 3], [0.5; 3])), "the geometry's position grid is not a number");
        }
    }

    #[test]
    fn a_reference_past_the_vertices_is_refused() {
        let mut d = fixture();
        // the header, one meshlet, two triangles, then the third reference
        put(&mut d, VIRT + 0x380 + 12 + 16 + 8 + 4, &4u16.to_le_bytes());
        assert_eq!(error(&d, SECOND, &cuboid([0.0; 3], [0.5; 3])), "meshlet 0 names vertex 4, the geometry has 4");
    }

    #[test]
    fn a_changed_byte_does_not_stop_the_program() {
        let (d, mesh) = (fixture(), cuboid([-1.25, -0.5, 0.25], [0.5, 0.25, 0.75]));
        let (mut written, mut refused) = (0, 0);
        for at in 0..d.len() {
            for value in [0, 1, 0x7F, 0xFF, d[at] ^ 0x80, d[at].wrapping_add(1), d[at].wrapping_sub(1)] {
                let mut other = d.clone();
                other[at] = value;
                for keep in [true, false] {
                    match std::panic::catch_unwind(|| write(&other, VIRT, SECOND, &mesh, keep)) {
                        Ok(Ok(_)) => written += 1,
                        Ok(Err(_)) => refused += 1,
                        Err(_) => panic!("byte 0x{at:x} as 0x{value:02x}, keep {keep}"),
                    }
                }
            }
        }
        assert!(written > 1000 && refused > 1000, "{written} written, {refused} refused");
    }

    #[test]
    fn the_first_reference_has_seventeen_bits() {
        // 1,300 loose sheets of 24 used vertices and 16 triangles
        let mut mesh = Mesh::default();
        for s in 0..1300u32 {
            let first = mesh.vertices.len() as u32;
            for k in 0..25 {
                let position = [(k % 5) as f64 * 0.01 + (s % 40) as f64 * 0.05 - 1.0, (k / 5) as f64 * 0.01 + (s / 40) as f64 * 0.05 - 1.0, 0.5];
                mesh.vertices.push(Vertex { position, normal: [0.0, 0.0, 1.0], tangent: [1.0, 0.0, 0.0], uv: [None; 4] });
            }
            for q in (0..20).filter(|q| q % 5 != 4) {
                mesh.triangles.push([q, q + 1, q + 6].map(|k| first + k));
            }
        }
        // each sheet three times over: 62,400 triangles, 93,600 references
        let sets: Vec<Vec<[u32; 3]>> = (0..3).flat_map(|_| mesh.triangles.chunks(16)).map(|c| c.to_vec()).collect();
        let meshlets: Vec<Meshlet> = sets.iter().cloned().map(meshlet).collect();
        let positions: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| v.position).collect();
        let mut block = meshlet_block(&meshlets, &positions, 0xE00A, 5).unwrap();
        assert!(meshlets.iter().map(|m| m.references.len()).sum::<usize>() == 93_600);
        block.splice(..0, vec![0; 16]);
        let read = read_meshlets(&R { d: &block, virt: 16 }, 16, positions.len()).unwrap();
        assert_eq!(read.iter().map(|m| m.triangles.clone()).collect::<Vec<_>>(), sets);
    }

    #[test]
    fn what_a_geometry_cannot_hold_is_refused() {
        let d = fixture();
        let mesh = cuboid([0.0; 3], [0.5; 3]);
        let mut many = mesh.clone();
        many.triangles = mesh.triangles.iter().copied().cycle().take(65_536).collect();
        assert_eq!(error(&d, SECOND, &many), "65536 triangles are more than the 65,535 a geometry can hold");
        many.triangles.truncate(65_534);
        assert_eq!(error(&d, SECOND, &many), "65536 triangles are more than the 65,535 a geometry can hold");
        many = mesh.clone();
        many.vertices.resize(65_533, mesh.vertices[0].clone());
        assert_eq!(error(&d, SECOND, &many), "65537 vertices are more than the 65,536 a geometry can hold");
        assert!(limits(65_535, 131_071).is_ok());
        assert_eq!(limits(3, 131_072).unwrap_err().to_string(), "131072 vertex references are more than the 131,071 a geometry can hold");
        many = mesh.clone();
        many.triangles[3][1] = 24;
        assert_eq!(error(&d, SECOND, &many), "triangle 3 names a vertex the mesh does not have");
        many = mesh.clone();
        many.vertices[2].uv[0] = Some([4.5, 0.0]);
        assert_eq!(error(&d, SECOND, &many), "vertex 2: the texture coordinate 4.5 is outside -4 to 4");
        many = mesh.clone();
        many.vertices[2].position[1] = f64::NAN;
        assert_eq!(error(&d, SECOND, &many), "vertex 2 has a value that is not a number");
        assert_eq!(error(&d, Place { geometry: 2, ..SECOND }, &mesh), "the model has 2 geometries, no geometry 2");
        assert_eq!(error(&d, Place { level: 1, ..SECOND }, &mesh), "the entry has no level 1");
        // a geometry on several bones, and one whose declaration another one uses
        let mut other = d.clone();
        put(&mut other, VIRT + 0x380 + 2, &0xC002u16.to_le_bytes());
        assert_eq!(error(&other, SECOND, &mesh), "the geometry does not follow one bone as a whole (meshlet flags 0xc002)");
        let mut other = d.clone();
        put(&mut other, 0x880 + 0x40, &0x5000_0500u64.to_le_bytes());
        assert_eq!(error(&other, SECOND, &mesh), "the geometry shares its buffers with another one");
    }

    #[test]
    fn no_buffer_lies_across_the_rest() {
        assert_eq!(lay_out(0x1000, [0x100, 0x101]), ([0x1000, 0x1100], 0x1210));
        assert_eq!(lay_out(0x1001, [0x100, 0x100]).0, [0x1010, 0x1110]);
        for old in (0..0x2_0000).step_by(0x7F0) {
            for a in (1..0x3_0000).step_by(0x4_FF1 / 3) {
                for b in (1..0x2_8000).step_by(0x6_FF3 / 5) {
                    let ([x, y], end) = lay_out(old, [a, b]);
                    let rest = end / BLOCK * BLOCK;
                    assert!(x >= old && y >= x + a && end >= y + b && x % 16 == 0 && y % 16 == 0 && end % 16 == 0);
                    assert!((x >= rest || x + a <= rest) && (y >= rest || y + b <= rest));
                    assert!(old == 0 || memory_blocks(end) == memory_blocks(old.next_multiple_of(16)), "0x{old:x} to 0x{end:x}");
                }
            }
        }
    }

    #[test]
    fn a_radius_rounds_up() {
        for x in [1e-6, 0.054, 0.5, 0.99999, 1.0, 1.0001, 3.7, 127.99] {
            let h = half::f16::from_bits(half_up(x)).to_f64();
            assert!(h >= x && h <= x * 1.001 + 6e-8, "{x} -> {h}");
        }
        assert_eq!(half_up(0.0), 0);
    }

    #[test]
    fn a_sized_file_says_both_lengths() {
        let d = fixture();
        assert_eq!(crate::modpack::sized(&to_sized(&d, VIRT)), Some((VIRT as u64, &d[..])));
    }

    /// Adds a box to a real entry: `VICERPF_CAR` is `<decoded .zft>;<virtual bytes>;<level>;<model>;<geometry>;<out>`.
    #[test]
    #[ignore]
    fn a_box_joins_a_real_car() {
        let Ok(args) = std::env::var("VICERPF_CAR") else {
            eprintln!("skipped: VICERPF_CAR is not set");
            return;
        };
        let a: Vec<&str> = args.split(';').collect();
        let (d, n) = (std::fs::read(a[0]).unwrap(), |i: usize| a[i].parse::<usize>().unwrap());
        let (virt, place) = (n(1), Place { level: n(2), model: n(3), geometry: n(4) });
        let mesh = cuboid([-0.15, -2.35, 0.30], [0.15, -2.05, 0.70]);
        let out = write(&d, virt, place, &mesh, true).unwrap();
        std::fs::write(a[5], &out).unwrap();
        std::fs::write(format!("{}.vres", a[5]), to_sized(&out, virt)).unwrap();

        // the old physical block stays, and the page map has a slot for every memory block
        assert_eq!(out[virt..d.len()], d[virt..]);
        let pointer = |d: &[u8], at: usize| word32(d, at) as usize & 0xFFF_FFFF;
        let map = pointer(&out, 8);
        assert_eq!((memory_blocks(virt), memory_blocks(out.len() - virt)), (out[map + 8] as usize, out[map + 9] as usize));
        // the drawable, the model, the geometry
        let drawable = pointer(&d, 0x18);
        let model = pointer(&d, pointer(&d, pointer(&d, drawable + 0x50 + 8 * place.level)) + 8 * place.model);
        let g = pointer(&d, pointer(&d, model + 8) + 8 * place.geometry);
        let (decl, mo) = (pointer(&d, pointer(&d, g + 8) + 0x40), pointer(&d, g + 0x40));
        let counts = |d: &[u8]| (word32(d, decl + 0x138) >> 10, word16(d, mo + 0xA));
        let ((v0, t0), (v1, t1)) = (counts(&d), counts(&out));
        assert_eq!((v1, t1), (v0 + 24, t0 + 12));
        // the reader finds one geometry with more in it, the others as they were
        let sizes = |d: &[u8]| -> Vec<(usize, usize)> { model::drawables(d, virt).unwrap().iter().flat_map(|x| x.geometries.iter().map(|g| (g.positions.len(), g.indices.len()))).collect() };
        let (old, new) = (sizes(&d), sizes(&out));
        assert_eq!(old.len(), new.len());
        let other: Vec<_> = old.iter().zip(&new).filter(|(a, b)| a != b).collect();
        if place.level == 0 {
            assert_eq!(other, [(&(v0 as usize, 3 * t0 as usize), &(v1 as usize, 3 * t1 as usize))]);
        }
        // the drawable's box holds the new one, and the root still has the sphere twice
        for k in 0..3 {
            let (lo, hi) = (float(&out, drawable + 0x30 + 4 * k), float(&out, drawable + 0x40 + 4 * k));
            assert!(mesh.vertices.iter().all(|v| (lo - 1e-3..=hi + 1e-3).contains(&v.position[k])));
        }
        assert_eq!(out[0x80..0x90], out[drawable + 0x20..drawable + 0x30]);
    }
}
