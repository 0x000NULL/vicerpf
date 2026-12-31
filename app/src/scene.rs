//! What the 3D view draws: a glTF binary read into triangles, pictures and animations, and the sums that go with them (where an
//! animation has every bone at a moment, how much of a ped is shown). gpu.rs draws it, model.rs and clips.rs show it.
//!
//! A file without animations is taken as it stands: its nodes' places are in the vertices. In one with animations every mesh follows
//! bones: those of its skin, or its own node as the only one.

use rayon::prelude::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Column-major 4x4.
pub type M4 = [f32; 16];
pub const ONE: M4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// The most vertices a scene can have: what fits in a buffer that every graphics card has to give (256 MiB).
const MOST: usize = (256 << 20) / 48;

/// The view's opening angle, up and down.
pub const FOV: f32 = 0.8;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub uv: [f32; 2],
    /// 0, 0, 0: the file has none
    pub normal: [f32; 3],
    /// for a normal map: which way the picture's right runs on the model, and 1 or -1 (mirrored) for the side its top is on. For a
    /// hair: how far the vertex is from the middle of its strip
    pub right: [f32; 4],
}

/// Up to eight bones that a vertex follows, and how much.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Follows {
    pub bones: [u16; 8],
    pub weights: [f32; 8],
}

/// A picture as RGBA, and its smaller versions down to one pixel.
#[derive(Debug, PartialEq)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub levels: Vec<Vec<u8>>,
}

/// A mesh of one of the game's hair files.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hair {
    /// how many indices one hair has
    each: u32,
    /// how wide the widest is
    wide: f32,
    /// how many layers of hair lie on the skin they grow on
    layers: f32,
}

/// A run of triangles that is drawn in one go.
#[derive(Debug, Default)]
pub struct Part {
    pub start: u32,
    pub count: u32,
    pub colour: [f32; 4],
    /// the picture and the normal map: indices into `Scene::images`
    pub tex: Option<usize>,
    pub bump: Option<usize>,
    /// the alpha of a solid part is no hole: an eye's marks its iris
    pub solid: bool,
    pub hair: Option<Hair>,
    /// of a ped: what it is (`clothes`, `hair`, ..), whether only a ped without clothes shows it, and how many of its indices are on
    /// the arms and legs, which come first
    of: Option<String>,
    bare: bool,
    limbs: Option<u32>,
    /// some of its points, each with the bone it follows most
    some: Vec<([f32; 3], usize)>,
}

/// The values one animation gives a node: its translation (0), rotation (1) or scale (2).
#[derive(Debug)]
struct Track {
    node: usize,
    what: usize,
    times: Vec<f32>,
    values: Vec<[f32; 4]>,
}

#[derive(Debug)]
pub struct Take {
    pub name: String,
    pub seconds: f32,
    tracks: Vec<Track>,
}

struct Node {
    index: usize,
    /// its parent's place in `Scene::nodes`, which is before its own
    up: Option<usize>,
    rest: M4,
    trs: [[f32; 4]; 3],
}

#[derive(Default)]
pub struct Scene {
    /// tells one scene from the next, so the GPU buffers are made again only for a new one
    pub id: usize,
    pub verts: Vec<Vertex>,
    /// one for each vertex in a file with animations, else none
    pub follows: Vec<Follows>,
    pub idx: Vec<u32>,
    pub parts: Vec<Part>,
    /// None: not a PNG that could be read
    pub images: Vec<Option<Image>>,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    pub takes: Vec<Take>,
    nodes: Vec<Node>,
    /// each bone's node (a place in `nodes`) and what brings a vertex to it
    bones: Vec<(usize, M4)>,
    /// the file itself, for Export glTF
    pub glb: Vec<u8>,
}

/// How a part is drawn in one picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    pub part: usize,
    pub count: u32,
    /// how many times wider each hair is drawn, as it stands for others that are not. 0: no hair
    pub hair: f32,
    /// it hides what is behind it
    pub solid: bool,
}

/// The glb's meshes, pictures and animations: the default scene's nodes (else every node) and their children.
pub fn read(glb: Vec<u8>) -> Result<Scene, String> {
    static IDS: AtomicUsize = AtomicUsize::new(1);
    let g = gltf::Gltf::from_slice(&glb).map_err(|e| format!("not a glTF binary: {e}"))?;
    let blob = g.blob.as_deref().unwrap_or(&[]);
    let files: Vec<_> = g
        .images()
        .map(|im| match im.source() {
            gltf::image::Source::View { view, .. } => blob.get(view.offset()..view.offset().saturating_add(view.length())),
            gltf::image::Source::Uri { .. } => None,
        })
        .collect();
    let images = files.into_par_iter().map(|f| png_rgba(f?)).collect();
    let mut s = Scene { id: IDS.fetch_add(1, Ordering::Relaxed), images, lo: [f32::MAX; 3], hi: [f32::MIN; 3], ..Default::default() };
    s.takes = g
        .animations()
        .map(|a| {
            let tracks: Vec<Track> = a.channels().filter_map(|c| track(&c, blob)).collect();
            Take { name: a.name().unwrap_or("animation").to_string(), seconds: tracks.iter().filter_map(|t| t.times.last()).fold(0.0, |a, b| a.max(*b)), tracks }
        })
        .collect();
    // where each skin's bones start in the list of all of them
    let mut skins = Vec::new();
    if !s.takes.is_empty() {
        for k in g.skins() {
            skins.push(s.bones.len());
            let mut inverse = k.reader(|b| matches!(b.source(), gltf::buffer::Source::Bin).then_some(blob)).read_inverse_bind_matrices();
            // (the node's place in `nodes` is put in below, once they are all known)
            s.bones.extend(k.joints().map(|n| (n.index(), inverse.as_mut().and_then(Iterator::next).map_or(ONE, flat))));
        }
    }
    let own = s.bones.len();
    match g.default_scene().or_else(|| g.scenes().next()) {
        Some(sc) => sc.nodes().for_each(|n| visit(n, None, &ONE, blob, &skins, &mut s)),
        None => {
            let children: HashSet<usize> = g.nodes().flat_map(|n| n.children().map(|c| c.index()).collect::<Vec<_>>()).collect();
            g.nodes().filter(|n| !children.contains(&n.index())).for_each(|n| visit(n, None, &ONE, blob, &skins, &mut s))
        }
    }
    for b in &mut s.bones[..own] {
        b.0 = s.nodes.iter().position(|n| n.index == b.0).ok_or("a bone of this model is not in its scene")?;
    }
    if s.bones.len() > usize::from(u16::MAX) {
        return Err(format!("{} bones are too many to show", s.bones.len()));
    }
    for t in s.takes.iter_mut().flat_map(|t| &mut t.tracks) {
        // one that moves nothing of the scene goes to no node
        t.node = s.nodes.iter().position(|n| n.index == t.node).unwrap_or(usize::MAX);
    }
    if s.idx.is_empty() {
        return Err("nothing to draw in this model".into());
    }
    if s.verts.len() > MOST {
        return Err(format!("{} vertices are too many to show here. Extract as glTF still works", s.verts.len()));
    }
    s.glb = glb;
    Ok(s)
}

fn flat(m: [[f32; 4]; 4]) -> M4 {
    m.as_flattened().try_into().unwrap()
}

fn track(c: &gltf::animation::Channel, blob: &[u8]) -> Option<Track> {
    use gltf::animation::util::ReadOutputs::*;
    let r = c.reader(|b| matches!(b.source(), gltf::buffer::Source::Bin).then_some(blob));
    let three = |[x, y, z]: [f32; 3]| [x, y, z, 0.0];
    let (what, values): (usize, Vec<[f32; 4]>) = match r.read_outputs()? {
        Translations(v) => (0, v.map(three).collect()),
        Rotations(v) => (1, v.into_f32().collect()),
        Scales(v) => (2, v.map(three).collect()),
        MorphTargetWeights(_) => return None,
    };
    let times: Vec<f32> = r.read_inputs()?.take(values.len()).collect();
    (!times.is_empty()).then(|| Track { node: c.target().node().index(), what, times, values })
}

fn visit(node: gltf::Node, up: Option<usize>, parent: &M4, blob: &[u8], skins: &[usize], s: &mut Scene) {
    let rest = flat(node.transform().matrix());
    let at = mul(parent, &rest);
    let (t, r, z) = node.transform().decomposed();
    let me = s.nodes.len();
    s.nodes.push(Node { index: node.index(), up, rest, trs: [[t[0], t[1], t[2], 0.0], r, [z[0], z[1], z[2], 0.0]] });
    // the bone of the meshes here that have none
    let mut alone = None;
    if let Some(mesh) = node.mesh() {
        let about = extras(mesh.extras());
        let strips = hair_file(mesh.name().unwrap_or(""));
        for p in mesh.primitives().filter(|p| p.mode() == gltf::mesh::Mode::Triangles) {
            let r = p.reader(|b| matches!(b.source(), gltf::buffer::Source::Bin).then_some(blob));
            let Some(pos) = r.read_positions() else { continue };
            let mut v: Vec<Vertex> = pos.map(|pos| Vertex { pos, ..Default::default() }).collect();
            let uv = r.read_tex_coords(0).map(|t| v.iter_mut().zip(t.into_f32()).for_each(|(v, uv)| v.uv = uv)).is_some();
            let normal = r.read_normals().map(|n| v.iter_mut().zip(n).for_each(|(v, n)| v.normal = n)).is_some();
            let mut idx: Vec<u32> = match r.read_indices() {
                // a triangle with an index past the primitive's vertices would draw another part's: left out
                Some(i) => i.into_u32().collect::<Vec<_>>().chunks_exact(3).filter(|t| t.iter().all(|&i| (i as usize) < v.len())).flatten().copied().collect(),
                None => (0..v.len() as u32 / 3 * 3).collect(),
            };
            let (more, m) = (extras(p.extras()), p.material());
            let pbr = m.pbr_metallic_roughness();
            let limbs = more["limbs"].as_u64().map(|n| n.min(idx.len() as u64) as u32);
            let bump = m.normal_texture().filter(|_| uv && normal).map(|t| t.texture().source().index()).filter(|&i| s.images.get(i).is_some_and(Option::is_some));
            let hair = (strips && normal && idx.len() >= 6).then(|| strands(&v, &mut idx, limbs.is_none()));
            if hair.is_some() {
                halfway(&mut v);
            } else if bump.is_some() {
                rightward(&mut v, &idx);
            }
            let first = if s.takes.is_empty() {
                // turned and moved into its place for good
                for v in &mut v {
                    v.pos = apply(&at, v.pos);
                    v.normal = turn(&at, v.normal);
                    let [x, y, z, side] = v.right;
                    let [x, y, z] = turn(&at, [x, y, z]);
                    v.right = [x, y, z, side];
                }
                None
            } else if let (Some(&first), Some(joints), Some(weights)) = (node.skin().and_then(|k| skins.get(k.index())), r.read_joints(0), r.read_weights(0)) {
                let last = first + node.skin().map_or(0, |k| k.joints().len());
                let mut f = vec![Follows::default(); v.len()];
                let mut set = |at: usize, joints: gltf::mesh::util::ReadJoints, weights: gltf::mesh::util::ReadWeights| {
                    for (f, (j, w)) in f.iter_mut().zip(joints.into_u16().zip(weights.into_f32())) {
                        for k in 0..4 {
                            // one that is not there moves nothing
                            let bone = first + usize::from(j[k]);
                            if bone < last && bone <= usize::from(u16::MAX) {
                                (f.bones[at + k], f.weights[at + k]) = (bone as u16, w[k]);
                            }
                        }
                    }
                };
                set(0, joints, weights);
                if let (Some(j), Some(w)) = (r.read_joints(1), r.read_weights(1)) {
                    set(4, j, w);
                }
                s.follows.extend(f);
                Some(())
            } else {
                let own = *alone.get_or_insert_with(|| {
                    s.bones.push((me, ONE));
                    s.bones.len() - 1
                });
                let mut f = Follows::default();
                (f.bones[0], f.weights[0]) = (own.min(usize::from(u16::MAX)) as u16, 1.0);
                s.follows.extend(std::iter::repeat_n(f, v.len()));
                Some(())
            };
            for v in &v {
                for c in 0..3 {
                    (s.lo[c], s.hi[c]) = (s.lo[c].min(v.pos[c]), s.hi[c].max(v.pos[c]));
                }
            }
            let (base, start) = (s.verts.len(), s.idx.len());
            let some = (0..v.len())
                .step_by(v.len().div_ceil(400).max(1))
                .map(|i| {
                    let bone = first.map_or(0, |()| {
                        let f = &s.follows[base + i];
                        let most = (0..8).fold(0, |a, b| if f.weights[b] > f.weights[a] { b } else { a });
                        usize::from(f.bones[most])
                    });
                    (v[i].pos, bone)
                })
                .collect();
            s.verts.extend(v);
            s.idx.extend(idx.iter().map(|i| base as u32 + i));
            s.parts.push(Part {
                start: start as u32,
                count: idx.len() as u32,
                colour: pbr.base_color_factor(),
                tex: pbr.base_color_texture().map(|t| t.texture().source().index()),
                bump,
                solid: more["solid"] == true,
                hair,
                of: about["part"].as_str().map(String::from),
                bare: about["bare"] == true,
                limbs,
                some,
            });
        }
    }
    for c in node.children() {
        visit(c, Some(me), &at, blob, skins, s);
    }
}

fn extras(e: &gltf::json::Extras) -> serde_json::Value {
    e.as_ref().and_then(|e| serde_json::from_str(e.get()).ok()).unwrap_or_default()
}

/// Whether a mesh of this name was made from one of the game's hair files (`x.zsm`, `x.zsm_0`).
fn hair_file(name: &str) -> bool {
    [".xsm", ".ysm", ".zsm"].iter().any(|e| name.match_indices(e).any(|(i, _)| matches!(name.as_bytes().get(i + 4), None | Some(b'_'))))
}

/// How far each vertex of a mesh of hairs is from the middle of its hair: a hair is a strip, its vertices two by two.
fn halfway(v: &mut [Vertex]) {
    for two in v.chunks_exact_mut(2) {
        let [a, b] = [two[0].pos, two[1].pos];
        for k in 0..3 {
            two[0].right[k] = (a[k] - b[k]) / 2.0;
            two[1].right[k] = (b[k] - a[k]) / 2.0;
        }
    }
}

/// What the view needs to know of a mesh of hairs, strips of two triangles of `idx` a piece. Where they lie in more than three layers
/// (and `order` is asked for) the hairs come in another order, in which the first ones are spread over all: from afar only those are drawn.
fn strands(v: &[Vertex], idx: &mut Vec<u32>, order: bool) -> Hair {
    let far = |a: u32, b: u32| (0..3).map(|k| (v[a as usize].pos[k] - v[b as usize].pos[k]).powi(2)).sum::<f32>().sqrt();
    let mut each = 6;
    while each + 6 <= idx.len() && idx[each] == idx[each - 4] {
        each += 6;
    }
    let (mut wide, mut area, mut skin) = (0f32, 0f32, HashSet::new());
    for (i, two) in idx.chunks_exact(6).enumerate() {
        let across = far(two[0], two[1]);
        wide = wide.max(across);
        area += across * far(two[0], two[2]);
        if i * 6 % each == 0 {
            skin.insert(v[two[0] as usize].pos.map(|c| (100.0 * c).floor() as i32));
        }
    }
    let layers = area / (skin.len().max(1) as f32 * 1e-4);
    if layers <= 3.0 || !order {
        return Hair { each: each as u32, wide, layers: layers.min(3.0) };
    }
    let hairs = idx.len() / each;
    let mut step = ((0.618 * hairs as f64).round() as usize).max(1);
    let shared = |mut a: usize, mut b: usize| {
        while b != 0 {
            (a, b) = (b, a % b);
        }
        a > 1
    };
    while shared(hairs, step) {
        step += 1;
    }
    *idx = (0..hairs).flat_map(|h| idx[h * step % hairs * each..][..each].iter().copied()).collect();
    Hair { each: each as u32, wide, layers }
}

/// Which way the right of the picture runs on the model at each vertex, from the triangles.
fn rightward(v: &mut [Vertex], idx: &[u32]) {
    for t in idx.chunks_exact(3) {
        let [a, b, c] = [t[0], t[1], t[2]].map(|i| v[i as usize]);
        let (u1, u2, v1, v2) = (b.uv[0] - a.uv[0], c.uv[0] - a.uv[0], b.uv[1] - a.uv[1], c.uv[1] - a.uv[1]);
        let round = u1 * v2 - u2 * v1;
        if round == 0.0 {
            continue;
        }
        let side = round.signum();
        let way: [f32; 3] = std::array::from_fn(|k| ((b.pos[k] - a.pos[k]) * v2 - (c.pos[k] - a.pos[k]) * v1) * side);
        let long = way.iter().map(|x| x * x).sum::<f32>().sqrt();
        if long > 0.0 {
            for &i in t {
                let r = &mut v[i as usize].right;
                (0..3).for_each(|k| r[k] += way[k] / long);
                // v runs down the picture: its top is to the left of its right where the triangle's corners go round the other way in it
                r[3] -= side;
            }
        }
    }
    v.iter_mut().for_each(|v| v.right[3] = if v.right[3] < 0.0 { -1.0 } else { 1.0 });
}

/// A PNG as RGBA, with its smaller versions.
fn png_rgba(b: &[u8]) -> Option<Image> {
    let mut d = png::Decoder::new(std::io::Cursor::new(b));
    d.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut r = d.read_info().ok()?;
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type.samples() {
        4 => buf,
        2 => buf.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => return None,
    };
    let (mut w, mut h, mut levels) = (info.width, info.height, vec![rgba]);
    while w > 1 || h > 1 {
        levels.push(half(levels.last().unwrap(), w as usize, h as usize));
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
    }
    Some(Image { w: info.width, h: info.height, levels })
}

/// The picture at half its size, each pixel the middle of four.
fn half(p: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(p.len() / 4 + 4);
    for y in 0..(h / 2).max(1) {
        let rows = [2 * y, (2 * y + 1).min(h - 1)];
        for x in 0..(w / 2).max(1) {
            let cols = [2 * x, (2 * x + 1).min(w - 1)];
            for c in 0..4 {
                let sum: u32 = rows.iter().flat_map(|r| cols.iter().map(move |x| u32::from(p[(r * w + x) * 4 + c]))).sum();
                out.push(((sum + 2) / 4) as u8);
            }
        }
    }
    out
}

/// A track's value at second `t`: between two keys on the straight line. A rotation goes the short way and comes out at unit length.
fn keyed(k: &Track, t: f32) -> [f32; 4] {
    let b = k.times.partition_point(|&x| x <= t).min(k.times.len() - 1);
    let a = b.saturating_sub(1);
    let part = if k.times[b] > k.times[a] { ((t - k.times[a]) / (k.times[b] - k.times[a])).clamp(0.0, 1.0) } else { 0.0 };
    let (x, y) = (k.values[a], k.values[b]);
    let way = if k.what == 1 && (0..4).map(|i| x[i] * y[i]).sum::<f32>() < 0.0 { -1.0 } else { 1.0 };
    let v: [f32; 4] = std::array::from_fn(|i| x[i] * (1.0 - part) + way * y[i] * part);
    let long = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if k.what == 1 && long > 0.0 { v.map(|x| x / long) } else { v }
}

impl Scene {
    /// What every bone does to a vertex at second `t` of the animation `take`.
    pub fn pose(&self, take: usize, t: f32) -> Vec<M4> {
        let mut moved: Vec<Option<[[f32; 4]; 3]>> = vec![None; self.nodes.len()];
        for k in self.takes.get(take).map_or(&[][..], |t| &t.tracks).iter().filter(|k| k.node < self.nodes.len()) {
            moved[k.node].get_or_insert(self.nodes[k.node].trs)[k.what] = keyed(k, t);
        }
        let mut at: Vec<M4> = Vec::with_capacity(self.nodes.len());
        for (n, m) in self.nodes.iter().zip(&moved) {
            let own = m.map_or(n.rest, |[t, r, s]| trs(t, r, s));
            at.push(n.up.map_or(own, |up| mul(&at[up], &own)));
        }
        self.bones.iter().map(|(n, inverse)| mul(&at[*n], inverse)).collect()
    }

    /// The box that holds all the animation `take` shows, from start to end.
    pub fn reach(&self, take: usize) -> ([f32; 3], [f32; 3]) {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        let seconds = self.takes.get(take).map_or(0.0, |t| t.seconds);
        for k in 0..=16 {
            let bones = self.pose(take, seconds * k as f32 / 16.0);
            for (p, bone) in self.parts.iter().flat_map(|p| &p.some) {
                let w = bones.get(*bone).map_or(*p, |b| apply(b, *p));
                for c in 0..3 {
                    (lo[c], hi[c]) = (lo[c].min(w[c]), hi[c].max(w[c]));
                }
            }
        }
        (lo, hi)
    }

    /// The parts of the picture, those that hide what is behind them first. `off` is what of a ped is left out; without `clothes` its
    /// arms and legs are whole and the rest of the body is left out. `bones` is the pose, `vp` the view and `pixel` how big a pixel is
    /// one metre away.
    pub fn shown(&self, off: &HashSet<&str>, bones: &[M4], vp: &M4, pixel: f32) -> Vec<Shown> {
        let dressed = !off.contains("clothes");
        let mut all: Vec<Shown> = Vec::new();
        for (i, p) in self.parts.iter().enumerate() {
            if p.of.as_deref().is_some_and(|of| off.contains(of)) || dressed && p.bare {
                continue;
            }
            let mut count = if dressed { p.count } else { p.limbs.unwrap_or(p.count) };
            let (mut hair, mut solid) = (0.0, true);
            if let Some(h) = p.hair {
                // how many hairs side by side make a pixel. Hairs in many layers, and ones that are wide on the screen, hide what is
                // behind them; of the first, each stands for as many as make it a pixel wide
                let w = p.some.first().map_or([0.0; 3], |(p, bone)| bones.get(*bone).map_or(*p, |b| apply(b, *p)));
                let beside = pixel * (vp[3] * w[0] + vp[7] * w[1] + vp[11] * w[2] + vp[15]) / h.wide.max(1e-9);
                hair = if h.layers > 3.0 { beside.min(h.layers).max(1.0) } else { 1.0 };
                solid = h.layers > 3.0 || beside < 0.7;
                count = (((count / h.each) as f32 / hair).ceil() as u32 * h.each).min(count);
            }
            if count > 0 {
                all.push(Shown { part: i, count, hair, solid });
            }
        }
        all.sort_by_key(|s| !s.solid);
        all
    }
}

fn trs(t: [f32; 4], [x, y, z, w]: [f32; 4], s: [f32; 4]) -> M4 {
    [
        (1.0 - 2.0 * (y * y + z * z)) * s[0], 2.0 * (x * y + z * w) * s[0], 2.0 * (x * z - y * w) * s[0], 0.0,
        2.0 * (x * y - z * w) * s[1], (1.0 - 2.0 * (x * x + z * z)) * s[1], 2.0 * (y * z + x * w) * s[1], 0.0,
        2.0 * (x * z + y * w) * s[2], 2.0 * (y * z - x * w) * s[2], (1.0 - 2.0 * (x * x + y * y)) * s[2], 0.0,
        t[0], t[1], t[2], 1.0,
    ]
}

/// A point through `m`.
pub fn apply(m: &M4, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| m[i] * p[0] + m[4 + i] * p[1] + m[8 + i] * p[2] + m[12 + i])
}

/// A direction through `m`.
fn turn(m: &M4, p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| m[i] * p[0] + m[4 + i] * p[1] + m[8 + i] * p[2])
}

/// a times b.
pub fn mul(a: &M4, b: &M4) -> M4 {
    std::array::from_fn(|i| (0..4).map(|k| a[k * 4 + i % 4] * b[i / 4 * 4 + k]).sum())
}

/// The bounds' centre and the radius of the sphere around them (at least 0.01).
pub fn frame(lo: [f32; 3], hi: [f32; 3]) -> ([f32; 3], f32) {
    let c = std::array::from_fn(|i| (lo[i] + hi[i]) / 2.0);
    (c, ((0..3).map(|i| (hi[i] - lo[i]).powi(2)).sum::<f32>().sqrt() / 2.0).max(0.01))
}

/// Where a scene is looked at from: turned by `yaw` and `pitch`, `zoom` times as far away as shows all of it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Eye {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
}

/// What a picture is drawn with: the view, where the eye is, how big a pixel is one metre away, and where the light comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub vp: M4,
    pub from: [f32; 3],
    pub pixel: f32,
    pub sun: [f32; 3],
}

impl Eye {
    /// The view of what is around `centre` in a picture of `px` pixels, glTF's y up.
    pub fn view(&self, centre: [f32; 3], radius: f32, px: [u32; 2]) -> View {
        let ((sy, cy), (sp, cp)) = (self.yaw.sin_cos(), self.pitch.sin_cos());
        let dist = radius * 2.6 * self.zoom;
        let from = [centre[0] + dist * cp * sy, centre[1] + dist * sp, centre[2] + dist * cp * cy];
        // the light is above the eye, a little to its right
        let sun = [cp * sy + 0.5 * cy, sp + 0.7, cp * cy - 0.5 * sy];
        let far = sun.iter().map(|x| x * x).sum::<f32>().sqrt();
        View { vp: mul(&persp(FOV, px[0] as f32 / px[1] as f32, radius / 100.0, radius * 50.0), &look(from, centre)), from, pixel: 2.0 * (FOV / 2.0).tan() / px[1] as f32, sun: sun.map(|x| x / far) }
    }
}

/// Perspective, right-handed, depth 0..1.
fn persp(fovy: f32, aspect: f32, near: f32, far: f32) -> M4 {
    let f = 1.0 / (fovy / 2.0).tan();
    let mut m = [0.0; 16];
    (m[0], m[5], m[10], m[11], m[14]) = (f / aspect, f, far / (near - far), -1.0, near * far / (near - far));
    m
}

/// The view from `eye` to `at`, y up.
fn look(eye: [f32; 3], at: [f32; 3]) -> M4 {
    let norm = |v: [f32; 3]| {
        let l = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
        v.map(|x| x / l)
    };
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let f = norm([at[0] - eye[0], at[1] - eye[1], at[2] - eye[2]]);
    let s = norm(cross(f, [0.0, 1.0, 0.0]));
    let u = cross(s, f);
    [s[0], u[0], -f[0], 0.0, s[1], u[1], -f[1], 0.0, s[2], u[2], -f[2], 0.0, -dot(s, eye), -dot(u, eye), dot(f, eye), 1.0]
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// The binary part of a glb, and the lists that say what is in it.
    #[derive(Default)]
    struct Bin(Vec<u8>, Vec<Value>, Vec<Value>);

    impl Bin {
        /// Adds bytes: the number of their view.
        fn view(&mut self, b: &[u8]) -> usize {
            self.0.resize(self.0.len().next_multiple_of(4), 0);
            self.1.push(json!({ "buffer": 0, "byteOffset": self.0.len(), "byteLength": b.len() }));
            self.0.extend(b);
            self.1.len() - 1
        }

        fn numbers(&mut self, ty: &str, each: usize, v: &[f32]) -> usize {
            let view = self.view(&v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<_>>());
            self.2.push(json!({ "bufferView": view, "componentType": 5126, "count": v.len() / each, "type": ty, "min": vec![-100.0; each], "max": vec![100.0; each] }));
            self.2.len() - 1
        }

        fn indices(&mut self, v: &[u32]) -> usize {
            let view = self.view(&v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<_>>());
            self.2.push(json!({ "bufferView": view, "componentType": 5125, "count": v.len(), "type": "SCALAR" }));
            self.2.len() - 1
        }

        /// The glb of `j` with this in it.
        fn glb(self, mut j: Value) -> Vec<u8> {
            let mut bin = self.0;
            bin.resize(bin.len().next_multiple_of(4), 0);
            j["asset"] = json!({ "version": "2.0" });
            (j["scene"], j["buffers"], j["bufferViews"], j["accessors"]) = (json!(0), json!([{ "byteLength": bin.len() }]), json!(self.1), json!(self.2));
            let mut j = j.to_string().into_bytes();
            j.resize(j.len().next_multiple_of(4), b' ');
            let mut out = b"glTF".to_vec();
            out.extend(2u32.to_le_bytes());
            out.extend(((12 + 8 + j.len() + 8 + bin.len()) as u32).to_le_bytes());
            for (chunk, kind) in [(&j, 0x4E4F534Au32), (&bin, 0x004E4942)] {
                out.extend((chunk.len() as u32).to_le_bytes());
                out.extend(kind.to_le_bytes());
                out.extend(chunk);
            }
            out
        }
    }

    /// One triangle textured by a 2x1 PNG, and the same triangle again, unindexed, moved by its node and plain red.
    pub(crate) fn still() -> Vec<u8> {
        let mut png = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png, 2, 1);
            e.set_color(png::ColorType::Rgb);
            e.write_header().unwrap().write_image_data(&[255, 0, 0, 0, 255, 0]).unwrap();
        }
        let mut b = Bin::default();
        let pos = b.numbers("VEC3", 3, &[0., 0., 0., 1., 0., 0., 0., 1., 0.]);
        let uv = b.numbers("VEC2", 2, &[0., 0., 1., 0., 0., 1.]);
        // (the last three name a vertex that is not there)
        let idx = b.indices(&[0, 1, 2, 0, 1, 9]);
        let png = b.view(&png);
        b.glb(json!({
            "scenes": [{ "nodes": [0, 1] }],
            "nodes": [{ "name": "a", "mesh": 0 }, { "mesh": 1, "translation": [10.0, 0.0, 0.0] }],
            "meshes": [
                { "primitives": [{ "attributes": { "POSITION": pos, "TEXCOORD_0": uv }, "indices": idx, "material": 0 }] },
                { "primitives": [{ "attributes": { "POSITION": pos }, "material": 1 }] }
            ],
            "materials": [
                { "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 } } },
                { "pbrMetallicRoughness": { "baseColorFactor": [1.0, 0.0, 0.0, 1.0] } }
            ],
            "textures": [{ "source": 0, "sampler": 0 }], "samplers": [{}],
            "images": [{ "bufferView": png, "mimeType": "image/png" }]
        }))
    }

    /// A ped of three triangles: its body (red, on the hip, none of it an arm or a leg), a hat of clothes above it (green, on the arm) and
    /// what is under the clothes (blue, where the body is). In `wave` the arm turns a quarter to its left in two seconds, in `jump` the
    /// hip goes up three metres in half a second.
    pub(crate) fn moving() -> Vec<u8> {
        let mut b = Bin::default();
        let low = b.numbers("VEC3", 3, &[-0.5, 0., 0., 0.5, 0., 0., 0., 1., 0.]);
        let high = b.numbers("VEC3", 3, &[-0.2, 1., 0., 0.2, 1., 0., 0., 2., 0.]);
        let hip = b.numbers("VEC4", 4, &[0.; 12]);
        let arm = b.numbers("VEC4", 4, &[1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.]);
        let all = b.numbers("VEC4", 4, &[1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.]);
        // joints are whole numbers
        for (a, n) in [(hip, 0u16), (arm, 1)] {
            let view = b.view(&[n, 0, 0, 0].repeat(3).iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<_>>());
            (b.2[a]["bufferView"], b.2[a]["componentType"]) = (json!(view), json!(5123));
        }
        let mut inverse = [ONE, ONE].concat();
        inverse[16 + 13] = -1.0;
        let inverse = b.numbers("MAT4", 16, &inverse);
        let (h, two, half) = (0.5f32.sqrt(), b.numbers("SCALAR", 1, &[0., 2.]), b.numbers("SCALAR", 1, &[0., 0.5]));
        // (the same turn as 0, 0, h, h, the long way round in numbers)
        let turn = b.numbers("VEC4", 4, &[0., 0., 0., 1., 0., 0., -h, -h]);
        let up = b.numbers("VEC3", 3, &[0., 0., 0., 0., 3., 0.]);
        let mesh = |pos, joints, material, mesh: Value, primitive: Value| json!({ "extras": mesh, "primitives": [{ "attributes": { "POSITION": pos, "JOINTS_0": joints, "WEIGHTS_0": all }, "material": material, "extras": primitive }] });
        let colour = |c: [f32; 4]| json!({ "pbrMetallicRoughness": { "baseColorFactor": c } });
        let moves = |name: &str, node: usize, path: &str, times: usize, values: usize| json!({ "name": name, "channels": [{ "sampler": 0, "target": { "node": node, "path": path } }], "samplers": [{ "input": times, "output": values }] });
        let j = json!({
            "scenes": [{ "nodes": [2, 3, 4, 0] }],
            "nodes": [{ "children": [1] }, { "translation": [0.0, 1.0, 0.0] }, { "mesh": 0, "skin": 0 }, { "mesh": 1, "skin": 0 }, { "mesh": 2, "skin": 0 }],
            "meshes": [mesh(low, hip, 0, json!(null), json!({ "limbs": 0 })), mesh(high, arm, 1, json!({ "part": "clothes" }), json!(null)), mesh(low, hip, 2, json!({ "bare": true }), json!(null))],
            "materials": [colour([1., 0., 0., 1.]), colour([0., 1., 0., 1.]), colour([0., 0., 1., 1.])],
            "skins": [{ "joints": [0, 1], "inverseBindMatrices": inverse }],
            "animations": [moves("wave", 1, "rotation", two, turn), moves("jump", 0, "translation", half, up)]
        });
        b.glb(j)
    }

    fn near(a: [f32; 3], b: [f32; 3]) {
        assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-4), "{a:?}, not {b:?}");
    }

    #[test]
    fn a_glb_is_read_with_its_transforms_colours_and_texture() {
        let m = read(still()).unwrap();
        assert_eq!(m.idx, [0, 1, 2, 3, 4, 5]);
        let parts: Vec<_> = m.parts.iter().map(|p| (p.start, p.count, p.tex, p.colour)).collect();
        assert_eq!(parts, [(0, 3, Some(0), [1.0; 4]), (3, 3, None, [1.0, 0.0, 0.0, 1.0])]);
        assert_eq!((m.lo, m.hi), ([0.0; 3], [11.0, 1.0, 0.0]));
        assert_eq!((m.verts[1].pos, m.verts[1].uv, m.verts[3].pos), ([1.0, 0.0, 0.0], [1.0, 0.0], [10.0, 0.0, 0.0]));
        assert_eq!(m.images, [Some(Image { w: 2, h: 1, levels: vec![vec![255, 0, 0, 255, 0, 255, 0, 255], vec![128, 128, 0, 255]] })]);
        assert!(m.follows.is_empty() && m.takes.is_empty() && m.glb == still());
        assert!(read(b"glTF nope".to_vec()).is_err());
    }

    #[test]
    fn the_whole_model_is_in_view_when_it_opens() {
        let (lo, hi) = ([-1.2, -0.3, -2.5], [1.2, 1.6, 2.5]);
        let (c, r) = frame(lo, hi);
        assert_eq!(c, [0.0, 0.65, 0.0]);
        let vp = Eye { yaw: 0.7, pitch: 0.35, zoom: 1.0 }.view(c, r, [1600, 900]).vp;
        for k in 0..8 {
            let q: [f32; 3] = std::array::from_fn(|i| if k >> i & 1 == 1 { hi[i] } else { lo[i] });
            let clip: Vec<f32> = (0..4).map(|row| vp[row] * q[0] + vp[4 + row] * q[1] + vp[8 + row] * q[2] + vp[12 + row]).collect();
            let w = clip[3];
            assert!(w > 0.0 && clip[0].abs() < w && clip[1].abs() < w && (0.0..1.0).contains(&(clip[2] / w)), "corner {q:?}: {clip:?}");
        }
        // a model with no size still gets one to frame
        assert_eq!(frame([1.0; 3], [1.0; 3]).1, 0.01);
    }

    /// The bones are where the animation has them, and a rotation goes the short way.
    #[test]
    fn an_animation_moves_what_follows_its_bones() {
        let m = read(moving()).unwrap();
        assert_eq!(m.takes.iter().map(|t| (t.name.as_str(), t.seconds)).collect::<Vec<_>>(), [("wave", 2.0), ("jump", 0.5)]);
        let at = |v: usize, take, t| {
            let (bones, f) = (m.pose(take, t), m.follows[v]);
            assert_eq!(f.weights[0], 1.0);
            apply(&bones[usize::from(f.bones[0])], m.verts[v].pos)
        };
        let h = 0.5f32.sqrt();
        // the tip of the hat, one metre from the arm's bone
        near(at(5, 0, 0.0), [0.0, 2.0, 0.0]);
        near(at(5, 0, 1.0), [-h, 1.0 + h, 0.0]);
        near(at(5, 0, 2.0), [-1.0, 1.0, 0.0]);
        near(at(5, 0, 9.0), [-1.0, 1.0, 0.0]);
        near(at(2, 0, 2.0), [0.0, 1.0, 0.0]);
        // the arm is on the hip, and is as it was made where the animation says nothing of it
        near(at(5, 1, 0.25), [0.0, 3.5, 0.0]);
        near(at(2, 1, 0.5), [0.0, 4.0, 0.0]);
        let (lo, hi) = m.reach(0);
        near(lo, [-1.0, 0.0, 0.0]);
        near(hi, [0.5, 2.0, 0.0]);
        near(m.reach(1).1, [0.5, 5.0, 0.0]);
    }

    /// What is under the clothes is there only without them, and the body it stands for goes.
    #[test]
    fn a_ped_is_shown_without_what_was_taken_off() {
        let m = read(moving()).unwrap();
        let shown = |off: &[&str]| m.shown(&off.iter().copied().collect(), &m.pose(0, 0.0), &ONE, 0.001).iter().map(|s| (s.part, s.count)).collect::<Vec<_>>();
        assert_eq!(shown(&[]), [(0, 3), (1, 3)]);
        assert_eq!(shown(&["hair", "accessories"]), [(0, 3), (1, 3)]);
        assert_eq!(shown(&["clothes"]), [(2, 3)]);
    }

    /// Hairs in many layers are drawn as fewer and wider ones from afar, spread over all of them.
    #[test]
    fn far_hair_is_drawn_with_fewer_hairs() {
        assert!(hair_file("a.zsm_0") && hair_file("x.xsm") && !hair_file("a.zsmx") && !hair_file("zsm"));
        // 100 strips of one square centimetre on the same spot
        let v: Vec<Vertex> = (0..100).flat_map(|_| [[0.0, 0.0], [0.01, 0.0], [0.0, 0.01], [0.01, 0.01]]).map(|[x, y]| Vertex { pos: [x, y, 0.0], ..Default::default() }).collect();
        let mut idx: Vec<u32> = (0..100).flat_map(|h| [0, 1, 2, 2, 1, 3].map(|i| 4 * h + i)).collect();
        let hair = strands(&v, &mut idx, true);
        assert_eq!((hair.each, hair.wide), (6, 0.01));
        assert!((hair.layers - 100.0).abs() < 0.1);
        let first: HashSet<u32> = idx.chunks(6).map(|h| h[0] / 4).collect();
        assert_eq!((first.len(), idx[0], idx[6] / 4), (100, 0, 63));
        let part = Part { count: 600, hair: Some(hair), some: vec![([0.0; 3], 0)], ..Default::default() };
        let m = Scene { parts: vec![part], ..Default::default() };
        let shown = |pixel| m.shown(&HashSet::new(), &[], &ONE, pixel)[0];
        // near: a hair is ten pixels wide, so all of them are drawn as they are. Far: ten of them make a pixel
        assert_eq!(shown(0.001), Shown { part: 0, count: 600, hair: 1.0, solid: true });
        let far = shown(0.1);
        assert!(far.count == 60 && (far.hair - 10.0).abs() < 1e-3, "{far:?}");
    }

    /// Which way a picture's right and top run on the model, for its normal map, also where it is mirrored.
    #[test]
    fn a_normal_map_knows_its_right() {
        let tri = |uv: [[f32; 2]; 3]| {
            let mut v: Vec<Vertex> = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].into_iter().zip(uv).map(|(pos, uv)| Vertex { pos, uv, ..Default::default() }).collect();
            rightward(&mut v, &[0, 1, 2]);
            v[0].right
        };
        assert_eq!(tri([[0.0, 1.0], [1.0, 1.0], [0.0, 0.0]]), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(tri([[1.0, 1.0], [0.0, 1.0], [1.0, 0.0]]), [-1.0, 0.0, 0.0, -1.0]);
        // one without a size in the picture says nothing
        assert_eq!(tri([[0.0; 2]; 3]), [0.0, 0.0, 0.0, 1.0]);
    }
}
