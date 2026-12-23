//! Puts the body of a GTA V Legacy ped (`.ydd`) into a part of a GTA VI ped (`.zdd`), fitted on that ped's bones by
//! src/pedfit.rs and written by src/pedwrite.rs. A `.ydd` is a list of drawables laid out as in a `.ydr`, each known
//! only by the joaat of its name (docs/FORMAT.md, "GTA V models").

use crate::carwrite::{self, Place};
use crate::gta5::u32_at;
use crate::model::{self, Bone, Geometry};
use crate::modpack;
use crate::pedfit::Fit;
use crate::pedwrite::{self, Mesh};
use crate::world::R;
use crate::ydr::{self, Shader};
use crate::yft;
use crate::ytd;
use anyhow::{ensure, Context, Result};
use serde_json::json;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use vicerpf_core::hash::joaat;

/// The version of a `.ydd`, the same as a `.ydr`'s.
const YDD: u32 = ydr::YDR;
/// The most drawables of a file. The fullest ped of the game has some hundreds.
const MOST_DRAWABLES: usize = 4096;
/// The most bones of all its skeletons together.
const MOST_BONES: usize = 64 << 10;
/// The parts a ped is made of, by the names GTA V has for them.
const COMPONENTS: [&str; 12] = ["head", "berd", "hair", "uppr", "lowr", "hand", "feet", "teef", "accs", "task", "decl", "jbib"];

/// One drawable of a ped.
pub(crate) struct Part {
    pub name: String,
    /// Which of `COMPONENTS` it is and its number, None when the name is not one of theirs.
    pub component: Option<(usize, usize)>,
    pub shaders: Vec<Shader>,
    pub geometries: Vec<Geometry>,
    /// Which of the ped's skeletons it follows.
    pub skeleton: usize,
}

pub(crate) struct Ped {
    pub parts: Vec<Part>,
    pub skeletons: Vec<Vec<Bone>>,
}

/// The names a drawable can have, by their joaat.
fn names() -> HashMap<u32, (String, usize, usize)> {
    let mut out = HashMap::new();
    for (c, component) in COMPONENTS.iter().enumerate() {
        for n in 0..1000 {
            for end in ["_u", "_r", "_m", ""] {
                let name = format!("{component}_{n:03}{end}");
                out.entry(joaat(&name)).or_insert((name, c, n));
            }
        }
    }
    out
}

/// The bones of a ped's `.yft`.
fn bones_of(d: &[u8]) -> Result<yft::Skeleton> {
    let (mut data, p) = ytd::blocks(d)?;
    ensure!(u32_at(d, 4)? == yft::YFT, "not a .yft of GTA V Legacy (resource version {})", yft::YFT);
    let virt = data.len();
    data.extend(p);
    let r = R { d: &data, virt };
    yft::skeleton(&r, r.ptr(0x30)?.context("it has no model")?)
}

/// Reads a `.ydd`. The skeleton of a drawable that has none of its own is the one of the ped's `.yft`.
pub(crate) fn read(d: &[u8], yft: Option<&[u8]>) -> Result<Ped> {
    let (mut data, p) = ytd::blocks(d)?;
    ensure!(u32_at(d, 4)? == YDD, "not a .ydd of GTA V Legacy (resource version {YDD})");
    let virt = data.len();
    data.extend(p);
    let r = R { d: &data, virt };
    let count = r.u16(0x38)? as usize;
    ensure!(r.ptr(0x30)?.is_some() && r.u32(0x18)? == 1 && count == r.u16(0x28)? as usize, "it is not a list of models: a .ydd was expected");
    ensure!(count <= MOST_DRAWABLES, "it has {count} models, more than {MOST_DRAWABLES}");
    let (hashes, list) = (r.ptr(0x20)?.context("its names are missing")?, r.ptr(0x30)?.context("its models are missing")?);
    let known = names();
    let (mut out, mut counts, mut bones) = (Ped { parts: Vec::new(), skeletons: Vec::new() }, yft::Read::default(), 0);
    let mut skeletons: Vec<(usize, yft::Skeleton)> = Vec::new();
    let mut outside = yft.map(bones_of).transpose().context("the .yft")?;
    for i in 0..count {
        let hash = r.u32(hashes + 4 * i)?;
        let (name, component) = known.get(&hash).map_or_else(|| (format!("{hash:08x}"), None), |(n, c, k)| (n.clone(), Some((*c, *k))));
        let mut one = || -> Result<Part> {
            let drawable = r.ptr(list + 8 * i)?.context("it is missing")?;
            // 0 is the .ydd itself, so it can stand for the .yft's
            let own = r.ptr(drawable + 0x18)?.unwrap_or(0);
            let skeleton = match skeletons.iter().position(|s| s.0 == own) {
                Some(s) => s,
                None => {
                    let s = if own == 0 { outside.take().context("it has no bones, and no .yft was given: a ped's bones are in the .yft next to it")? } else { yft::skeleton(&r, drawable)? };
                    bones += s.bones.len();
                    ensure!(bones <= MOST_BONES, "its models have more than {MOST_BONES} bones");
                    skeletons.push((own, s));
                    skeletons.len() - 1
                }
            };
            let shaders = yft::group(&r, drawable, &mut counts.names)?.unwrap_or_default();
            let [geometries, ..] = yft::levels(&r, drawable, Some(&skeletons[skeleton].1), shaders.len(), &mut counts)?;
            Ok(Part { name: name.clone(), component, shaders, geometries, skeleton })
        };
        let part = one().with_context(|| format!("model {i} ({name})"))?;
        out.parts.push(part);
    }
    out.skeletons = skeletons.into_iter().map(|s| s.1.bones).collect();
    Ok(out)
}

/// The parts that make up one ped: of each component the lowest number, and what else was in the file.
fn pick(ped: &Ped) -> (Vec<&Part>, Vec<(String, String)>) {
    let mut left = Vec::new();
    let mut best: [Option<&Part>; COMPONENTS.len()] = Default::default();
    let mut others = Vec::new();
    for part in &ped.parts {
        let empty = part.geometries.iter().all(|g| g.indices.is_empty());
        match part.component {
            _ if empty => left.push((part.name.clone(), "it has nothing in its most detailed level".to_string())),
            Some((c, n)) => match best[c] {
                Some(b) if b.component.is_some_and(|b| b.1 <= n) => left.push((part.name.clone(), format!("{} is used", b.name))),
                other => {
                    if let Some(b) = other {
                        left.push((b.name.clone(), format!("{} is used", part.name)));
                    }
                    best[c] = Some(part);
                }
            },
            None => others.push(part),
        }
    }
    let mut out: Vec<&Part> = best.into_iter().flatten().collect();
    if out.is_empty() {
        // no name says what is what, so all of it is the ped
        out = others;
    } else {
        left.extend(others.into_iter().map(|p| (p.name.clone(), "its name is not one of a ped's parts".to_string())));
    }
    (out, left)
}

/// The texture of a shader that has its colours.
fn colours(s: &Shader) -> Option<&str> {
    s.textures.iter().rev().find(|t| t.0 == joaat("DiffuseSampler")).map(|t| t.1.as_str())
}

fn join(to: &mut Mesh, mesh: Mesh) {
    let first = to.shape.vertices.len() as u32;
    to.shape.triangles.extend(mesh.shape.triangles.into_iter().map(|t| t.map(|v| first + v)));
    to.shape.vertices.extend(mesh.shape.vertices);
    to.bones.extend(mesh.bones);
}

/// A finished part.
struct Done {
    file: Vec<u8>,
    /// Where the body is.
    places: Vec<Place>,
    blank: usize,
    vertices: usize,
    triangles: usize,
    bones: usize,
    low: [f64; 3],
    high: [f64; 3],
}

/// A GTA VI file that says how long its first block is, and its two blocks.
fn blocks_of(file: &[u8]) -> Result<(usize, Vec<u8>)> {
    let (virt, d) = modpack::resource_file(file.to_vec());
    Ok((virt.context("it does not say how long its blocks are: write it with `vicerpf cat --loose`, not with `extract`")? as usize, d))
}

/// The donor's part with `mesh` in one geometry of each level, and nothing in the others.
fn fill(donor: &[u8], mesh: &Mesh) -> Result<Done> {
    let (virt, d) = blocks_of(donor)?;
    let d = &d[..];
    let places = pedwrite::places(d, virt)?;
    ensure!(!mesh.shape.triangles.is_empty(), "nothing of the ped is left to write");
    let middle = mesh.shape.vertices[0].position;
    let bone = mesh.bones[0].first().context("a vertex follows no bone")?.0;
    let (mut parts, mut to, mut levels) = (Vec::new(), Vec::new(), BTreeSet::new());
    for p in places {
        if levels.insert(p.level) {
            to.push(p);
            parts.push((p, mesh.clone()));
        } else {
            parts.push((p, pedwrite::blank(bone, middle)));
        }
    }
    let (blocks, virt) = pedwrite::write(d, virt, &parts)?;
    // what the game would read has to be what was meant
    let read = model::drawables(&blocks, virt).context("it does not read back")?;
    let first = read.first().and_then(|d| d.geometries.first()).context("it does not read back: no geometry")?;
    ensure!(first.positions.len() == mesh.shape.vertices.len() && first.indices.len() == 3 * mesh.shape.triangles.len(), "it reads back with {} vertices and {} triangles, and {} and {} were written", first.positions.len(), first.indices.len() / 3, mesh.shape.vertices.len(), mesh.shape.triangles.len());
    let (low, high) = carwrite::bounds(mesh.shape.vertices.iter().map(|v| v.position));
    let far = first.positions.iter().zip(&mesh.shape.vertices).map(|(a, b)| (0..3).map(|i| (a[i] as f64 - b.position[i]).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
    ensure!(far < 0.001, "it reads back with a vertex {far:.4} m from where it was put");
    let bones: BTreeSet<u32> = mesh.bones.iter().flatten().map(|b| b.0).collect();
    Ok(Done { file: carwrite::to_sized(&blocks, virt), places: to, blank: parts.len() - levels.len(), vertices: mesh.shape.vertices.len(), triangles: mesh.shape.triangles.len(), bones: bones.len(), low, high })
}

/// A part with nothing in it, for what the donor ped wears besides the part the body went to.
fn empty(part: &[u8]) -> Result<Vec<u8>> {
    let (virt, d) = blocks_of(part)?;
    let d = &d[..];
    let blanks: Vec<(Place, Mesh)> = pedwrite::places(d, virt)?.into_iter().map(|p| (p, pedwrite::blank(0, [0.0; 3]))).collect();
    let (blocks, virt) = pedwrite::write(d, virt, &blanks)?;
    Ok(carwrite::to_sized(&blocks, virt))
}

/// The bones of a GTA VI skeleton file (`.zft`).
fn theirs(file: &[u8]) -> Result<Vec<Bone>> {
    // the bones are all in the first block, so a file that does not say where that ends will do
    let (virt, d) = modpack::resource_file(file.to_vec());
    let bones = model::drawables(&d, virt.map_or(d.len(), |v| v as usize))?.into_iter().map(|d| d.bones).find(|b| !b.is_empty());
    bones.context("it has no bones")
}

/// `vicerpf gta5 ped`: writes the part, and says which textures it needs and what was left out.
pub fn print(ydd: &Path, yft: Option<&Path>, donor: &Path, skeleton: &Path, emptied: &[PathBuf], out: &Path, json: bool) -> Result<()> {
    let load = |p: &Path| std::fs::read(p).with_context(|| p.display().to_string());
    ensure!(!out.exists(), "{} is there already: give another file", out.display());
    let near = ydd.with_extension("yft");
    let yft = yft.map(Path::to_path_buf).or_else(|| near.exists().then_some(near)).map(|p| load(&p)).transpose()?;
    let ped = read(&load(ydd)?, yft.as_deref()).with_context(|| ydd.display().to_string())?;
    let to = theirs(&load(skeleton)?).with_context(|| skeleton.display().to_string())?;
    let (parts, left) = pick(&ped);
    let mut mesh = Mesh::default();
    let mut textures = Vec::new();
    let mut fits: HashMap<usize, Fit> = HashMap::new();
    for part in &parts {
        if let std::collections::hash_map::Entry::Vacant(e) = fits.entry(part.skeleton) {
            e.insert(Fit::new(&ped.skeletons[part.skeleton], &to).with_context(|| part.name.clone())?);
        }
        let geometries: Vec<&Geometry> = part.geometries.iter().collect();
        join(&mut mesh, fits[&part.skeleton].mesh(&geometries).with_context(|| part.name.clone())?);
        let used: BTreeSet<usize> = geometries.iter().map(|g| g.shader).collect();
        textures.extend(used.into_iter().filter_map(|s| colours(&part.shaders[s])).map(|t| (part.name.clone(), t.to_string())));
    }
    let done = fill(&load(donor)?, &mesh).with_context(|| donor.display().to_string())?;
    let pictures: BTreeSet<&str> = textures.iter().map(|t| t.1.as_str()).collect();
    let mixed = (pictures.len() > 1).then(|| format!("its parts have {} different textures, and all of it goes in one place that takes one", pictures.len()));
    let others: Vec<(PathBuf, Vec<u8>)> = emptied
        .iter()
        .map(|p| Ok((out.with_file_name(p.file_name().context("a part to empty needs a file name")?), empty(&load(p)?).with_context(|| p.display().to_string())?)))
        .collect::<Result<_>>()?;
    let mut files = vec![(out, done.file.clone())];
    files.extend(others.iter().map(|(p, d)| (p.as_path(), d.clone())));
    ydr::write_new(&files)?;
    if json {
        let value = json!({
            "path": out.display().to_string(),
            "bytes": done.file.len(),
            "parts": parts.iter().map(|p| &p.name).collect::<Vec<_>>(),
            "geometries": done.places.iter().map(|p| format!("{}-{}-{}", p.level, p.model, p.geometry)).collect::<Vec<_>>(),
            "blank": done.blank,
            "emptied": others.iter().map(|(p, _)| p.display().to_string()).collect::<Vec<_>>(),
            "vertices": done.vertices,
            "triangles": done.triangles,
            "bones": done.bones,
            "low": done.low,
            "high": done.high,
            "textures": textures.iter().map(|(p, t)| json!({"part": p, "texture": t})).collect::<Vec<_>>(),
            "will_look_wrong": mixed,
            "left_out": left.iter().map(|(n, w)| json!({"name": n, "why": w})).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    println!("{}  {} bytes", out.display(), done.file.len());
    println!("  {}: {} vertices, {} triangles, {} bones, {:.2} m tall", parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "), done.vertices, done.triangles, done.bones, done.high[2] - done.low[2]);
    textures.iter().for_each(|(p, t)| println!("  texture of {p}: {t}"));
    others.iter().for_each(|(p, _)| println!("  emptied: {}", p.display()));
    mixed.iter().for_each(|l| println!("will look wrong: {l}"));
    left.iter().for_each(|(n, w)| println!("left out: {n}: {w}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pedfit::tests::{bones, person};
    use crate::pedwrite::tests::{part, VIRT};
    use crate::ydr::tests::{add, floats, ptr, put};
    use crate::yft::tests::{level_of, shaders, triangle};

    /// Gives `drawable` the bones of the person of `pedfit`, each straight at its place.
    fn skeleton(v: &mut Vec<u8>, drawable: usize) {
        let person = person(false, 1.0, 0.3, 0.0);
        let mut all = Vec::new();
        for (i, (name, at)) in person.iter().enumerate() {
            let name = add(v, format!("{name}\0").as_bytes());
            let mut b = [0; 0x50];
            put(&mut b, 0, &floats(&[0.0, 0.0, 0.0, 1.0]));
            put(&mut b, 0x10, &floats(&at.map(|c| c as f32)));
            put(&mut b, 0x20, &floats(&[1.0; 3]));
            put(&mut b, 0x32, &(-1i16).to_le_bytes());
            put(&mut b, 0x38, &ptr(name));
            put(&mut b, 0x44, &(i as u16).to_le_bytes());
            all.extend(b);
        }
        let all = add(v, &all);
        let s = add(v, &[0; 0x60]);
        put(v, s + 0x20, &ptr(all));
        put(v, s + 0x5E, &(person.len() as u16).to_le_bytes());
        put(v, drawable + 0x18, &ptr(s));
    }

    /// A `.ydd` made here: a model of one triangle for each name, a quarter of it on the root and the rest on the head.
    /// The names with a `*` have the bones too.
    fn made(names: &[&str]) -> Vec<u8> {
        let mut v = vec![0u8; 0x60];
        let head = person(false, 1.0, 0.3, 0.0).iter().position(|b| b.0 == "SKEL_Head").unwrap() as u16;
        let drawables: Vec<usize> = names.iter().map(|name| {
            let d = add(&mut v, &[0; 0xB0]);
            put(&mut v, d + 0x70, &floats(&[60.0, 120.0, 250.0, 9998.0]));
            shaders(&mut v, d, &[&format!("{}_skin", name.trim_end_matches('*'))]);
            if name.ends_with('*') {
                skeleton(&mut v, d);
            }
            let g = triangle(&mut v, Some(([[192, 63, 0, 0], [1, 0, 0, 0]], &[0, head])));
            level_of(&mut v, d, 0, &[(g, 0, 0x100)]);
            d
        }).collect();
        let list = add(&mut v, &drawables.iter().flat_map(|&d| ptr(d)).collect::<Vec<u8>>());
        let hashes = add(&mut v, &names.iter().flat_map(|n| joaat(n.trim_end_matches('*')).to_le_bytes()).collect::<Vec<u8>>());
        put(&mut v, 0x18, &1u32.to_le_bytes());
        put(&mut v, 0x20, &ptr(hashes));
        put(&mut v, 0x30, &ptr(list));
        for o in [0x28, 0x38] {
            put(&mut v, o, &(names.len() as u16).to_le_bytes());
        }
        v
    }

    fn file(names: &[&str]) -> Vec<u8> {
        ytd::resource(YDD, made(names), Vec::new())
    }

    #[test]
    fn the_first_of_each_part_is_taken() {
        let ped = read(&file(&["uppr_001_u*", "head_000_r*", "uppr_000_u*", "a hat*"]), None).unwrap();
        assert_eq!((ped.parts.len(), ped.skeletons.len()), (4, 4));
        let (parts, left) = pick(&ped);
        assert_eq!(parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["head_000_r", "uppr_000_u"]);
        assert_eq!(left.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(), ["uppr_000_u is used", "its name is not one of a ped's parts"]);
        assert_eq!(colours(&parts[1].shaders[0]), Some("uppr_000_u_skin"));
        // with no name that says what is what, all of it is the ped
        let ped = read(&file(&["body*", "a hat*"]), None).unwrap();
        assert_eq!((pick(&ped).0.len(), pick(&ped).1.len()), (2, 0));
    }

    #[test]
    fn the_bones_come_from_the_yft_when_the_ydd_has_none() {
        let mut v = vec![0u8; 0x130];
        let d = add(&mut v, &[0; 0xB0]);
        put(&mut v, 0x30, &ptr(d));
        skeleton(&mut v, d);
        let yft = ytd::resource(yft::YFT, v, Vec::new());
        let ped = read(&file(&["head_000_r", "uppr_000_u"]), Some(&yft)).unwrap();
        assert_eq!((ped.skeletons.len(), ped.parts[0].skeleton, ped.parts[1].skeleton), (1, 0, 0));
        let error = |r: Result<Ped>| format!("{:#}", r.err().unwrap());
        assert!(error(read(&file(&["head_000_r"]), None)).starts_with("model 0 (head_000_r): it has no bones, and no .yft was given"));
        assert!(error(read(&yft, None)).starts_with("not a .ydd of GTA V Legacy"));
        assert!(error(read(&file(&["head_000_r"]), Some(&file(&["head_000_r*"])))).starts_with("the .yft: not a .yft of GTA V Legacy"));
        let mut v = made(&["head_000_r*"]);
        put(&mut v, 0x28, &2u16.to_le_bytes());
        assert!(error(read(&ytd::resource(YDD, v, Vec::new()), None)).contains("it is not a list of models"));
        let mut v = made(&["head_000_r*"]);
        put(&mut v, 0x30, &ptr(0x7FFF_0000));
        assert!(read(&ytd::resource(YDD, v, Vec::new()), None).is_err());
    }

    #[test]
    fn the_body_is_in_every_level_and_nothing_else_is() {
        let ped = read(&file(&["head_000_r*", "uppr_000_u*"]), None).unwrap();
        let fit = Fit::new(&ped.skeletons[0], &bones(&person(true, 1.1, 0.25, 0.9))).unwrap();
        let mut mesh = Mesh::default();
        for p in &ped.parts {
            join(&mut mesh, fit.mesh(&p.geometries.iter().collect::<Vec<_>>()).unwrap());
        }
        assert_eq!(mesh.shape.triangles, [[0, 1, 2], [3, 4, 5]]);
        assert!(mesh.bones.iter().all(|b| b[0].0 == joaat("SKEL_Head") && b[1].0 == joaat("SKEL_ROOT") && (b[0].1 / b[1].1 - 192.0 / 63.0).abs() < 1e-6));
        let donor = carwrite::to_sized(&part(), VIRT);
        let done = fill(&donor, &mesh).unwrap();
        assert_eq!((done.vertices, done.triangles, done.bones, done.blank, done.places.len()), (6, 2, 2, 1, 2));
        let (virt, d) = blocks_of(&done.file).unwrap();
        let counts = |d: &[u8], virt| model::drawables(d, virt).unwrap().iter().flat_map(|d| &d.geometries).map(|g| g.indices.len() / 3).collect::<Vec<_>>();
        assert_eq!(counts(&d, virt)[0], 2);
        let (virt, d) = blocks_of(&empty(&donor).unwrap()).unwrap();
        let read = model::drawables(&d, virt).unwrap();
        assert!(read.iter().flat_map(|d| &d.geometries).all(|g| g.positions.iter().all(|p| *p == g.positions[0])));
        assert!(format!("{:#}", fill(&part(), &mesh).err().unwrap()).contains("vicerpf cat --loose"));
        assert!(format!("{:#}", fill(&donor, &Mesh::default()).err().unwrap()).contains("nothing of the ped is left"));
    }
}
