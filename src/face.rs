//! `convert --face`: the expressions of a ped's head as shape keys (glTF morph targets) of its model.
//! docs/FORMAT.md, "The graph of a head".

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use vicerpf_core::exe::Exe;
use vicerpf_core::hash;
use vicerpf_core::rpf::Archive;

use crate::clip;
use crate::model;
use crate::psin::Dict;

/// `convert` adds the shapes when this is set (`--face`).
pub static ON: std::sync::OnceLock<()> = std::sync::OnceLock::new();
/// Whether a model of this run was a head with expressions.
pub static FOUND: AtomicBool = AtomicBool::new(false);

/// The field of a head setup that names the head's graph. The most detailed head's comes first, the next level's second.
const GRAPH: &str = "_0xA280E9BD";
/// The one that names the graph which makes the weights of the expressions from the tracks of a face, in the same order.
const EXPRESSIONS: &str = "_0xB6E94E62";
/// The kind of a clip's tracks that move a face.
pub const TRACK: u32 = 0x364D_3BDB;
/// No point of the graph moves the vertex.
const NONE: u16 = 0xFFFF;
/// A move of a vertex shorter than this, in metres, is left out.
const LEAST: f32 = 1e-5;

/// A drawable of a head in the glTF.
pub struct Head {
    /// Its number in the glTF.
    pub drawable: usize,
    /// The head's name, without `+hi` and the extension.
    pub stem: String,
    /// The most detailed level.
    pub high: bool,
    /// The point of each vertex, from 1, by geometry. Empty for a geometry without any.
    pub points: Vec<Vec<u16>>,
}

/// Those of the drawables `ds` of the model `name` (its decoded bytes `d`) whose vertices say which point of a graph
/// moves them.
pub fn heads(name: &str, d: &[u8], virt: usize, ds: &[model::Drawable]) -> Result<Vec<Head>> {
    let r = model::R { d, virt };
    let stem = name.rsplit('/').next().unwrap_or(name).split('.').next().unwrap_or_default();
    let (stem, high) = stem.strip_suffix("+hi").map_or((stem, false), |s| (s, true));
    let mut out = Vec::new();
    for (i, ((_, at), d)) in model::locate(d, virt)?.into_iter().zip(ds).enumerate() {
        let points = at.iter().zip(&d.geometries).map(|(&(_, g), geometry)| points(&r, g, geometry.positions.len())).collect::<Result<Vec<_>>>()?;
        if points.iter().any(|p| !p.is_empty()) {
            out.push(Head { drawable: i, stem: stem.to_string(), high, points });
        }
    }
    Ok(out)
}

/// The second u16 of vertex stream 20 for the first `n` vertices of the geometry at `g`, where the stream has 16 bytes a
/// vertex, as the heads have.
fn points(r: &model::R, g: usize, n: usize) -> Result<Vec<u16>> {
    let vb = r.v(g + 8).context("a geometry without vertices")?;
    let (data, decl) = (r.p(vb + 0x18).context("vertex data not in the physical block")?, r.v(vb + 0x40).context("vertices without a declaration")?);
    if r.d.get(decl + 0xD0 + 20) != Some(&16) {
        return Ok(Vec::new());
    }
    let at = data + r.u32(decl + 4 * 20)? as usize;
    let p = (0..n).map(|i| r.u16(at + 16 * i + 2)).collect::<Result<Vec<_>>>()?;
    Ok(if p.iter().all(|&p| p == NONE) { Vec::new() } else { p })
}

/// The archive `n` of the base pack.
fn packed(exe: &Exe, game: &Path, n: &str) -> Result<Archive> {
    let packs = Archive::open(exe, &game.join("packs.rpf"))?;
    let name = hash::name64(&format!("packs/base/{n}"));
    let e = packs.entries.iter().find(|e| e.name == name && packs.is_archive(e)).with_context(|| format!("packs.rpf has no {n}.rpf"))?;
    packs.nested(exe, e, &format!("{n}.rpf"))
}

/// The archives of the head setups and of their graphs, opened once a process.
type Archives = Option<Arc<(Archive, Archive)>>;
static ARCHIVES: Mutex<Option<Archives>> = Mutex::new(None);

fn archives(exe: &Exe, game: &Path) -> Archives {
    let mut a = ARCHIVES.lock().unwrap();
    a.get_or_insert_with(|| {
        let open = || Ok::<_, anyhow::Error>(Arc::new((packed(exe, game, "face_engine/face_engine")?, packed(exe, game, "face_engine/facial_compute_graphs")?)));
        open().map_err(|err| eprintln!("faces: {err:#}")).ok()
    }).clone()
}

/// The graphs a head setup, given as XML, names in `field` by the hash of their name.
fn graphs(x: &str, field: &str) -> Result<Vec<u32>> {
    let (open, close) = (format!("<{field}>"), format!("</{field}>"));
    x.split(&open).skip(1).map(|s| {
        let v = s.split(&close).next().unwrap_or_default().trim();
        let v = v.trim_start_matches("hash_").trim_start_matches('_').trim_start_matches("0x");
        u32::from_str_radix(v, 16).with_context(|| format!("the graph {v}"))
    }).collect()
}

/// The expressions of a head.
struct Expressions {
    /// The shape of each, an offset for each point.
    shapes: Vec<Vec<[f32; 3]>>,
    /// The hash of the name of the graph that gives their weights, when the setup names one.
    weights: Option<u32>,
}

/// The expressions of the head `stem`; `None` when the game has no setup for it.
fn shapes(exe: &Exe, game: &Path, stem: &str, high: bool) -> Result<Option<Expressions>> {
    let a = archives(exe, game).context("the archives of the faces do not open")?;
    let (setups, all) = &*a;
    let name = hash::name64(stem);
    let Some(e) = setups.entries.iter().find(|e| e.name == name && e.ty == Some(93)) else { return Ok(None) };
    let setup = crate::convert::psin_xml(&setups.read(exe, e)?, &Dict(&|_| None))?;
    let named = graphs(&setup, GRAPH)?;
    let weights = graphs(&setup, EXPRESSIONS)?.get(!high as usize).copied();
    let want = *named.get(!high as usize).context("the head's setup names no graph for this level")?;
    let read = |t: u8| {
        let e = all.entries.iter().find(|e| e.hash32 == Some(want) && e.ty == Some(t)).with_context(|| format!("no graph 0x{want:08X} of type {t}"))?;
        Ok::<_, anyhow::Error>((all.read(exe, e)?, e.virt as usize))
    };
    let (g, (k, virt)) = (crate::graph::read(&read(95)?.0)?, read(114)?);
    let (_, k) = crate::graph::constants(&k, virt)?;
    Ok(Some(Expressions { shapes: crate::graph::shapes(&g, k)?, weights }))
}

/// What turns the face tracks of a clip into the weights of a head's expressions.
pub struct Rig {
    graph: crate::graph::Graph,
    constants: Vec<u8>,
    /// The hash of the name of each track it takes, and the inputs its values go to.
    tracks: Vec<(u32, Vec<u16>)>,
}

impl Rig {
    /// `scheme` is the virtual block of the compute scheme of the same name as the graph.
    pub fn new(graph: crate::graph::Graph, constants: Vec<u8>, scheme: &[u8]) -> Result<Rig> {
        let tracks: Vec<_> = crate::graph::scheme_tracks(scheme)?.into_iter().filter(|t| t.1 == TRACK).map(|t| (t.0, t.2)).collect();
        ensure!(tracks.iter().flat_map(|t| &t.1).all(|&v| (v as usize) < graph.inputs()), "its scheme has more values than the graph takes");
        // no frame yet: only whether the program fits the graph, before a frame gets as many numbers as the graph says it takes
        crate::graph::weights(&graph, &constants, &[])?;
        Ok(Rig { graph, constants, tracks })
    }

    /// Whether a clip's track goes into it.
    pub fn takes(&self, track: &(u32, u32, u32)) -> bool {
        track.1 == TRACK && self.tracks.iter().any(|t| t.0 == track.0)
    }

    /// The weight of each expression in each frame. `values` gives a track's values in a frame by the hash of its name. A track the clip does not have is 0,
    /// as in the game, and so are the parameters that the game's own code sets.
    pub fn weights(&self, frames: usize, values: &dyn Fn(usize, u32) -> Option<[f32; 4]>) -> Result<Vec<Vec<f32>>> {
        let inputs: Vec<Vec<f32>> = (0..frames).map(|f| {
            let mut v = vec![0f32; self.graph.inputs()];
            for (name, to) in &self.tracks {
                if let Some(x) = values(f, *name) {
                    to.iter().zip(x).filter(|(_, x)| x.is_finite()).for_each(|(&i, x)| v[i as usize] = x);
                }
            }
            v
        }).collect();
        crate::graph::weights(&self.graph, &self.constants, &inputs)
    }
}

/// The rig whose graph has the name hash `name`.
pub fn rig(exe: &Exe, game: &Path, name: u32) -> Result<Rig> {
    let (graphs, schemes) = (packed(exe, game, "compute_graphs/compute_graphs")?, packed(exe, game, "compute_graphs/compute_schemes")?);
    let read = |a: &Archive, t: u8| {
        let e = a.entries.iter().find(|e| e.hash32 == Some(name) && e.ty == Some(t)).with_context(|| format!("no entry 0x{name:08X} of type {t} for the weights"))?;
        Ok::<_, anyhow::Error>((a.read(exe, e)?, e.virt as usize))
    };
    let (g, (k, virt), (s, scheme)) = (crate::graph::read(&read(&graphs, 95)?.0)?, read(&graphs, 114)?, read(&schemes, 99)?);
    let k = crate::graph::constants(&k, virt)?.1.to_vec();
    Rig::new(g, k, s.get(..scheme).context("shorter than its virtual block")?)
}

/// The meshes of a glTF that `add_to_glb` gave expressions, each with the hash of the name of the graph for their weights.
pub fn meshes(j: &Value) -> Vec<(usize, u32)> {
    let hash = |m: &Value| u32::from_str_radix(m["extras"]["vicerpf"]["expressions"].as_str()?.strip_prefix("0x")?, 16).ok();
    j["meshes"].as_array().into_iter().flatten().enumerate().filter_map(|(i, m)| Some((i, hash(m)?))).collect()
}

/// `glb` with the expressions of `heads` added. Clothes and badges have numbers in the same place that mean something
/// else, so only what the game has a head setup for counts as a head. One whose expressions do not read is said on
/// stderr and stays as it is.
pub fn add(exe: &Exe, game: &Path, glb: Vec<u8>, heads: &[Head]) -> Vec<u8> {
    let mut out = glb;
    for h in heads {
        let level = if h.high { "+hi" } else { "" };
        let got = shapes(exe, game, &h.stem, h.high).and_then(|s| s.map(|s| Ok((s.shapes.len(), add_to_glb(&out, h, &s)?))).transpose());
        FOUND.fetch_or(!matches!(got, Ok(None)), Ordering::Relaxed);
        match got {
            Ok(None) => {}
            Ok(Some((n, g))) => {
                eprintln!("{}{level}: {n} expressions added as shape keys", h.stem);
                out = g;
            }
            Err(err) => eprintln!("{}{level}: --face: {err:#}: written without its expressions", h.stem),
        }
    }
    out
}

/// `glb` with `shapes` as the morph targets of the drawable of `head`: every primitive of a mesh gets one for each shape,
/// as glTF wants. Moves shorter than `LEAST` are left out. The mesh says which graph gives their weights, for `--clip`.
fn add_to_glb(glb: &[u8], head: &Head, Expressions { shapes, weights }: &Expressions) -> Result<Vec<u8>> {
    let (mut j, mut bin) = clip::split_glb(glb)?;
    let count = shapes.first().map_or(0, Vec::len);
    let most = head.points.iter().flatten().filter(|&&p| p != NONE).max().copied().unwrap_or(0) as usize;
    ensure!(most <= count, "a vertex takes point {most} of {count}");
    ensure!(!head.points.iter().flatten().any(|&p| p == 0), "a vertex takes point 0");
    let mut meshes = j["meshes"].take();
    let (views, accessors) = (j["bufferViews"].as_array().map_or(0, Vec::len), j["accessors"].as_array().map_or(0, Vec::len));
    let (mut new_views, mut new_accessors) = (Vec::new(), Vec::new());
    let mut put = |bytes: &[u8]| {
        bin.resize(bin.len().next_multiple_of(4), 0);
        new_views.push(json!({ "buffer": 0, "byteOffset": bin.len(), "byteLength": bytes.len() }));
        bin.extend_from_slice(bytes);
        views + new_views.len() - 1
    };
    for mesh in meshes.as_array_mut().into_iter().flatten() {
        let place = |p: &Value| Some((p["extras"]["vicerpf"]["drawable"].as_u64()? as usize, p["extras"]["vicerpf"]["geometry"].as_u64()? as usize));
        let prims = mesh["primitives"].as_array_mut().context("a mesh without primitives")?;
        let moved = |p: &Value| place(p).filter(|p| p.0 == head.drawable).and_then(|p| head.points.get(p.1)).filter(|p| !p.is_empty());
        if !prims.iter().any(|p| moved(p).is_some()) {
            continue;
        }
        for p in prims.iter_mut() {
            let n = p["attributes"]["POSITION"].as_u64().and_then(|a| j["accessors"][a as usize]["count"].as_u64()).context("a primitive without positions")? as usize;
            let points = moved(p).map_or(&[][..], |p| p);
            ensure!(points.is_empty() || points.len() == n, "{} points for {n} vertices", points.len());
            // one accessor without a move serves every shape that does not reach the primitive
            let mut still = None;
            let targets: Vec<Value> = shapes.iter().map(|s| {
                let moves: Vec<(u32, [f32; 3])> = points.iter().enumerate().filter(|(_, p)| **p != NONE).map(|(i, &p)| (i as u32, s[p as usize - 1]))
                    .filter(|(_, v)| v.iter().map(|x| x * x).sum::<f32>() >= LEAST * LEAST)
                    // z up to y up, as the positions
                    .map(|(i, v)| (i, [v[0], v[2], 0.0 - v[1]])).collect();
                if moves.is_empty() {
                    return json!({ "POSITION": *still.get_or_insert_with(|| {
                        new_accessors.push(json!({ "componentType": 5126, "count": n, "type": "VEC3", "min": [0.0, 0.0, 0.0], "max": [0.0, 0.0, 0.0] }));
                        accessors + new_accessors.len() - 1
                    }) });
                }
                // the vertices left out count too, as zeros
                let start = if moves.len() < n { [0f32; 3] } else { moves[0].1 };
                let (lo, hi) = moves.iter().fold((start, start), |(lo, hi), (_, v)| (std::array::from_fn(|k| lo[k].min(v[k])), std::array::from_fn(|k| hi[k].max(v[k]))));
                let short = n <= 1 << 16;
                let at: Vec<u8> = moves.iter().flat_map(|(i, _)| i.to_le_bytes().into_iter().take(if short { 2 } else { 4 })).collect();
                let (at, by) = (put(&at), put(&moves.iter().flat_map(|(_, v)| v).flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>()));
                new_accessors.push(json!({ "componentType": 5126, "count": n, "type": "VEC3", "min": lo, "max": hi, "sparse": { "count": moves.len(),
                    "indices": { "bufferView": at, "componentType": if short { 5123 } else { 5125 } }, "values": { "bufferView": by } } }));
                json!({ "POSITION": accessors + new_accessors.len() - 1 })
            }).collect();
            p["targets"] = targets.into();
        }
        mesh["weights"] = vec![0.0; shapes.len()].into();
        if let Some(w) = weights {
            mesh["extras"]["vicerpf"]["expressions"] = format!("0x{w:08X}").into();
        }
        mesh["extras"]["targetNames"] = (0..shapes.len()).map(|i| format!("expression {i}")).collect::<Vec<_>>().into();
    }
    j["meshes"] = meshes;
    for (key, new) in [("bufferViews", new_views), ("accessors", new_accessors)] {
        j[key].as_array_mut().with_context(|| format!("a glTF without {key}"))?.extend(new);
    }
    clip::whole_glb(j, bin)
}

#[cfg(test)]
pub(crate) mod tests {
    use rayon::prelude::*;
    use vicerpf_core::rpf::Entry;
    use super::*;

    const X: [f32; 3] = [0.01, 0.0, 0.0];
    const UP: [f32; 3] = [0.0, 0.0, 0.02];
    const O: [f32; 3] = [0.0; 3];

    /// A rig of the two tracks `smile` and `blink`, a and b of `graph::tests::program`, which gives seven weights.
    pub(crate) fn rig() -> Rig {
        use crate::graph::tests::{expressions, made_up_scheme, program};
        let mut r = Rig::new(crate::graph::read(&expressions(24, 7)).unwrap(), program(), &made_up_scheme()).unwrap();
        // the scheme's one track fills both
        assert_eq!(r.tracks, [(hash::joaat("smile"), vec![0, 1])]);
        r.tracks = vec![(hash::joaat("smile"), vec![0]), (hash::joaat("blink"), vec![1])];
        r
    }

    #[test]
    fn a_rig_takes_the_tracks_of_a_face() {
        use crate::graph::tests::{expressions, made_up_scheme, program};
        let (smile, blink) = (hash::joaat("smile"), hash::joaat("blink"));
        let r = rig();
        assert!(r.takes(&(smile, TRACK, 4)) && !r.takes(&(smile, clip::ROTATION, 0)) && !r.takes(&(7, TRACK, 4)));
        // 5 is a / 2 and 3 is -b. What the clip does not have, and a value no channel sets, is 0
        let w = r.weights(2, &|f, t| (t == smile).then_some([[0.5, f32::NAN][f], 9.0, 9.0, 9.0])).unwrap();
        assert_eq!((w[0][5], w[0][3], w[1][5]), (0.25, 0.0, 0.0));
        let w = r.weights(1, &|_, t| (t == blink).then_some([-0.5, 9.0, 9.0, 9.0])).unwrap();
        assert_eq!((w[0][5], w[0][3]), (0.0, 0.5));
        // a track of two values fills two inputs
        let new = |s: &[u8]| Rig::new(crate::graph::read(&expressions(24, 7)).unwrap(), program(), s);
        let both = new(&made_up_scheme()).unwrap().weights(1, &|_, _| Some([0.5, -0.5, 9.0, 9.0])).unwrap();
        assert_eq!((both[0][5], both[0][3]), (0.25, 0.5));
        // a track of another kind, such as a bone's, is no part of a face
        let mut s = made_up_scheme();
        let at = s.windows(4).position(|w| w == TRACK.to_le_bytes()).unwrap();
        s[at] ^= 1;
        assert!(new(&s).unwrap().tracks.is_empty());
        // a value the graph does not have
        let mut s = made_up_scheme();
        let at = s[0x1B8..].windows(4).position(|w| w == [0, 0, 1, 0]).unwrap() + 0x1B8;
        s[at] = 2;
        assert!(format!("{:#}", new(&s).err().unwrap()).contains("more values than the graph takes"));
        // a graph that says it takes 2 GB of them, which its program does not
        let mut g = expressions(24, 7);
        let at = g.windows(4).position(|w| w == 4u32.to_le_bytes()).unwrap();
        g[at..at + 4].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        let e = Rig::new(crate::graph::read(&g).unwrap(), program(), &made_up_scheme()).err().unwrap();
        assert!(format!("{e:#}").contains("takes 2 values and the graph 1073741824"), "{e:#}");
    }

    /// A mesh of two primitives and one of another drawable, three vertices each.
    fn glb() -> Vec<u8> {
        let p = |d: usize, g: usize| json!({ "attributes": { "POSITION": 0 }, "extras": { "vicerpf": { "drawable": d, "geometry": g } } });
        let j = json!({ "asset": { "version": "2.0" }, "buffers": [{ "byteLength": 36 }], "bufferViews": [{ "buffer": 0, "byteOffset": 0, "byteLength": 36 }],
            "accessors": [{ "bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3" }],
            "meshes": [{ "name": "a", "primitives": [p(1, 0), p(1, 1)] }, { "name": "b", "primitives": [p(0, 0)] }] });
        clip::whole_glb(j, vec![0; 36]).unwrap()
    }

    fn head(points: Vec<u16>) -> Head {
        Head { drawable: 1, stem: "a".into(), high: true, points: vec![points, Vec::new()] }
    }

    #[test]
    fn an_expression_is_a_shape_key_of_every_primitive_of_the_head() {
        // the first shape moves point 1 along x and point 2 up, the second only point 2, the third nothing
        let shapes = vec![vec![X, UP], vec![O, X], vec![O, [1e-6, 0.0, 0.0]]];
        let glb = add_to_glb(&glb(), &head(vec![2, NONE, 1]), &Expressions { shapes, weights: Some(0xAB) }).unwrap();
        let (j, bin) = clip::split_glb(&glb).unwrap();
        assert_eq!(meshes(&j), [(0, 0xAB)]);
        let (mesh, other) = (&j["meshes"][0], &j["meshes"][1]);
        assert_eq!(mesh["extras"]["targetNames"], json!(["expression 0", "expression 1", "expression 2"]));
        assert_eq!(mesh["weights"], json!([0.0, 0.0, 0.0]));
        assert!(other["weights"].is_null() && other["primitives"][0]["targets"].is_null());
        let accessor = |p: usize, t: usize| &j["accessors"][mesh["primitives"][p]["targets"][t]["POSITION"].as_u64().unwrap() as usize];
        let bytes = |v: &Value| {
            let v = &j["bufferViews"][v["bufferView"].as_u64().unwrap() as usize];
            let (at, n) = (v["byteOffset"].as_u64().unwrap() as usize, v["byteLength"].as_u64().unwrap() as usize);
            assert_eq!(at % 4, 0);
            &bin[at..at + n]
        };
        let a = accessor(0, 0);
        assert_eq!((&a["count"], &a["sparse"]["count"]), (&json!(3), &json!(2)));
        assert_eq!(bytes(&a["sparse"]["indices"]), [0, 0, 2, 0]);
        // up is z in the game and y in a glTF
        let want: Vec<u8> = [0.0f32, 0.02, 0.0, 0.01, 0.0, 0.0].iter().flat_map(|x| x.to_le_bytes()).collect();
        assert_eq!(bytes(&a["sparse"]["values"]), want);
        assert_eq!((a["min"].clone(), a["max"].clone()), (json!([0f32, 0f32, 0f32]), json!([0.01f32, 0.02f32, 0f32])));
        assert_eq!(accessor(0, 1)["sparse"]["count"], 1);
        // a shape that reaches nothing, and the primitive without points
        for (p, t) in [(0, 2), (1, 0), (1, 2)] {
            assert!(accessor(p, t)["sparse"].is_null() && accessor(p, t)["bufferView"].is_null() && accessor(p, t)["count"] == 3);
        }
        assert_eq!(j["buffers"][0]["byteLength"], bin.len());
    }

    #[test]
    fn a_head_that_does_not_fit_its_graph_is_refused() {
        let err = |points| format!("{:#}", add_to_glb(&glb(), &head(points), &Expressions { shapes: vec![vec![X, UP]], weights: None }).unwrap_err());
        assert!(err(vec![1, 2, 3]).contains("takes point 3 of 2"));
        assert!(err(vec![1, 0, 2]).contains("takes point 0"));
        assert!(err(vec![1, 2]).contains("2 points for 3 vertices"));
    }

    #[test]
    fn a_setup_names_a_graph_for_each_level() {
        let x = |v: &str| format!("<{GRAPH}>{v}</{GRAPH}>");
        assert_eq!(graphs(&format!("<a>{}<b>{}</b></a>", x("hash_C240E14E"), x("0x0000001F")), GRAPH).unwrap(), [0xC240_E14E, 0x1F]);
        assert!(graphs(&x("0x0000001F"), EXPRESSIONS).unwrap().is_empty());
        assert!(graphs(&x("what"), GRAPH).is_err());
    }

    /// Vertices with 16 bytes in stream 20 say their point; with less, or with no point at all, there is no head.
    #[test]
    fn the_points_come_from_vertex_stream_20() {
        let (mut d, virt) = crate::modeledit::tests::fixture();
        let ds = model::drawables(&d, virt).unwrap();
        assert!(heads("a/b+hi.zdd", &d, virt, &ds).unwrap().is_empty());
        let r = model::R { d: &d, virt };
        let g = model::locate(&d, virt).unwrap()[0].1[0].1;
        let vb = r.v(g + 8).unwrap();
        let (data, decl) = (r.p(vb + 0x18).unwrap(), r.v(vb + 0x40).unwrap());
        let (n, at) = (ds[0].geometries[0].positions.len(), d.len());
        d[decl + 0xD0 + 20] = 16;
        d[decl + 80..decl + 84].copy_from_slice(&((at - data) as u32).to_le_bytes());
        d.resize(at + 16 * n, 0xFF);
        assert!(heads("a/b.zdd", &d, virt, &ds).unwrap().is_empty());
        d[at + 18..at + 20].copy_from_slice(&7u16.to_le_bytes());
        let h = heads("a/b+hi.zdd", &d, virt, &ds).unwrap();
        assert_eq!((h.len(), h[0].drawable, h[0].stem.as_str(), h[0].high), (1, 0, "b", true));
        assert_eq!((h[0].points[0].len(), h[0].points[0][0], h[0].points[0][1]), (n, NONE, 7));
        d.truncate(at + 16 * n - 13);
        assert!(heads("a/b.zdd", &d, virt, &ds).is_err());
    }

    /// With VICERPF_GAME_DIR: every head with a setup gets its expressions, nothing in them moves further than a face
    /// can, and the model packed back from its glb with the shape keys is the entry, byte for byte.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn every_head_gets_its_expressions() {
        use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
        let found = Mutex::new(std::collections::BTreeMap::<String, Vec<bool>>::new());
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        // a setup is found by the head's name
        ctx.names = vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap();
        let (ctx, ext) = (&ctx, ctx.exe.platform.ext("dd"));
        let archives = ctx.archives(&dir).unwrap();
        let (levels, others, most) = (AtomicUsize::new(0), AtomicUsize::new(0), Mutex::new(0f32));
        let check = |a: &Archive, e: &Entry, name: &str| -> Result<()> {
            let (d, virt) = (a.read(&ctx.exe, e)?, e.virt as usize);
            let ds = model::drawables(&d, virt)?;
            for h in heads(name, &d, virt, &ds)? {
                let Some(s) = shapes(&ctx.exe, &dir, &h.stem, h.high)? else {
                    others.fetch_add(1, Relaxed);
                    continue;
                };
                let far = s.shapes.iter().flatten().map(|v| v.iter().map(|x| x * x).sum::<f32>().sqrt()).fold(0f32, f32::max);
                ensure!(far > 0.01 && far < 0.2, "an expression moves a point {far} m");
                let rig = super::rig(&ctx.exe, &dir, s.weights.context("no graph for its weights")?)?;
                ensure!(rig.weights(1, &|_, _| None)?[0].len() == s.shapes.len(), "its graph gives another number of weights");
                let glb = add_to_glb(&model::glb("head", &ds, &mut |_| None)?, &h, &s)?;
                ensure!(crate::modeledit::apply(&d, virt, &glb)? == d, "it does not come back the same");
                levels.fetch_add(1, Relaxed);
                found.lock().unwrap().entry(h.stem.clone()).or_default().push(h.high);
                let mut m = most.lock().unwrap();
                *m = m.max(far);
            }
            Ok(())
        };
        let all: Vec<_> = archives.iter().filter(|a| a.label.contains("models/metapeds")).flat_map(|a| a.entries.iter().map(move |e| (a, e, ctx.name(e)))).filter(|(.., n)| n.ends_with(&ext)).collect();
        let bad: Vec<String> = all.par_iter().filter_map(|(a, e, name)| check(a, e, name).err().map(|err| format!("{}/{name}: {err:#}", a.label))).collect();
        let (levels, others) = (levels.into_inner(), others.into_inner());
        println!("{} models of peds, {levels} levels of heads with their expressions, the furthest move {} m, {} failed: {bad:.2000?}", all.len(), most.into_inner().unwrap(), bad.len());
        println!("{others} other models have numbers there");
        let found = found.into_inner().unwrap();
        println!("{} heads, those without both levels: {:?}", found.len(), found.iter().filter(|(_, l)| l.len() != 2 || l[0] == l[1]).collect::<Vec<_>>());
        assert!(levels > 0 && bad.is_empty());
    }

    /// With VICERPF_GAME_DIR: every animation of anim.rpf that moves a person's face gives the player heads weights, most of
    /// them 0, and a face that nothing moves is the head as it is.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn every_face_clip_gives_weights() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let rigs: Vec<Rig> = ["a_rig_22_expressions", "a_rig_19_expressions"].iter().map(|n| super::rig(&ctx.exe, &dir, hash::joaat(n)).unwrap()).collect();
        for r in &rigs {
            let still = r.weights(1, &|_, _| None).unwrap();
            assert!(still[0].iter().all(|&w| w == 0.0), "a face that nothing moves has a weight");
        }
        let archives = ctx.archives(&dir).unwrap();
        let all: Vec<_> = archives.iter().filter(|a| a.label.starts_with("anim.rpf")).flat_map(|a| a.entries.iter().map(move |e| (a, e))).filter(|(_, e)| ctx.name(e).ends_with(&ctx.exe.platform.ext("cd"))).collect();
        let done: Vec<Result<(usize, usize, f64)>> = all.par_iter().map(|(a, e)| {
            let anims = clip::animations(&a.read(&ctx.exe, e)?)?;
            let (mut faces, mut frames, mut on) = (0, 0, 0.0);
            for (a, r) in anims.iter().flat_map(|a| rigs.iter().map(move |r| (a, r))) {
                if a.tracks.iter().filter(|t| r.takes(t)).count() < 20 {
                    continue;
                }
                let at = |f: usize, t: u32| a.tracks.iter().position(|x| x.0 == t && x.1 == TRACK).map(|i| std::array::from_fn(|c| a.slots[f][4 * i + c]));
                let w = r.weights(a.frames, &at)?;
                (faces, frames) = (faces + 1, frames + a.frames);
                on += w.iter().map(|w| w.iter().filter(|&&w| w > 0.01).count() as f64 / w.len() as f64).sum::<f64>();
            }
            Ok((faces, frames, on))
        }).collect();
        let bad: Vec<String> = done.iter().zip(&all).filter_map(|(d, (a, e))| d.as_ref().err().map(|err| format!("{}/{}: {err:#}", a.label, ctx.name(e)))).collect();
        let (faces, frames, on) = done.iter().flatten().fold((0, 0, 0.0), |s, d| (s.0 + d.0, s.1 + d.1, s.2 + d.2));
        println!("{} files, {faces} faces, {frames} frames, {:.1}% of the weights over 0.01, {} failed: {bad:.2000?}", all.len(), 100.0 * on / frames as f64, bad.len());
        assert!(faces > 0 && bad.is_empty());
    }
}
