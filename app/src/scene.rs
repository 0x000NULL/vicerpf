//! What the 3D view draws: a glTF binary read into triangles, pictures and animations, and the sums that go with them (where an
//! animation has every bone at a moment, how much of a ped is shown). gpu.rs draws it, model.rs and clips.rs show it.
//!
//! A file without animations is taken as it stands: its nodes' places are in the vertices. In one with animations every mesh follows
//! bones: those of its skin, or its own node as the only one. Shapes (glTF's morph targets, a face's lips) move the vertices before the
//! bones do: `Scene::shaped` has those vertices at a moment.

use rayon::prelude::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Column-major 4x4.
pub type M4 = [f32; 16];
pub const ONE: M4 = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// The most a scene can have. A file can be damaged, and say it has more of something than any computer can hold: so everything is counted
/// before room is made for it.
struct Most {
    /// what fits in a buffer that every graphics card has to give (256 MiB)
    verts: usize,
    idx: usize,
    parts: usize,
    /// the vertices that all shapes move together (about 450 MB of memory). The game's largest head has 437 shapes
    moves: usize,
    /// the times and the values of all animations
    keys: usize,
    /// the pixels of all pictures (about 1.5 GB of memory)
    pixels: u64,
}

const MOST: Most = Most { verts: (256 << 20) / 48, idx: (256 << 20) / 4, parts: 1 << 16, moves: 16 << 20, keys: 64 << 20, pixels: 1 << 28 };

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
    /// that a file with animations has shapes for it
    pub shaped: Option<Shaped>,
}

/// Where the vertices of a part with shapes are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shaped {
    /// its first one in `Scene::verts`, and how many it has
    pub first: usize,
    pub n: usize,
    /// its first one in what `Scene::shaped` gives
    pub at: usize,
}

/// One shape of a part: what it adds to a vertex at a weight of 1.
struct Shape {
    /// whose weights it goes by (a place in `Scene::nodes`), and which of them is its own
    node: usize,
    which: usize,
    /// the vertices it moves (places in what `Scene::shaped` gives), and what it adds to their points and their normals
    moves: Vec<(u32, [f32; 3], [f32; 3])>,
}

/// How a track goes from one key to the next.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Way {
    /// it stays, and jumps at the next key
    Step,
    Line,
    /// each key has three values: the slope it is reached with, its value and the slope it is left with
    Curve,
}

/// The values one animation gives a node: its translation (0), rotation (1), scale (2) or the weights of its mesh's shapes (3).
#[derive(Debug)]
struct Track {
    node: usize,
    what: usize,
    way: Way,
    times: Vec<f32>,
    /// `n` for each key (three times as many for a curve)
    values: Vec<f32>,
    n: usize,
}

#[derive(Debug)]
pub struct Take {
    pub name: String,
    pub seconds: f32,
    tracks: Vec<Track>,
}

struct Node {
    /// its parent's place in `Scene::nodes`, which is before its own
    up: Option<usize>,
    rest: M4,
    trs: [[f32; 4]; 3],
    /// the weights of its mesh's shapes where no animation says any
    weights: Vec<f32>,
}

#[derive(Default)]
pub struct Scene {
    /// tells one scene from the next, so the GPU buffers are made again only for a new one
    pub id: usize,
    /// it took too long to draw (gpu.rs), so it isn't drawn until somebody asks for it again
    pub slow: std::sync::atomic::AtomicBool,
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
    shapes: Vec<Shape>,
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
    limited(glb, &MOST)
}

fn too_many(what: &str) -> String {
    format!("the {what} of this model are too many to show")
}

/// What is in the glb, and its binary part.
fn opened(glb: &[u8]) -> Result<(gltf::Document, Vec<u8>), String> {
    use gltf::json::validation::{Checked, USize64};
    let g = gltf::Gltf::from_slice_without_validation(glb).map_err(|e| format!("not a glTF binary: {e}"))?;
    let (mut j, mut blob) = (g.document.into_json(), g.blob.unwrap_or_default());
    // values that the file has no bytes for are all 0. The reader wants to be told one of them at least
    if j.accessors.iter().any(|a| a.buffer_view.is_none() && a.sparse.is_none()) {
        use gltf::json::accessor::{sparse, ComponentType, IndexComponentType};
        use gltf::json::{buffer, Buffer, Index};
        if j.buffers.is_empty() {
            j.buffers.push(Buffer { byte_length: USize64(0), uri: None, name: None, extensions: None, extras: Default::default() });
        }
        // (as long as the largest value there is, sixteen numbers)
        j.buffer_views.push(buffer::View { buffer: Index::new(0), byte_length: USize64(64), byte_offset: Some(USize64(blob.len() as u64)), byte_stride: None, name: None, target: None, extensions: None, extras: Default::default() });
        blob.extend([0; 64]);
        let zeros = Index::new(j.buffer_views.len() as u32 - 1);
        for a in j.accessors.iter_mut().filter(|a| a.buffer_view.is_none() && a.sparse.is_none()) {
            a.sparse = Some(sparse::Sparse {
                count: USize64(1),
                indices: sparse::Indices { buffer_view: zeros, byte_offset: USize64(0), component_type: Checked::Valid(IndexComponentType(ComponentType::U8)), extensions: None, extras: Default::default() },
                values: sparse::Values { buffer_view: zeros, byte_offset: USize64(0), extensions: None, extras: Default::default() },
                extensions: None,
                extras: Default::default(),
            });
        }
    }
    Ok((gltf::Document::from_json(j).map_err(|e| format!("it is damaged: {e}"))?, blob))
}

fn limited(glb: Vec<u8>, most: &Most) -> Result<Scene, String> {
    static IDS: AtomicUsize = AtomicUsize::new(1);
    let (g, blob) = opened(&glb)?;
    let blob = &blob[..];
    let files: Vec<_> = g
        .images()
        .map(|im| match im.source() {
            gltf::image::Source::View { view, .. } => blob.get(view.offset()..view.offset().saturating_add(view.length())),
            gltf::image::Source::Uri { .. } => None,
        })
        .collect();
    if files.iter().map(|f| f.map_or(0, pixels)).fold(0, u64::saturating_add) > most.pixels {
        return Err("the pictures of this model are too large to show".into());
    }
    let images = files.into_par_iter().map(|f| png_rgba(f?)).collect();
    let mut s = Scene { id: IDS.fetch_add(1, Ordering::Relaxed), images, lo: [f32::MAX; 3], hi: [f32::MIN; 3], ..Default::default() };
    let mut keys = 0usize;
    for a in g.animations() {
        let mut tracks: Vec<Track> = Vec::new();
        for c in a.channels() {
            let k = c.sampler();
            keys = keys.saturating_add(k.input().count()).saturating_add(k.output().count());
            if keys > most.keys {
                return Err(too_many("animations"));
            }
            tracks.extend(track(&c, blob));
        }
        s.takes.push(Take { name: a.name().unwrap_or("animation").to_string(), seconds: tracks.iter().filter_map(|t| t.times.last()).fold(0.0, |a, b| a.max(*b)), tracks });
    }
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
    let first: Vec<gltf::Node> = match g.default_scene().or_else(|| g.scenes().next()) {
        Some(sc) => sc.nodes().collect(),
        None => {
            let children: HashSet<usize> = g.nodes().flat_map(|n| n.children().map(|c| c.index()).collect::<Vec<_>>()).collect();
            g.nodes().filter(|n| !children.contains(&n.index())).collect()
        }
    };
    // each node's place in `nodes`. Every node is in one place only: a damaged file's can be in several, or in itself, which has no end
    let mut places: Vec<Option<usize>> = vec![None; g.nodes().len()];
    // (a list and not a function that calls itself: nodes can be in each other as deep as they like)
    let mut todo: Vec<_> = first.into_iter().rev().map(|n| (n, None, ONE)).collect();
    while let Some((node, up, parent)) = todo.pop() {
        if places[node.index()].is_none() {
            let me = s.nodes.len();
            places[node.index()] = Some(me);
            let at = visit(&node, up, &parent, blob, &skins, &mut s, most)?;
            let children = todo.len();
            todo.extend(node.children().map(|c| (c, Some(me), at)));
            todo[children..].reverse();
        }
    }
    for b in &mut s.bones[..own] {
        b.0 = places[b.0].ok_or("a bone of this model is not in its scene")?;
    }
    if s.bones.len() > usize::from(u16::MAX) {
        return Err(too_many("bones"));
    }
    for t in s.takes.iter_mut().flat_map(|t| &mut t.tracks) {
        // one that moves nothing of the scene goes to no node
        t.node = places[t.node].unwrap_or(usize::MAX);
    }
    if s.idx.is_empty() {
        return Err("nothing to draw in this model".into());
    }
    s.glb = glb;
    Ok(s)
}

fn flat(m: [[f32; 4]; 4]) -> M4 {
    m.as_flattened().try_into().unwrap()
}

fn track(c: &gltf::animation::Channel, blob: &[u8]) -> Option<Track> {
    use gltf::animation::util::ReadOutputs::*;
    use gltf::animation::Interpolation;
    let r = c.reader(|b| matches!(b.source(), gltf::buffer::Source::Bin).then_some(blob));
    let mut times: Vec<f32> = r.read_inputs()?.collect();
    let (what, n, mut values): (usize, usize, Vec<f32>) = match r.read_outputs()? {
        Translations(v) => (0, 3, v.flatten().collect()),
        Rotations(v) => (1, 4, v.into_f32().flatten().collect()),
        Scales(v) => (2, 3, v.flatten().collect()),
        // as many for each key as the mesh has shapes
        MorphTargetWeights(v) => (3, c.target().node().mesh()?.primitives().map(|p| p.morph_targets().len()).max()?, v.into_f32().collect()),
    };
    let (way, each) = match c.sampler().interpolation() {
        Interpolation::Step => (Way::Step, n),
        Interpolation::Linear => (Way::Line, n),
        Interpolation::CubicSpline => (Way::Curve, 3 * n),
    };
    let keys = times.len().min(values.len().checked_div(each)?);
    times.truncate(keys);
    values.truncate(keys * each);
    (keys > 0).then(|| Track { node: c.target().node().index(), what, way, times, values, n })
}

/// Takes a node and its mesh into the scene: where it is.
fn visit(node: &gltf::Node, up: Option<usize>, parent: &M4, blob: &[u8], skins: &[usize], s: &mut Scene, most: &Most) -> Result<M4, String> {
    let rest = flat(node.transform().matrix());
    let at = mul(parent, &rest);
    let (t, r, z) = node.transform().decomposed();
    let me = s.nodes.len();
    let weights = node.weights().or_else(|| node.mesh()?.weights()).unwrap_or_default().to_vec();
    s.nodes.push(Node { up, rest, trs: [[t[0], t[1], t[2], 0.0], r, [z[0], z[1], z[2], 0.0]], weights });
    // the bone of the meshes here that have none
    let mut alone = None;
    if let Some(mesh) = node.mesh() {
        let about = extras(mesh.extras());
        let strips = hair_file(mesh.name().unwrap_or(""));
        for p in mesh.primitives().filter(|p| p.mode() == gltf::mesh::Mode::Triangles) {
            let r = p.reader(|b| matches!(b.source(), gltf::buffer::Source::Bin).then_some(blob));
            let n = p.get(&gltf::Semantic::Positions).map_or(0, |a| a.count());
            for (what, has, more, most) in [("vertices", s.verts.len(), n, most.verts), ("triangles", s.idx.len(), p.indices().map_or(n, |a| a.count()), most.idx), ("parts", s.parts.len(), 1, most.parts)] {
                if has.saturating_add(more) > most {
                    return Err(too_many(what));
                }
            }
            let Some(pos) = r.read_positions() else { continue };
            let mut v: Vec<Vertex> = pos.map(|pos| Vertex { pos, ..Default::default() }).collect();
            let uv = r.read_tex_coords(0).map(|t| v.iter_mut().zip(t.into_f32()).for_each(|(v, uv)| v.uv = uv)).is_some();
            let normal = r.read_normals().map(|n| v.iter_mut().zip(n).for_each(|(v, n)| v.normal = n)).is_some();
            let mut idx: Vec<u32> = match r.read_indices() {
                // a triangle with an index past the primitive's vertices would draw another part's: left out
                Some(i) => i.into_u32().collect::<Vec<_>>().chunks_exact(3).filter(|t| t.iter().all(|&i| (i as usize) < v.len())).flatten().copied().collect(),
                None => (0..v.len() as u32 / 3 * 3).collect(),
            };
            let mut shapes: Vec<Shape> = Vec::new();
            let mut moved: usize = s.shapes.iter().map(|k| k.moves.len()).sum();
            for (which, (points, normals, _)) in r.read_morph_targets().enumerate() {
                let shape = || Shape { node: me, which, moves: moves(v.len(), points, normals.filter(|_| normal)) };
                if s.takes.is_empty() {
                    // as strong as the file has it, for good
                    if s.nodes[me].weights.get(which).is_some_and(|w| *w != 0.0) {
                        let shape = shape();
                        add(&mut v, &[shape], |_| &s.nodes[me].weights);
                    }
                } else {
                    let shape = shape();
                    moved += shape.moves.len();
                    if moved > most.moves {
                        return Err(too_many("shapes"));
                    }
                    shapes.extend(Some(shape).filter(|k| !k.moves.is_empty()));
                }
            }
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
                .step_by(apart(v.len()))
                .map(|i| {
                    let bone = first.map_or(0, |()| {
                        let f = &s.follows[base + i];
                        let most = (0..8).fold(0, |a, b| if f.weights[b] > f.weights[a] { b } else { a });
                        usize::from(f.bones[most])
                    });
                    (v[i].pos, bone)
                })
                .collect();
            let shaped = (!shapes.is_empty()).then(|| Shaped { first: base, n: v.len(), at: s.parts.iter().filter_map(|p| p.shaped).map(|p| p.n).sum() });
            if let Some(Shaped { at, .. }) = shaped {
                shapes.iter_mut().flat_map(|k| &mut k.moves).for_each(|m| m.0 += at as u32);
                s.shapes.append(&mut shapes);
            }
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
                shaped,
            });
        }
    }
    Ok(at)
}

/// What a shape adds to which of the `n` vertices of its part.
fn moves(n: usize, points: Option<impl Iterator<Item = [f32; 3]>>, normals: Option<impl Iterator<Item = [f32; 3]>>) -> Vec<(u32, [f32; 3], [f32; 3])> {
    let (mut points, mut normals) = (points.into_iter().flatten(), normals.into_iter().flatten());
    (0..n as u32).map(|i| (i, points.next().unwrap_or_default(), normals.next().unwrap_or_default())).filter(|m| (m.1, m.2) != ([0.0; 3], [0.0; 3])).collect()
}

/// Adds `shapes` to the vertices they move, each as much as `weights` of its node says.
fn add<'a>(v: &mut [Vertex], shapes: &[Shape], weights: impl Fn(usize) -> &'a [f32]) {
    for k in shapes {
        let w = weights(k.node).get(k.which).copied().unwrap_or(0.0);
        if w != 0.0 {
            for (i, point, normal) in &k.moves {
                let v = &mut v[*i as usize];
                for c in 0..3 {
                    v.pos[c] += w * point[c];
                    v.normal[c] += w * normal[c];
                }
            }
        }
    }
}

/// How far apart the points of `Part::some` are among a part's `n` vertices.
fn apart(n: usize) -> usize {
    n.div_ceil(400).max(1)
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

/// How many pixels a PNG says it has.
fn pixels(b: &[u8]) -> u64 {
    png::Decoder::new(std::io::Cursor::new(b)).read_info().map_or(0, |r| u64::from(r.info().width) * u64::from(r.info().height))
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

/// Puts a track's values at second `t` into `out`: before its first key they are the first one's, after its last the last one's. A rotation
/// goes the short way and comes out at unit length.
fn keyed(k: &Track, t: f32, out: &mut [f32]) {
    let b = k.times.partition_point(|&x| x <= t).min(k.times.len() - 1);
    let a = b.saturating_sub(1);
    let long = k.times[b] - k.times[a];
    let part = if long > 0.0 { ((t - k.times[a]) / long).clamp(0.0, 1.0) } else { 0.0 };
    let (n, each) = (k.n, if k.way == Way::Curve { 3 } else { 1 });
    // the values of a key, or for a curve its slopes (0 and 2)
    let key = |i: usize, which: usize| &k.values[(i * each + which) * n..][..n];
    let (x, y) = (key(a, each / 2), key(b, each / 2));
    match k.way {
        Way::Step => out.copy_from_slice(if part < 1.0 { x } else { y }),
        Way::Line => {
            let way = if k.what == 1 && x.iter().zip(y).map(|(x, y)| x * y).sum::<f32>() < 0.0 { -1.0 } else { 1.0 };
            out.iter_mut().enumerate().for_each(|(i, o)| *o = x[i] * (1.0 - part) + way * y[i] * part);
        }
        Way::Curve => {
            let (p, p2, p3) = (part, part * part, part * part * part);
            let (leaves, comes) = (key(a, 2), key(b, 0));
            out.iter_mut().enumerate().for_each(|(i, o)| *o = (2.0 * p3 - 3.0 * p2 + 1.0) * x[i] + (3.0 * p2 - 2.0 * p3) * y[i] + long * ((p3 - 2.0 * p2 + p) * leaves[i] + (p3 - p2) * comes[i]));
        }
    }
    let long = out.iter().map(|x| x * x).sum::<f32>().sqrt();
    if k.what == 1 && long > 0.0 {
        out.iter_mut().for_each(|x| *x /= long);
    }
}

impl Scene {
    /// What every bone does to a vertex at second `t` of the animation `take`.
    pub fn pose(&self, take: usize, t: f32) -> Vec<M4> {
        let mut moved: Vec<Option<[[f32; 4]; 3]>> = vec![None; self.nodes.len()];
        for k in self.tracks(take).filter(|k| k.what < 3) {
            keyed(k, t, &mut moved[k.node].get_or_insert(self.nodes[k.node].trs)[k.what][..k.n]);
        }
        let mut at: Vec<M4> = Vec::with_capacity(self.nodes.len());
        for (n, m) in self.nodes.iter().zip(&moved) {
            let own = m.map_or(n.rest, |[t, r, s]| trs(t, r, s));
            at.push(n.up.map_or(own, |up| mul(&at[up], &own)));
        }
        self.bones.iter().map(|(n, inverse)| mul(&at[*n], inverse)).collect()
    }

    /// The tracks of the animation `take` that move something here.
    fn tracks(&self, take: usize) -> impl Iterator<Item = &Track> {
        self.takes.get(take).map_or(&[][..], |t| &t.tracks).iter().filter(|k| k.node < self.nodes.len())
    }

    /// The vertices of the parts that have shapes, one part after the other, as the shapes have them at second `t` of the animation `take`.
    /// The bones move them after that.
    pub fn shaped(&self, take: usize, t: f32) -> Vec<Vertex> {
        let mut v: Vec<Vertex> = self.parts.iter().filter_map(|p| p.shaped).flat_map(|p| &self.verts[p.first..][..p.n]).copied().collect();
        if !v.is_empty() {
            let mut now: Vec<Option<Vec<f32>>> = vec![None; self.nodes.len()];
            for k in self.tracks(take).filter(|k| k.what == 3) {
                keyed(k, t, now[k.node].insert(vec![0.0; k.n]));
            }
            add(&mut v, &self.shapes, |n| now[n].as_ref().unwrap_or(&self.nodes[n].weights));
            for p in self.parts.iter().filter(|p| p.hair.is_some()).filter_map(|p| p.shaped) {
                halfway(&mut v[p.at..][..p.n]);
            }
        }
        v
    }

    /// The box that holds all the animation `take` shows, from start to end.
    pub fn reach(&self, take: usize) -> ([f32; 3], [f32; 3]) {
        let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
        let seconds = self.takes.get(take).map_or(0.0, |t| t.seconds);
        for k in 0..=16 {
            let t = seconds * k as f32 / 16.0;
            let (bones, shaped) = (self.pose(take, t), self.shaped(take, t));
            let points = self.parts.iter().flat_map(|p| p.some.iter().enumerate().map(|(i, (at, bone))| (p.shaped.map_or(*at, |s| shaped[s.at + i * apart(s.n)].pos), bone)));
            for (p, bone) in points {
                let w = bones.get(*bone).map_or(p, |b| apply(b, p));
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

    /// A 2x1 PNG, red and green.
    fn red_green() -> Vec<u8> {
        let mut png = Vec::new();
        {
            let mut e = png::Encoder::new(&mut png, 2, 1);
            e.set_color(png::ColorType::Rgb);
            e.write_header().unwrap().write_image_data(&[255, 0, 0, 0, 255, 0]).unwrap();
        }
        png
    }

    /// One part of three triangles: a red one, a larger green one behind it, and a green one up on the right.
    pub(crate) fn pile() -> Vec<u8> {
        let mut b = Bin::default();
        let pos = b.numbers("VEC3", 3, &[-0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0., 1.5, 0.5, -1.2, 0., -0.5, 1.2, 0., -0.5, 0., 2.4, -0.5, 1., 1.8, 0., 1.5, 1.8, 0., 1., 2.4, 0.]);
        let uv = b.numbers("VEC2", 2, &[[0.25, 0.5].repeat(3), [0.75, 0.5].repeat(6)].concat());
        let png = b.view(&red_green());
        b.glb(json!({
            "scenes": [{ "nodes": [0] }], "nodes": [{ "mesh": 0 }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": pos, "TEXCOORD_0": uv }, "material": 0 }] }],
            "materials": [{ "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 } } }],
            "textures": [{ "source": 0 }], "images": [{ "bufferView": png, "mimeType": "image/png" }]
        }))
    }

    /// One triangle textured by a 2x1 PNG, and the same triangle again, unindexed, moved by its node and plain red.
    pub(crate) fn still() -> Vec<u8> {
        let png = red_green();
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

    /// Three triangles beside each other, each one metre high: a green one without shapes, a red one, and a blue one that the file has at
    /// full height. The shapes of the red and the blue one: 0 makes them one metre higher and tips their normals up, 1 moves their top one
    /// metre to the left. In `talk` the red one's weights go from 0, 0 to 1, 0 and 1, 1 in two seconds, in the way of `how`. In `turn` it
    /// makes a quarter turn to its left in two seconds, and its shapes stay as the file has them: half of 1.
    pub(crate) fn talking(how: &str) -> Vec<u8> {
        faces(how, |_| ())
    }

    pub(crate) fn faces(how: &str, change: impl Fn(&mut Value)) -> Vec<u8> {
        let mut b = Bin::default();
        let pos = b.numbers("VEC3", 3, &[-0.5, 0., 0., 0.5, 0., 0., 0., 1., 0.]);
        let normal = b.numbers("VEC3", 3, &[0., 0., 1.].repeat(3));
        let higher = b.numbers("VEC3", 3, &[0., 0., 0., 0., 0., 0., 0., 1., 0.]);
        let up = b.numbers("VEC3", 3, &[0., 1., 0.].repeat(3));
        // only the third point is in the file, as Extract as glTF writes them
        let (which, value) = (b.view(&2u32.to_le_bytes()), b.view(&[-1f32, 0., 0.].map(f32::to_le_bytes).concat()));
        b.2.push(json!({ "componentType": 5126, "count": 3, "type": "VEC3", "min": [-1, 0, 0], "max": [0, 0, 0], "sparse": { "count": 1, "indices": { "bufferView": which, "componentType": 5125 }, "values": { "bufferView": value } } }));
        let left = b.2.len() - 1;
        let times = b.numbers("SCALAR", 1, &[0., 1., 2.]);
        let weights = b.numbers("SCALAR", 1, if how == "CUBICSPLINE" {
            // (each key: how fast it comes, where it is, how fast it goes)
            &[0., 0., 0., 0., 2., 0., 0., 0., 1., 0., 0., 0., 0., 0., 1., 1., 0., 0.]
        } else {
            &[0., 0., 1., 0., 1., 1.]
        });
        let (two, h) = (b.numbers("SCALAR", 1, &[0., 2.]), 0.5f32.sqrt());
        let turn = b.numbers("VEC4", 4, &[0., 0., 0., 1., 0., 0., h, h]);
        let mesh = |material: usize| json!({ "weights": [0.0, 0.5], "primitives": [{ "attributes": { "POSITION": pos, "NORMAL": normal }, "targets": [{ "POSITION": higher, "NORMAL": up }, { "POSITION": left }], "material": material }] });
        let colour = |c: [f32; 4]| json!({ "pbrMetallicRoughness": { "baseColorFactor": c } });
        let mut j = json!({
            "scenes": [{ "nodes": [0, 1, 2] }],
            "nodes": [{ "mesh": 0, "translation": [-1, 0, 0] }, { "mesh": 1 }, { "mesh": 2, "translation": [1, 0, 0], "weights": [1.0, 0.0] }],
            "meshes": [{ "primitives": [{ "attributes": { "POSITION": pos }, "material": 0 }] }, mesh(1), mesh(2)],
            "materials": [colour([0., 1., 0., 1.]), colour([1., 0., 0., 1.]), colour([0., 0., 1., 1.])],
            "animations": [
                { "name": "talk", "channels": [{ "sampler": 0, "target": { "node": 1, "path": "weights" } }], "samplers": [{ "input": times, "output": weights, "interpolation": how }] },
                { "name": "turn", "channels": [{ "sampler": 0, "target": { "node": 1, "path": "rotation" } }], "samplers": [{ "input": two, "output": turn }] }
            ]
        });
        j["accessors"] = json!(b.2);
        change(&mut j);
        b.2 = serde_json::from_value(j["accessors"].take()).unwrap();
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

    /// The shapes are as strong as the animation has them, in each of the three ways from key to key.
    #[test]
    fn an_animation_moves_the_shapes() {
        for (how, half, more) in [("LINEAR", [0.0, 1.5, 0.0], [-0.5, 2.0, 0.0]), ("STEP", [0.0, 1.0, 0.0], [0.0, 2.0, 0.0]), ("CUBICSPLINE", [0.0, 1.75, 0.0], [-0.5, 2.0, 0.0])] {
            let m = read(talking(how)).unwrap();
            assert_eq!(m.takes.iter().map(|t| (t.name.as_str(), t.seconds)).collect::<Vec<_>>(), [("talk", 2.0), ("turn", 2.0)]);
            assert_eq!(m.parts.iter().map(|p| p.shaped.map(|s| (s.first, s.n, s.at))).collect::<Vec<_>>(), [None, Some((3, 3, 0)), Some((6, 3, 3))]);
            let red = |t| m.shaped(0, t)[2].pos;
            for (t, at) in [(0.0, [0.0, 1.0, 0.0]), (0.5, half), (1.0, [0.0, 2.0, 0.0]), (1.5, more), (2.0, [-1.0, 2.0, 0.0]), (9.0, [-1.0, 2.0, 0.0])] {
                near(red(t), at);
            }
            // what no shape moves stays, and the blue one is as its node has it, which says more than its mesh
            let v = m.shaped(0, 2.0);
            assert_eq!(v.len(), 6);
            near(v[0].pos, [-0.5, 0.0, 0.0]);
            near(v[5].pos, [0.0, 2.0, 0.0]);
            near(v[0].normal, [0.0, 1.0, 1.0]);
            near(m.shaped(0, 0.0)[0].normal, [0.0, 0.0, 1.0]);
        }
    }

    /// The bones move what the shapes have made, and all of it is in view.
    #[test]
    fn the_shapes_go_before_the_bones() {
        let m = read(talking("LINEAR")).unwrap();
        let (bones, v) = (m.pose(1, 2.0), m.shaped(1, 2.0));
        near(v[2].pos, [-0.5, 1.0, 0.0]);
        near(apply(&bones[usize::from(m.follows[5].bones[0])], v[2].pos), [-1.0, -0.5, 0.0]);
        let (lo, hi) = m.reach(0);
        near(lo, [-1.5, 0.0, 0.0]);
        near(hi, [1.5, 2.0, 0.0]);
        near(m.reach(1).0, [-1.5, -0.5, 0.0]);
    }

    /// A file without animations has its shapes for good, and one without shapes has no more to move than it had.
    #[test]
    fn a_still_file_has_its_shapes_in_it() {
        let m = read(faces("LINEAR", |j| j["animations"] = json!([]))).unwrap();
        assert!(m.takes.is_empty() && m.parts.iter().all(|p| p.shaped.is_none()) && m.shaped(0, 0.0).is_empty());
        near(m.verts[2].pos, [-1.0, 1.0, 0.0]);
        near(m.verts[5].pos, [-0.5, 1.0, 0.0]);
        near(m.verts[8].pos, [1.0, 2.0, 0.0]);
        for glb in [still(), moving()] {
            let m = read(glb).unwrap();
            assert!(m.parts.iter().all(|p| p.shaped.is_none()) && m.shaped(0, 0.5).is_empty());
        }
    }

    /// What says it has more than there is room for is refused before room is made for it.
    #[test]
    fn a_file_that_says_too_much_is_refused() {
        let why = |glb: Vec<u8>, most: &Most| limited(glb, most).err().unwrap_or_default();
        // just enough room for it, and one less of each
        let has = |change: fn(&mut Most)| {
            let mut most = Most { verts: 9, idx: 9, parts: 3, moves: 8, keys: 3 + 6 + 2 + 2, pixels: 0 };
            change(&mut most);
            why(talking("LINEAR"), &most)
        };
        assert_eq!(has(|_| ()), "");
        assert_eq!(has(|m| m.verts -= 1), "the vertices of this model are too many to show");
        assert_eq!(has(|m| m.idx -= 1), "the triangles of this model are too many to show");
        assert_eq!(has(|m| m.parts -= 1), "the parts of this model are too many to show");
        assert_eq!(has(|m| m.moves -= 1), "the shapes of this model are too many to show");
        assert_eq!(has(|m| m.keys -= 1), "the animations of this model are too many to show");
        // (its first mesh has six indices, three of which are left out)
        assert_eq!(why(still(), &Most { idx: 6, ..MOST }), "");
        assert_eq!(why(still(), &Most { idx: 5, ..MOST }), "the triangles of this model are too many to show");
        assert_eq!(why(still(), &Most { pixels: 2, ..MOST }), "");
        assert_eq!(why(still(), &Most { pixels: 1, ..MOST }), "the pictures of this model are too large to show");
        // four billion of something, in a file of 2 KB: values that are 0 but for one, and those that are all 0
        const LOTS: u64 = 4_000_000_000;
        let one = |j: &Value| j["accessors"][4]["sparse"].clone();
        for (place, what) in [(0, "vertices"), (5, "animations"), (6, "animations")] {
            for all in [false, true] {
                let glb = faces("LINEAR", |j| {
                    let mut a = json!({ "componentType": 5126, "count": LOTS, "type": if place == 0 { "VEC3" } else { "SCALAR" }, "min": [0, 0, 0], "max": [0, 0, 0] });
                    if !all {
                        a["sparse"] = one(j);
                    }
                    j["accessors"][place] = a;
                });
                assert_eq!(why(glb, &MOST), format!("the {what} of this model are too many to show"), "{place} {all}");
            }
        }
        let indices = faces("LINEAR", |j| {
            j["accessors"].as_array_mut().unwrap().push(json!({ "componentType": 5125, "count": LOTS, "type": "SCALAR" }));
            j["meshes"][0]["primitives"][0]["indices"] = json!(j["accessors"].as_array().unwrap().len() - 1);
        });
        assert_eq!(why(indices, &MOST), "the triangles of this model are too many to show");
        // a picture of 300,000 by 300,000 pixels, which has none of them
        let mut glb = still();
        let at = glb.windows(4).position(|w| w == b"IHDR").unwrap();
        glb[at + 4..at + 12].copy_from_slice(&[300_000u32.to_be_bytes(), 300_000u32.to_be_bytes()].concat());
        let sum = crc(&glb[at..at + 17]);
        glb[at + 17..at + 21].copy_from_slice(&sum.to_be_bytes());
        assert_eq!(why(glb, &MOST), "the pictures of this model are too large to show");
    }

    /// The sum at the end of a PNG's chunk.
    fn crc(b: &[u8]) -> u32 {
        !b.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }))
    }

    /// Values that the file has no bytes for are all 0, for a shape that moves nothing and for weights.
    #[test]
    fn values_that_are_not_in_the_file_are_zero() {
        let none = |j: &mut Value, i: usize| {
            j["accessors"][i].as_object_mut().unwrap().retain(|k, _| !["bufferView", "sparse"].contains(&k.as_str()));
        };
        let m = read(faces("LINEAR", |j| none(j, 4))).unwrap();
        near(m.shaped(0, 2.0)[2].pos, [0.0, 2.0, 0.0]);
        // (the mesh has the second one at half)
        let m = read(faces("LINEAR", |j| none(j, 6))).unwrap();
        near(m.shaped(0, 2.0)[2].pos, [0.0, 1.0, 0.0]);
        near(m.shaped(1, 0.0)[2].pos, [-0.5, 1.0, 0.0]);
    }

    /// A node that is in itself does not go on for ever, and nodes can be in each other as deep as they like.
    #[test]
    fn a_file_that_does_not_end_is_not_read_for_ever() {
        // two shapes on two parts: 0 moves all three points (their normals), 1 only one
        for inside in [1, 2] {
            let m = read(faces("LINEAR", |j| j["nodes"][1]["children"] = json!([inside]))).unwrap();
            assert_eq!(m.parts.len(), 3);
        }
        // (what is in a node comes in the file's order)
        let m = read(faces("LINEAR", |j| (j["nodes"][0]["children"], j["scenes"][0]["nodes"]) = (json!([2, 1]), json!([0])))).unwrap();
        assert_eq!(m.parts.iter().map(|p| p.colour).collect::<Vec<_>>(), [[0., 1., 0., 1.], [0., 0., 1., 1.], [1., 0., 0., 1.]]);
        const DEEP: usize = 300_000;
        let m = read(faces("LINEAR", |j| {
            let nodes = j["nodes"].as_array_mut().unwrap();
            nodes[2]["children"] = json!([3]);
            nodes.extend((4..3 + DEEP).map(|i| json!({ "children": [i], "translation": [0, 0.5, 0] })).chain([json!({ "mesh": 0 })]));
        }))
        .unwrap();
        assert_eq!((m.nodes.len(), m.parts.len(), m.nodes[DEEP + 2].up), (DEEP + 3, 4, Some(DEEP + 1)));
        near(apply(m.pose(0, 0.0).last().unwrap(), [0.0; 3]), [1.0, (DEEP - 1) as f32 / 2.0, 0.0]);
    }

    /// A curve goes by how long it is from key to key, and by the slopes on both sides of a stretch.
    #[test]
    fn a_curve_goes_by_its_slopes_and_its_time() {
        // two seconds from 1 to 4. It leaves with 3 a second and comes with 5 a second
        let k = Track { node: 0, what: 3, way: Way::Curve, times: vec![1.0, 3.0], values: vec![9.0, 1.0, 3.0, 5.0, 4.0, 9.0], n: 1 };
        let at = |t| {
            let mut out = [0.0];
            keyed(&k, t, &mut out);
            out[0]
        };
        // (worked out by hand: without the slopes the middle is at 2.5)
        assert_eq!([at(0.0), at(1.0), at(3.0), at(9.0)], [1.0, 1.0, 4.0, 4.0]);
        assert!((at(2.0) - 2.0).abs() < 1e-5, "{}", at(2.0));
        assert!((at(1.5) - 1.84375).abs() < 1e-5, "{}", at(1.5));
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
