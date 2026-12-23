//! Puts the body of a GTA V Legacy ped (`.ydd`) into a part of a GTA VI ped (`.zdd`), fitted on that ped's bones by
//! src/pedfit.rs and written by src/pedwrite.rs. A `.ydd` is a list of drawables laid out as in a `.ydr`, each known
//! only by the joaat of its name (docs/FORMAT.md, "GTA V models").

use crate::carwrite::{self, Place};
use crate::gta5::u32_at;
use crate::model::{self, Bone, Geometry};
use crate::modpack;
use crate::pedfit::Fit;
use crate::pedpicture;
use crate::pedwrite::{self, Mesh};
use crate::texture::{self, Image, Px};
use crate::world::R;
use crate::ydr::{self, Shader};
use crate::yft;
use crate::ytd;
use anyhow::{bail, ensure, Context, Result};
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

const EMPTY: &str = "it has nothing in its most detailed level";

/// The parts that make up one ped: of each component the one in `wear`, else the lowest number, and what else was in the
/// file. A ped that wears nothing of a component has a square inside its body there, which is left out too.
fn pick<'a>(ped: &'a Ped, wear: &[String]) -> Result<(Vec<&'a Part>, Vec<(String, String)>)> {
    let triangles = |p: &Part| p.geometries.iter().map(|g| g.indices.len() / 3).sum::<usize>();
    let mut left = Vec::new();
    let mut best: [Option<&Part>; COMPONENTS.len()] = Default::default();
    let mut others = Vec::new();
    let mut asked = [false; COMPONENTS.len()];
    for w in wear {
        let part = ped.parts.iter().find(|p| p.component.is_some() && p.name.eq_ignore_ascii_case(w)).with_context(|| {
            let names: Vec<&str> = ped.parts.iter().filter(|p| p.component.is_some()).map(|p| p.name.as_str()).collect();
            format!("the ped has no part {w} to wear: it has {}", if names.is_empty() { "none with the name of a ped's part".to_string() } else { names.join(", ") })
        })?;
        let (c, _) = part.component.unwrap();
        ensure!(!asked[c] || best[c].is_some_and(|b| b.name == part.name), "{} and {} are parts of the same kind: the ped wears one of them", best[c].map_or("", |b| &b.name), part.name);
        asked[c] = true;
        best[c] = Some(part);
    }
    for part in &ped.parts {
        match part.component {
            Some((c, _)) if asked[c] => {}
            Some((c, n)) => {
                if best[c].and_then(|b| b.component).is_none_or(|b| n < b.1) {
                    best[c] = Some(part);
                }
            }
            None if triangles(part) == 0 => left.push((part.name.clone(), EMPTY.to_string())),
            None => others.push(part),
        }
    }
    let worn = |p: &Part| p.component.and_then(|c| best[c.0]);
    // the most triangles of a part that is there for nothing to be worn
    let nothing = if best.iter().flatten().any(|p| triangles(p) > 2) { 2 } else { 0 };
    if let Some(p) = (0..COMPONENTS.len()).filter(|&c| asked[c]).filter_map(|c| best[c]).find(|p| triangles(p) <= nothing) {
        bail!("{} has nothing to wear in it, it is empty or a placeholder: leave it out of --wear, or name another one", p.name);
    }
    left.extend(ped.parts.iter().filter_map(|p| {
        let b = worn(p)?;
        Some((p.name.clone(), match triangles(b) {
            n if b.name != p.name => format!("{} is {}", b.name, if n > nothing { "used" } else { "the first of its kind, and is empty" }),
            0 => EMPTY.to_string(),
            n if n <= nothing => format!("it is a placeholder of {n} triangle{}", if n == 1 { "" } else { "s" }),
            _ => return None,
        }))
    }));
    for b in best.iter_mut() {
        b.take_if(|p| triangles(p) <= nothing);
    }
    let mut out: Vec<&Part> = best.into_iter().flatten().collect();
    if out.is_empty() {
        // no name says what is what, so all of it is the ped
        out = others;
    } else {
        left.extend(others.into_iter().map(|p| (p.name.clone(), "its name is not one of a ped's parts".to_string())));
    }
    Ok((out, left))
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

/// A part with nothing in it, for what the donor ped wears besides the part the body went to. It follows `bone`, one that the
/// ped has.
fn empty(part: &[u8], bone: u32) -> Result<Vec<u8>> {
    let (virt, d) = blocks_of(part)?;
    let d = &d[..];
    let blanks: Vec<(Place, Mesh)> = pedwrite::places(d, virt)?.into_iter().map(|p| (p, pedwrite::blank(bone, [0.0; 3]))).collect();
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

/// The parts of a ped by how much of a picture they are worth, as in `COMPONENTS`: the head, the clothes, the rest.
const ROOM: [usize; 12] = [0, 3, 4, 11, 2, 6, 1, 5, 8, 9, 10, 7];

/// The geometries of the `parts` with their textures in one picture, that picture, and what is grey in it with why. The
/// textures are those of `ytd`.
fn one_picture(parts: &[&Part], ytd: &[u8]) -> Result<(Vec<Vec<Geometry>>, Image, Vec<String>)> {
    let (v, p) = ytd::blocks(ytd)?;
    ensure!(u32_at(ytd, 4)? == ytd::YTD, "not a .ytd of GTA V Legacy (resource version {})", ytd::YTD);
    let (there, bad) = ytd::dictionary(&v, &p, 0)?;
    let mut order: Vec<&&Part> = parts.iter().collect();
    order.sort_by_key(|p| p.component.map_or(ROOM.len(), |c| ROOM.iter().position(|&r| r == c.0).unwrap_or(ROOM.len())));
    let name = |part: &Part, g: &Geometry| colours(&part.shaders[g.shader]).map(str::to_ascii_lowercase);
    let mut names: Vec<Option<String>> = Vec::new();
    for part in order {
        for g in part.geometries.iter().filter(|g| !g.indices.is_empty()) {
            let n = name(part, g);
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    ensure!(names.len() <= pedpicture::MOST, "the ped has {} pictures, and up to {} fit in one", names.len(), pedpicture::MOST);
    let (mut pictures, mut grey) = (Vec::new(), Vec::new());
    for n in &names {
        let found = (|| -> std::result::Result<Image, String> {
            let n = n.as_ref().ok_or("a geometry names no texture")?;
            let Some(t) = there.iter().find(|t| joaat(&t.name) == joaat(n)) else {
                return Err(bad.iter().find(|b| joaat(&b.0) == joaat(n)).map_or_else(|| format!("{n} is not in the .ytd"), |b| format!("{n}: {}", b.1)));
            };
            if t.width.saturating_mul(t.height) > ytd::MOST_PIXELS {
                return Err(format!("{n} is {} x {}, which is too large", t.width, t.height));
            }
            texture::level0(t).and_then(|l| texture::pixels(t, &l)).ok().filter(|i| i.kind == Px::Rgba8).ok_or(format!("{n} has a format (DXGI {}) that is not read as colours", t.format.dxgi))
        })();
        pictures.push(found.map_err(|why| grey.push(why)).ok());
    }
    ensure!(pictures.iter().any(Option::is_some), "none of the ped's textures is there: {}", grey.join(", "));
    let of: Vec<(&Geometry, usize)> = parts.iter().flat_map(|part| part.geometries.iter().filter(|g| !g.indices.is_empty()).map(|g| (g, names.iter().position(|n| *n == name(part, g)).unwrap_or(0)))).collect();
    let (image, uvs) = pedpicture::join(&pictures, &of)?;
    let mut uvs = uvs.into_iter();
    let geometries = parts.iter().map(|part| part.geometries.iter().filter(|g| !g.indices.is_empty()).map(|g| Geometry { uvs: uvs.next(), ..g.clone() }).collect()).collect();
    Ok((geometries, image, grey))
}

/// The body of the `parts` on the bones `to`, and the texture of each part. `geometries`: those of the parts with their
/// textures in one picture.
#[allow(clippy::type_complexity)]
fn worn(ped: &Ped, parts: &[&Part], geometries: Option<&[Vec<Geometry>]>, to: &[Bone]) -> Result<(Mesh, Vec<(String, String)>)> {
    let mut mesh = Mesh::default();
    let mut textures = Vec::new();
    let mut fits: HashMap<usize, Fit> = HashMap::new();
    for (i, part) in parts.iter().enumerate() {
        if let std::collections::hash_map::Entry::Vacant(e) = fits.entry(part.skeleton) {
            e.insert(Fit::new(&ped.skeletons[part.skeleton], to).with_context(|| part.name.clone())?);
        }
        let geometries: Vec<&Geometry> = geometries.map_or(&part.geometries, |g| &g[i]).iter().collect();
        join(&mut mesh, fits[&part.skeleton].mesh(&geometries).with_context(|| part.name.clone())?);
        let used: BTreeSet<usize> = geometries.iter().map(|g| g.shader).collect();
        textures.extend(used.into_iter().filter_map(|s| colours(&part.shaders[s])).map(|t| (part.name.clone(), t.to_string())));
    }
    Ok((mesh, textures))
}

/// What `gta5 addon-ped` is asked for.
pub struct Addon<'a> {
    pub ped: &'a Path,
    pub to: &'a str,
    pub name: Option<&'a str>,
    pub wear: &'a [String],
    pub yft: Option<&'a Path>,
    pub ytd: Option<&'a Path>,
    pub game: &'a Path,
    pub out: &'a Path,
}

/// The ped's .ydd: `ped` itself, or the only one in the folder `ped`. `man_p.ydd` next to `man.ydd` has the hats and
/// glasses of `man`, which are left out.
fn body_file(ped: &Path) -> Result<PathBuf> {
    if !ped.is_dir() {
        return Ok(ped.to_path_buf());
    }
    let mut found = Vec::new();
    for f in std::fs::read_dir(ped).with_context(|| ped.display().to_string())? {
        let p = f?.path();
        if p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("ydd")) {
            found.push(p);
        }
    }
    found.sort();
    let stem = |p: &Path| p.file_stem().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let stems: BTreeSet<String> = found.iter().map(|p| stem(p)).collect();
    found.retain(|p| !stem(p).strip_suffix("_p").is_some_and(|s| stems.contains(s)));
    match &found[..] {
        [one] => Ok(one.clone()),
        [] => bail!("{} has no .ydd: give the folder with the ped's .ydd, .ytd and .yft in it", ped.display()),
        many => bail!("{} has {} .ydd files, give one of them: {}", ped.display(), many.len(), many.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy()).collect::<Vec<_>>().join(", ")),
    }
}

/// A GTA V ped as one more ped of the game: its body on the bones and in the pieces of the ped `to`, under its own name.
pub fn addon(ctx: &crate::Ctx, a: &Addon) -> Result<()> {
    let load = |p: &Path| std::fs::read(p).with_context(|| p.display().to_string());
    let ydd = body_file(a.ped)?;
    let stem = ydd.file_stem().context("the .ydd has no name")?.to_string_lossy().to_ascii_lowercase();
    let name = a.name.unwrap_or(&stem);
    crate::newped::check_name(name).context("give one with --name")?;
    let near = ydd.with_extension("yft");
    let yft = a.yft.map(Path::to_path_buf).or_else(|| near.exists().then_some(near)).map(|p| load(&p)).transpose()?;
    let ped = read(&load(&ydd)?, yft.as_deref()).with_context(|| ydd.display().to_string())?;
    let (parts, left) = pick(&ped, a.wear)?;
    let ytd = a.ytd.map_or_else(|| ydd.with_extension("ytd"), Path::to_path_buf);
    let (geometries, image, grey) = one_picture(&parts, &load(&ytd)?).with_context(|| ytd.display().to_string())?;
    let mut notes: Vec<String> = grey.iter().map(|why| format!("will look wrong: grey in the picture: {why}")).collect();
    notes.extend(left_out(&left));
    let make = |skeleton: &[u8], pieces: &[Vec<u8>]| -> Result<Vec<Vec<u8>>> {
        let (mesh, _) = worn(&ped, &parts, Some(&geometries), &theirs(skeleton)?)?;
        pieces.iter().map(|p| Ok(fill(p, &mesh)?.file)).collect()
    };
    let made = crate::newped::Body::Made(&make);
    crate::newped::copy(ctx, &crate::newped::Copy { game: a.game, donor: a.to, name, out: a.out, body: Some(made), picture: Some(pedpicture::png(&image)?), notes })
}

/// The parts of a ped that are left out, a line for each reason.
fn left_out(left: &[(String, String)]) -> Vec<String> {
    let whys: BTreeSet<&str> = left.iter().map(|l| l.1.as_str()).collect();
    whys.into_iter().map(|w| format!("left out, {w}: {}", left.iter().filter(|l| l.1 == w).map(|l| l.0.as_str()).collect::<Vec<_>>().join(", "))).collect()
}

/// `vicerpf gta5 ped`: writes the part, and says which textures it needs and what was left out. `picture` is the PNG to
/// write its textures to, and the `.ytd` they come from when it is not the one next to the `.ydd`.
#[allow(clippy::too_many_arguments)]
pub fn print(ydd: &Path, yft: Option<&Path>, donor: &Path, skeleton: &Path, emptied: &[PathBuf], picture: Option<(&Path, Option<&Path>)>, out: &Path, json: bool) -> Result<()> {
    let load = |p: &Path| std::fs::read(p).with_context(|| p.display().to_string());
    ensure!(!out.exists(), "{} is there already: give another file", out.display());
    let near = ydd.with_extension("yft");
    let yft = yft.map(Path::to_path_buf).or_else(|| near.exists().then_some(near)).map(|p| load(&p)).transpose()?;
    let ped = read(&load(ydd)?, yft.as_deref()).with_context(|| ydd.display().to_string())?;
    let to = theirs(&load(skeleton)?).with_context(|| skeleton.display().to_string())?;
    let (parts, left) = pick(&ped, &[])?;
    let joined = picture.map(|(to, ytd)| {
        let ytd = ytd.map_or_else(|| ydd.with_extension("ytd"), Path::to_path_buf);
        let (geometries, image, grey) = one_picture(&parts, &load(&ytd)?).with_context(|| ytd.display().to_string())?;
        anyhow::Ok((to, geometries, pedpicture::png(&image)?, grey))
    });
    let joined = joined.transpose()?;
    let (mesh, textures) = worn(&ped, &parts, joined.as_ref().map(|j| &j.1[..]), &to)?;
    let done = fill(&load(donor)?, &mesh).with_context(|| donor.display().to_string())?;
    let pictures: BTreeSet<&str> = textures.iter().map(|t| t.1.as_str()).collect();
    let wrong: Vec<String> = match &joined {
        Some(j) => j.3.iter().map(|why| format!("grey in the picture: {why}")).collect(),
        None => (pictures.len() > 1).then(|| format!("its parts have {} different textures, and all of it goes in one place that takes one: --picture puts them in one", pictures.len())).into_iter().collect(),
    };
    let bone = mesh.bones[0][0].0;
    let others: Vec<(PathBuf, Vec<u8>)> = emptied
        .iter()
        .map(|p| Ok((out.with_file_name(p.file_name().context("a part to empty needs a file name")?), empty(&load(p)?, bone).with_context(|| p.display().to_string())?)))
        .collect::<Result<_>>()?;
    let mut files = vec![(out, done.file.clone())];
    files.extend(others.iter().map(|(p, d)| (p.as_path(), d.clone())));
    files.extend(joined.iter().map(|j| (j.0, j.2.clone())));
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
            "picture": joined.as_ref().map(|j| j.0.display().to_string()),
            "will_look_wrong": wrong,
            "left_out": left.iter().map(|(n, w)| json!({"name": n, "why": w})).collect::<Vec<_>>(),
        });
        println!("{}", serde_json::to_string_pretty(&value)?);
        return Ok(());
    }
    println!("{}  {} bytes", out.display(), done.file.len());
    println!("  {}: {} vertices, {} triangles, {} bones, {:.2} m tall", parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", "), done.vertices, done.triangles, done.bones, done.high[2] - done.low[2]);
    textures.iter().for_each(|(p, t)| println!("  texture of {p}: {t}"));
    others.iter().for_each(|(p, _)| println!("  emptied: {}", p.display()));
    joined.iter().for_each(|j| println!("  picture: {}", j.0.display()));
    wrong.iter().for_each(|l| println!("will look wrong: {l}"));
    left_out(&left).iter().for_each(|l| println!("{l}"));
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

    /// The head gets the first and largest place, a texture that isn't in the `.ytd` is grey and said, each geometry keeps its
    /// triangles, and a ped with none of its textures is refused.
    #[test]
    fn the_textures_of_the_parts_become_one_picture() {
        let ped = read(&file(&["uppr_000_r*", "head_000_r*", "feet_000_u*"]), None).unwrap();
        let parts: Vec<&Part> = ped.parts.iter().collect();
        let argb = |n: &'static str, bgra: [u8; 4]| -> ytd::tests::Made<'static> { (n, 4, 4, &[21, 0, 0, 0], 1, bgra.repeat(16)) };
        let image = ytd::tests::ytd(&[argb("UPPR_000_R_skin", [0, 0, 200, 255]), argb("head_000_r_skin", [0, 180, 0, 255])]);
        let (geometries, picture, grey) = one_picture(&parts, &image).unwrap();
        assert_eq!(grey, ["feet_000_u_skin is not in the .ytd"]);
        let color = |i: usize| {
            let part = parts.iter().position(|p| p.name.starts_with(["uppr", "head", "feet"][i])).unwrap();
            let g = &geometries[part][0];
            assert_eq!(g.indices, parts[part].geometries[0].indices);
            let [u, v] = g.uvs.as_ref().unwrap()[0];
            let at = (v * picture.height as f32) as usize * picture.width as usize + (u * picture.width as f32) as usize;
            picture.px[4 * at..4 * at + 3].to_vec()
        };
        assert_eq!((color(0), color(1)), (vec![200, 0, 0], vec![0, 180, 0]));
        let c = color(2);
        assert!(c[0] == c[1] && c[1] == c[2], "{c:?}");
        assert_eq!(&picture.px[..4], [0, 180, 0, 255]);

        let other = ytd::tests::ytd(&[argb("other", [1, 2, 3, 255])]);
        assert!(one_picture(&parts, &other).err().unwrap().to_string().contains("none of the ped's textures is there"));
    }

    #[test]
    fn the_ped_can_be_a_folder_with_one_ydd() {
        let dir = std::env::temp_dir().join(format!("vicerpf-ydd-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub.ydd")).unwrap();
        let error = |p: &Path| format!("{:#}", body_file(p).unwrap_err());
        assert!(error(&dir).contains("has no .ydd"));
        std::fs::write(dir.join("Man.YDD"), b"").unwrap();
        std::fs::write(dir.join("man.ytd"), b"").unwrap();
        assert_eq!(body_file(&dir).unwrap(), dir.join("Man.YDD"));
        std::fs::write(dir.join("man_p.ydd"), b"").unwrap();
        assert_eq!(body_file(&dir).unwrap(), dir.join("Man.YDD"), "its hats and glasses are not a second ped");
        std::fs::write(dir.join("other.ydd"), b"").unwrap();
        assert!(error(&dir).ends_with("has 2 .ydd files, give one of them: Man.YDD, other.ydd"));
        assert_eq!(body_file(&dir.join("other.ydd")).unwrap(), dir.join("other.ydd"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_first_of_each_part_is_taken() {
        let ped = read(&file(&["uppr_001_u*", "head_000_r*", "uppr_000_u*", "a hat*"]), None).unwrap();
        assert_eq!((ped.parts.len(), ped.skeletons.len()), (4, 4));
        let (parts, left) = pick(&ped, &[]).unwrap();
        assert_eq!(parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["head_000_r", "uppr_000_u"]);
        assert_eq!(left.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(), ["uppr_000_u is used", "its name is not one of a ped's parts"]);
        assert_eq!(colours(&parts[1].shaders[0]), Some("uppr_000_u_skin"));
        // the others can be asked for
        let wear = |names: &[&str]| pick(&ped, &names.iter().map(|n| n.to_string()).collect::<Vec<_>>()).map(|(p, l)| (p.iter().map(|p| p.name.clone()).collect::<Vec<_>>(), l[0].1.clone())).map_err(|e| e.to_string());
        assert_eq!(wear(&["UPPR_001_u", "uppr_001_u"]).unwrap(), (vec!["head_000_r".to_string(), "uppr_001_u".to_string()], "uppr_001_u is used".to_string()));
        assert_eq!(wear(&["uppr_001_u", "uppr_000_u"]).unwrap_err(), "uppr_001_u and uppr_000_u are parts of the same kind: the ped wears one of them");
        assert_eq!(wear(&["a hat"]).unwrap_err(), "the ped has no part a hat to wear: it has uppr_001_u, head_000_r, uppr_000_u");
        // what is worn next to a square inside the body is all that is left of it
        let mut ped = read(&file(&["uppr_000_u*", "head_000_r*", "uppr_001_u*"]), None).unwrap();
        ped.parts[1].geometries[0].indices = [0, 1, 2].repeat(3);
        let (parts, left) = pick(&ped, &[]).unwrap();
        assert_eq!(parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["head_000_r"]);
        assert_eq!(left.iter().map(|l| (l.0.as_str(), l.1.as_str())).collect::<Vec<_>>(), [("uppr_000_u", "it is a placeholder of 1 triangle"), ("uppr_001_u", "uppr_000_u is the first of its kind, and is empty")]);
        // asking for it by name is an error, not a ped with nothing there
        assert_eq!(pick(&ped, &["uppr_000_u".into()]).err().unwrap().to_string(), "uppr_000_u has nothing to wear in it, it is empty or a placeholder: leave it out of --wear, or name another one");
        // and so is one with no triangles
        ped.parts[0].geometries[0].indices.clear();
        let (parts, left) = pick(&ped, &[]).unwrap();
        assert_eq!((parts.len(), left.iter().map(|l| l.1.as_str()).collect::<Vec<_>>()), (1, vec![EMPTY, "uppr_000_u is the first of its kind, and is empty"]));
        // with no name that says what is what, all of it is the ped
        let ped = read(&file(&["body*", "a hat*"]), None).unwrap();
        assert_eq!((pick(&ped, &[]).unwrap().0.len(), pick(&ped, &[]).unwrap().1.len()), (2, 0));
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
        let (virt, d) = blocks_of(&empty(&donor, 42).unwrap()).unwrap();
        let read = model::drawables(&d, virt).unwrap();
        assert!(read.iter().all(|d| d.bones.iter().all(|b| b.hash == 42)));
        assert!(read.iter().flat_map(|d| &d.geometries).all(|g| g.positions.iter().all(|p| *p == g.positions[0])));
        assert!(format!("{:#}", fill(&part(), &mesh).err().unwrap()).contains("vicerpf cat --loose"));
        assert!(format!("{:#}", fill(&donor, &Mesh::default()).err().unwrap()).contains("nothing of the ped is left"));
    }
}
