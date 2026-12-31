//! A GTA V gun in the place of a stock GTA VI one (`vicerpf gta5 weapon`).
//!
//! A gun of the game is a root file, which only places the parts and is not drawn, and a file for each part: the frame or
//! the receiver, the magazine, the slide, the barrel. The new gun is drawn as the frame or the receiver, its magazine as
//! the stock gun's magazine, and the other parts are as good as empty.

use crate::bound::{place, then, IDENTITY};
use crate::carwrite::{self, put, Mesh, Place, Vertex};
use crate::gta5prop::join;
use crate::model::{skeleton, Bone, Geometry, R};
use crate::texture::{self, Image, Px, Texture};
use crate::{catalog, mapmod, mods, newcar, pedpicture, ydr, yft, ytd, Ctx};
use anyhow::{bail, ensure, Context, Result};
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use vicerpf_core::hash::{joaat, name64};

/// Where the game has the models of its weapons.
const MODELS: &str = "data.rpf/models/weapons.rpf";
/// The store the new pictures go in. The weapons have two of their own, of 1.4 GB and 740 MB. This one is 35 MB.
const STORE: &str = "pack/core_restofworld/data/ttdb/props/ttdb_props.ttpf";
/// A model has a file for the hand, one for near by and one for farther away.
const FILES: [&str; 3] = ["_hi", "_mid", ""];
/// The texture parameters of a root's shader: the colours, the bumps and the shine.
const TEXTURES: [u32; 3] = [0xC8E8_C282, 0x1E77_BF4C, 0xC6F4_6E79];
/// Two numbers of a root's shader are other than on a part that is drawn with it: the binoculars have these.
const VALUES: [(u32, f32); 2] = [(0xBCDF_E0E9, 0.0), (0x48A8_92C5, 1.0)];

/// What a part of a stock gun becomes.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Role {
    /// the whole new gun
    Gun,
    Magazine,
    Empty,
}

/// What the part `part` of the gun `gun` becomes. None when it isn't one of that gun's, or is the rocket it fires.
fn role(gun: &str, part: &str) -> Option<Role> {
    let rest = part.strip_prefix(gun)?.strip_prefix('_')?;
    let is = |kind: &str| rest.strip_prefix(kind).is_some_and(|n| n.is_empty() || n.len() == 3 && n.starts_with('_') && n[1..].bytes().all(|c| c.is_ascii_digit()));
    Some(match () {
        _ if is("frame") || is("receiver") => Role::Gun,
        _ if is("mag") => Role::Magazine,
        _ if is("rocket") => return None,
        _ => Role::Empty,
    })
}

/// What is left out of the guns: two whose root has two geometries, where a new gun needs one, and the metal detector.
const OTHER: [&str; 3] = ["w_lr_flaregun_01", "w_lr_speargun", "w_kit_detector_01"];

/// The guns a new one can take the place of.
fn guns() -> BTreeSet<&'static str> {
    let all: BTreeSet<&'static str> = catalog::weapon_models().collect();
    let main = |m: &'static str| ["_frame", "_receiver"].iter().find_map(|k| m.rfind(k).map(|at| &m[..at]));
    all.iter().copied().filter_map(main).filter(|g| all.contains(g) && !OTHER.contains(g)).collect()
}

/// A file's blocks, and how many of its bytes are the virtual one.
#[derive(Clone)]
struct Blocks {
    d: Vec<u8>,
    virt: usize,
}

impl Blocks {
    fn r(&self) -> R<'_> {
        R { d: &self.d, virt: self.virt }
    }

    /// Where the drawable is: a `.zdr` is one, a `.zft` names it.
    fn drawable(&self) -> Result<usize> {
        let r = self.r();
        match r.v(0x50).and_then(|l| r.models(l)) {
            Some(_) => Ok(0),
            None => r.v(0x18).context("it has no drawable"),
        }
    }

    /// The model of each level, and its one geometry.
    fn levels(&self) -> Result<Vec<(usize, usize, usize)>> {
        let (r, drawable) = (self.r(), self.drawable()?);
        let mut out = Vec::new();
        for level in 0..4 {
            let Some(models) = carwrite::model_list(&r, drawable, level)? else { continue };
            let geometry = r.v(models[0] + 8).and_then(|l| r.v(l)).with_context(|| format!("level {level} has no geometry"))?;
            ensure!(models.len() == 1 && r.u16(models[0] + 0x36)? == 1, "level {level} has more than one geometry");
            out.push((level, models[0], geometry));
        }
        ensure!(!out.is_empty(), "it has no levels");
        Ok(out)
    }

    fn bones(&self) -> Result<Vec<Bone>> {
        let r = self.r();
        skeleton(&r, r.v(self.drawable()? + 0x18).context("it has no bones")?)
    }
}

/// `part` with the shader and the models of `root`, whose shader has textures of its own. The part keeps its bones, and
/// its own models stay in the file without being used.
fn graft(part: &Blocks, root: &Blocks) -> Result<Blocks> {
    let (own, new) = (part.first_models()?, root.levels().context("the gun's root")?);
    ensure!(own.iter().map(|o| o.0).eq(new.iter().map(|n| n.0)), "it has other levels than the gun's root");
    let (physical, more) = (part.d.len() - part.virt, root.d.len() - root.virt);
    let ([v, _], virt) = carwrite::lay_out(part.virt, [root.virt, 0]);
    let ([p, _], phys) = carwrite::lay_out(physical, [more, 0]);
    let mut d = part.d[..part.virt].to_vec();
    d.resize(virt + phys, 0);
    put(&mut d, virt, &part.d[part.virt..]);
    put(&mut d, virt + p, &root.d[root.virt..]);
    for (i, word) in root.d[..root.virt].chunks(8).enumerate() {
        let word = match <[u8; 8]>::try_from(word).map(u64::from_le_bytes) {
            Ok(w) if (0x5000_0000..0x5000_0000 + root.virt as u64).contains(&w) => (w + v as u64).to_le_bytes().to_vec(),
            Ok(w) if (0x6000_0000..0x6000_0000 + more as u64).contains(&w) => (w + p as u64).to_le_bytes().to_vec(),
            _ => word.to_vec(),
        };
        put(&mut d, v + 8 * i, &word);
    }
    let (to, from) = (part.drawable()?, v + root.drawable()?);
    // the root of a fragment has a copy of the drawable's sphere
    let copy = to != 0 && part.d.get(0x80..0x90) == part.d.get(to + 0x20..to + 0x30);
    // the shaders, the box, the levels with their distances, and the boxes around the parts of each
    for at in [0x10..0x18, 0x20..0x50, 0x50..0x90, 0xB0..0xB8] {
        d.copy_within(from + at.start..from + at.end, to + at.start);
    }
    if copy {
        d.copy_within(to + 0x20..to + 0x30, 0x80);
    }
    // how the models go with the bones
    for ((_, m, g), (_, model, geometry)) in own.iter().zip(&new) {
        for (at, n) in [(0x14, 4), (0x30, 6)] {
            put(&mut d, v + model + at, &part.d[m + at..m + at + n]);
        }
        put(&mut d, v + geometry + 0x2C, &part.d[g + 0x2C..g + 0x2E]);
    }
    Ok(Blocks { d, virt })
}

impl Blocks {
    /// The first model of each level, and its first geometry.
    fn first_models(&self) -> Result<Vec<(usize, usize, usize)>> {
        let (r, drawable) = (self.r(), self.drawable()?);
        let mut out = Vec::new();
        for level in 0..4 {
            if let Some(models) = carwrite::model_list(&r, drawable, level)? {
                out.push((level, models[0], r.v(models[0] + 8).and_then(|l| r.v(l)).with_context(|| format!("level {level} has no geometry"))?));
            }
        }
        Ok(out)
    }

    /// `mesh` in each level.
    fn draw(mut self, mesh: &Mesh) -> Result<Blocks> {
        for (level, ..) in self.levels()? {
            self.d = carwrite::write(&self.d, self.virt, Place { level, model: 0, geometry: 0 }, mesh, false).with_context(|| format!("level {level}"))?;
        }
        Ok(self)
    }

    /// The pictures `names` in the shader: the colours, the bumps and the shine.
    fn paint(&mut self, names: &[String; 3]) -> Result<()> {
        let mut spots: Vec<(usize, Vec<u8>)> = Vec::new();
        {
            let (r, drawable) = (self.r(), self.drawable()?);
            let ptr = |o: usize| r.v(o).with_context(|| format!("no pointer at 0x{o:X}"));
            let shader = ptr(ptr(ptr(drawable + 0x10)? + 0x10)?)?;
            let (list, textures, numbers) = (ptr(shader + 0x20)?, ptr(shader + 0x10)?, ptr(shader + 8)?);
            let count = r.u16(list)? as usize >> 8;
            for (slot, name) in TEXTURES.iter().zip(names) {
                let i = (0..count).find(|i| r.u32(list + 8 + 8 * i).is_ok_and(|h| h == *slot)).with_context(|| format!("its shader has no texture parameter 0x{slot:08X}"))?;
                let record = ptr(ptr(textures + 8 * i)? + 0x30)?;
                ensure!(record >= 8 && record + 16 <= self.virt, "its texture parameters are of another make");
                spots.extend([(record + 8, name64(name).to_le_bytes().to_vec()), (record - 8, joaat(name).to_le_bytes().to_vec())]);
            }
            // the numbers follow the textures: where each is in a block, and how many floats it has
            for (slot, value) in VALUES {
                let at = (count..count + 256).map(|i| list + 8 + 8 * i).find(|o| r.u32(*o).is_ok_and(|h| h == slot)).with_context(|| format!("its shader has no value 0x{slot:08X}"))?;
                let word = r.u32(at + 4)?;
                ensure!(word & 0xFF == 3 && word >> 22 == 1, "its shader's values are of another make");
                let at = numbers + 8 + (word >> 8 & 0x1FF) as usize;
                ensure!(at + 4 <= self.virt, "its shader's values are of another make");
                spots.push((at, value.to_le_bytes().to_vec()));
            }
        }
        spots.iter().for_each(|(o, b)| put(&mut self.d, *o, b));
        Ok(())
    }
}

/// What takes a point of a gun's file to the file of the part that stands on the bone `WAP_x` of `on`, where `to` is what
/// does that for `on` itself. The part's first bone is the `AAP_x` that goes with it.
fn onto(on: &[Bone], part: &[Bone], to: &[f32; 16]) -> Result<[f32; 16]> {
    let first = part.first().context("it has no bones")?;
    let name = first.name.strip_prefix("AAP_").with_context(|| format!("its first bone is {:?}, not one that says where it goes", first.name))?;
    let bone = on.iter().find(|b| b.name.strip_prefix("WAP_") == Some(name)).with_context(|| format!("the gun has no place for {name:?}"))?;
    let place = yft::inverse(&first.inverse_bind).context("its first bone has no usable place")?;
    Ok(then(&then(to, &bone.inverse_bind), &place))
}

/// The textures of one geometry of a GTA V model, in lower case.
#[derive(Clone, PartialEq, Debug)]
struct Look {
    colours: String,
    /// what the colours are multiplied with
    palette: Option<String>,
    bumps: Option<String>,
    shine: Option<String>,
}

impl Look {
    /// Whether both have the same colours. One picture with two palettes, or with one and without, is two.
    fn same(&self, other: &Look) -> bool {
        (&self.colours, &self.palette) == (&other.colours, &other.palette)
    }
}

/// A GTA V model: its solid geometries, where they stand, with what each looks like.
struct Model {
    geometries: Vec<Geometry>,
    looks: Vec<Look>,
    world: Vec<(String, [f32; 16])>,
    /// Its textures that are in the model file itself.
    inside: Vec<Texture>,
    left: Vec<(String, String)>,
}

impl Model {
    fn read(path: &Path) -> Result<Model> {
        let read = || -> Result<Model> {
            let d = std::fs::read(path)?;
            let m = ydr::read(&d, &path.file_stem().context("no file name")?.to_string_lossy())?;
            let (v, p) = ytd::blocks(&d)?;
            let bones = yft::skeleton(&crate::world::R { d: &v, virt: v.len() }, 0)?;
            let world = bones.bones.iter().map(|b| b.name.clone()).zip(bones.world.iter().copied()).collect();
            let (inside, mut left) = (m.pictures(&v, &p), m.left.clone());
            let (mut geometries, mut looks, mut over) = (Vec::new(), Vec::new(), 0);
            for g in m.drawable.geometries {
                let shader = m.shaders.get(g.shader).and_then(Option::as_ref).context("a part has no shader")?;
                let texture = |name: &str| shader.textures.iter().find(|t| t.0 == joaat(name)).map(|t| t.1.to_ascii_lowercase());
                match texture("DiffuseSampler") {
                    // what is see-through or lies on the rest: decals, lenses
                    Some(colours) if matches!(shader.bucket, 0 | 3) => {
                        looks.push(Look { colours, palette: texture("TextureSamplerDiffPal"), bumps: texture("BumpSampler"), shine: texture("SpecSampler") });
                        geometries.push(g);
                    }
                    _ => over += g.indices.len() / 3,
                }
            }
            if over > 0 {
                left.push((format!("triangles ({over}) of {}", path.file_stem().unwrap_or_default().to_string_lossy()), "they are glass or decals, or have no picture".into()));
            }
            ensure!(!geometries.is_empty(), "it has no solid part with a picture");
            Ok(Model { geometries, looks, world, inside, left })
        };
        read().with_context(|| path.display().to_string())
    }

    fn has(&self, bone: &str) -> bool {
        self.world.iter().any(|b| b.0.eq_ignore_ascii_case(bone))
    }

    fn at(&self, bone: &str) -> [f32; 16] {
        self.world.iter().find(|b| b.0.eq_ignore_ascii_case(bone)).map_or(IDENTITY, |b| b.1)
    }

    fn triangles(&self) -> usize {
        self.geometries.iter().map(|g| g.indices.len() / 3).sum()
    }

    /// Its mesh moved with `m`, on the bone `bone`.
    fn mesh(&self, m: &[f32; 16], bone: &str) -> Result<Mesh> {
        let (vertices, triangles) = (self.geometries.iter().map(|g| g.positions.len()).sum::<usize>(), self.triangles());
        ensure!(vertices <= 65_536 && triangles <= 65_535, "it has {vertices} vertices and {triangles} triangles, and a gun takes 65,536 and 65,535");
        let moved: Vec<Geometry> = self.geometries.iter().cloned().map(|mut g| yft::stand(&mut g, m).map(|()| g)).collect::<Result<_>>()?;
        let mut mesh = join(&moved)?.0;
        for v in &mut mesh.vertices {
            (v.bone, v.colours[0]) = (Some(bone.to_string()), Some([255; 4]));
        }
        Ok(mesh)
    }
}

/// A triangle of a millimetre at `at`: a part has to have one.
fn speck(at: [f32; 3], bone: &str) -> Mesh {
    let corner = |x: f64, y: f64| Vertex {
        position: [at[0] as f64 + x, at[1] as f64 + y, at[2] as f64],
        normal: [0.0, 0.0, 1.0],
        tangent: [1.0, 0.0, 0.0, -1.0],
        uv: [Some([x, y]), None, None, None],
        colours: [Some([255; 4]), None],
        like: None,
        bone: Some(bone.to_string()),
    };
    Mesh { vertices: vec![corner(0.0, 0.0), corner(0.001, 0.0), corner(0.0, 0.001)], triangles: vec![[0, 1, 2]] }
}

/// The first of `stored` with the name `name`, as pixels.
fn image(stored: &[&Texture], name: &str) -> Result<Image> {
    let t = stored.iter().find(|t| t.name.eq_ignore_ascii_case(name)).with_context(|| format!("{name} is not in its .ytd files"))?;
    ensure!(t.width.saturating_mul(t.height) <= ytd::MOST_PIXELS, "{name} is {} x {}, which is too large", t.width, t.height);
    let i = texture::level0(t).and_then(|l| texture::pixels(t, &l)).with_context(|| name.to_string())?;
    ensure!(i.kind == Px::Rgba8, "{name} is not read as colours");
    Ok(i)
}

/// The columns of a gun's palette in GTA V. The alpha of the colours is the column, and the first one is 32.
const COLUMNS: usize = 128;

/// Gives `image` the colours GTA V draws a gun in: its own, multiplied with its palette's. Each row of a palette is a
/// finish, and the first is the one a gun is sold in.
fn finish(image: &mut Image, palette: &Image) {
    for p in image.px.chunks_exact_mut(4) {
        let column = (p[3].saturating_sub(32) as usize).min(COLUMNS - 1) * palette.width as usize / COLUMNS;
        for (c, by) in p[..3].iter_mut().zip(&palette.px[4 * column..]) {
            *c = ((*c as u32 * *by as u32 + 127) / 255) as u8;
        }
    }
}

/// The shine of a place without a picture: as rough as the middle of a stock gun.
const ROUGH: [u8; 4] = [0, 128, HALF, 255];
/// The blue of a stock gun's shine. A ped's is 0.
const HALF: u8 = 127;

/// Makes the picture of a GTA V gun's shine one of GTA VI: as rough as a ped's would be, with a gun's blue.
fn roughness(image: &mut Image) {
    pedpicture::roughness(image);
    image.px.chunks_exact_mut(4).for_each(|p| p[2] = HALF);
}

/// Makes the picture of a GTA V gun's bumps one of GTA VI: the way up is in the blue, as in most of the game's own.
fn directions(image: &mut Image) {
    pedpicture::directions(image);
    for p in image.px.chunks_exact_mut(4) {
        let [x, y] = [p[0], p[1]].map(|c| c as f32 / 127.5 - 1.0);
        p[2] = (((1.0 - x * x - y * y).max(0.0).sqrt() + 1.0) * 127.5).round() as u8;
    }
}

/// What a picture is. The store gives a new one the form of one of its own of that size, which says it too, so each kind
/// has the sizes where that comes out right.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// up to 2048 a side
    Colours,
    /// bumps and shine, up to 1024 a side: larger ones are colours only
    Data,
}

/// The store's sizes in which most pictures aren't colours. A new one is a PNG and would be data there.
const NO_COLOURS: [(u32, u32); 4] = [(256, 128), (256, 512), (1024, 256), (128, 512)];

/// `image` without holes, in the smallest size of the game's own pictures for its kind that holds it.
fn sized(mut image: Image, kind: Kind) -> Image {
    let most = if kind == Kind::Data { 1024 } else { 2048 };
    while image.width > most || image.height > most {
        image = texture::half(&image, false);
    }
    let (mut width, mut height) = mapmod::fit(image.width, image.height);
    if kind == Kind::Colours && NO_COLOURS.contains(&(width, height)) {
        let side = width.max(height);
        (width, height) = if side == 1024 { (1024, 512) } else { (side, side) };
    }
    let px = mapmod::resized(&image, width, height).chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect();
    Image { width, height, kind: Px::Rgba8, px }
}

/// The pictures of `models`, which are one thing in several levels: a file for each of the colours, the bumps and the
/// shine. With one set of textures those are the pictures. More go in one of 1024 x 1024, and the models get their places
/// in it.
fn pictures(models: &mut [Model], stored: &[&Texture], left: &mut Vec<(String, String)>) -> Result<[(&'static str, Vec<u8>); 3]> {
    let mut looks: Vec<Look> = Vec::new();
    for l in models.iter().flat_map(|m| &m.looks) {
        match looks.iter_mut().find(|o| o.same(l)) {
            Some(o) => (o.bumps, o.shine) = (o.bumps.take().or(l.bumps.clone()), o.shine.take().or(l.shine.clone())),
            None => looks.push(l.clone()),
        }
    }
    let inside: Vec<Texture> = models.iter_mut().flat_map(|m| std::mem::take(&mut m.inside)).collect();
    // those in the .ytd files are what the game draws, and they come first
    let all: Vec<&Texture> = stored.iter().copied().chain(&inside).collect();
    let mut read = |of: fn(&Look) -> Option<&String>, change: fn(&mut Image)| -> Vec<Option<Image>> {
        looks.iter().map(|l| {
            let mut i = of(l).and_then(|n| image(&all, n).map_err(|why| left.push((n.clone(), format!("{why:#}")))).ok())?;
            change(&mut i);
            Some(i)
        }).collect()
    };
    let mut colours = read(|l| Some(&l.colours), |_| ());
    for (i, palette) in colours.iter_mut().zip(read(|l| l.palette.as_ref(), |_| ())) {
        let Some(i) = i else { continue };
        if let Some(palette) = palette {
            finish(i, &palette);
        }
        i.px.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    }
    let bumps = read(|l| l.bumps.as_ref(), directions);
    let shine = read(|l| l.shine.as_ref(), roughness);
    ensure!(colours.iter().any(Option::is_some), "none of its pictures is there");
    for l in &looks {
        for (what, of, then) in [("bumps", &l.bumps, "it is flat"), ("shine", &l.shine, "it is as rough as most of the game's guns")] {
            if of.is_none() {
                left.push((format!("the {what} of {}", l.colours), format!("its model names no picture for them, so {then}")));
            }
        }
    }
    let plan = if looks.len() > 1 {
        ensure!(looks.len() <= pedpicture::MOST, "it has {} pictures, and up to {} fit in one", looks.len(), pedpicture::MOST);
        let of: Vec<(&Geometry, usize)> = models.iter().flat_map(|m| m.geometries.iter().zip(&m.looks)).map(|(g, l)| (g, looks.iter().position(|o| o.same(l)).unwrap_or(0))).collect();
        let (plan, uvs) = pedpicture::plan(looks.len(), &of)?;
        models.iter_mut().flat_map(|m| &mut m.geometries).zip(uvs).for_each(|(g, uv)| g.uvs = Some(uv));
        Some(plan)
    } else {
        None
    };
    let draw = |mut from: Vec<Option<Image>>, ground: [u8; 4], kind: Kind| -> Result<Image> {
        Ok(match &plan {
            Some(plan) => plan.draw(&from, ground)?,
            None => sized(from.pop().flatten().unwrap_or(Image { width: 128, height: 128, kind: Px::Rgba8, px: ground.repeat(128 * 128) }), kind),
        })
    };
    Ok([
        ("png", pedpicture::png(&draw(colours, pedpicture::GREY, Kind::Colours)?)?),
        ("dds", texture::one_level(&draw(bumps, pedpicture::FLAT, Kind::Data)?, texture::BC1)?),
        ("dds", texture::one_level(&draw(shine, ROUGH, Kind::Data)?, texture::BC1)?),
    ])
}

/// The textures of the `.ytd` `d`, and the ones not read with why.
#[allow(clippy::type_complexity)]
fn textures(d: &[u8]) -> Result<(Vec<Texture>, Vec<(String, String)>)> {
    let (v, p) = ytd::blocks(d)?;
    ytd::dictionary(&v, &p, 0)
}

/// The files of a GTA V gun beside `ydr`, whichever way their names are written.
struct Beside {
    gun: String,
    there: BTreeMap<String, PathBuf>,
}

impl Beside {
    fn of(ydr: &Path) -> Result<Beside> {
        ensure!(ydr.is_file() && ydr.extension().is_some_and(|e| e.eq_ignore_ascii_case("ydr")), "{}: give the .ydr of a gun", ydr.display());
        let stem = ydr.file_stem().context("no file name")?.to_string_lossy().to_ascii_lowercase();
        let dir = ydr.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let there = std::fs::read_dir(dir)?.map(|e| Ok(e?.path())).collect::<Result<Vec<_>>>()?.into_iter();
        let there = there.filter_map(|p| Some((p.file_name()?.to_str()?.to_ascii_lowercase(), p))).collect();
        Ok(Beside { gun: stem.strip_suffix("_hi").unwrap_or(&stem).to_string(), there })
    }

    /// The model `<gun><part>`, for the hand and for farther away.
    fn models(&self, part: &str) -> Result<Vec<Model>> {
        [format!("{}{part}_hi.ydr", self.gun), format!("{}{part}.ydr", self.gun)].iter().filter_map(|n| self.there.get(n)).map(|p| Model::read(p)).collect()
    }

    /// The textures of `<gun><part>`, the large ones first. What can't be read goes in `left`, with why.
    fn textures(&self, part: &str, left: &mut Vec<(String, String)>) -> Result<Vec<Texture>> {
        let mut out = Vec::new();
        for path in [format!("{}{part}+hi.ytd", self.gun), format!("{}{part}.ytd", self.gun)].iter().filter_map(|n| self.there.get(n)) {
            let (there, bad) = std::fs::read(path).map_err(anyhow::Error::from).and_then(|d| textures(&d)).with_context(|| path.display().to_string())?;
            out.extend(there);
            left.extend(bad);
        }
        Ok(out)
    }
}

/// The models of the stock gun: its root and its parts, by name, each with the files it has.
struct Stock {
    files: BTreeMap<String, (String, Blocks)>,
}

impl Stock {
    fn read(ctx: &Ctx, game: &Path, gun: &str) -> Result<Stock> {
        let archive = ctx.open(&format!("{}/{MODELS}", game.display()))?.0;
        let own: Vec<&str> = catalog::weapon_models().filter(|m| *m == gun || role(gun, m).is_some()).collect();
        let named: BTreeMap<u64, String> = own.iter().flat_map(|m| FILES.map(|f| format!("{m}{f}"))).map(|n| (name64(&n), n)).collect();
        let mut files = BTreeMap::new();
        for e in &archive.entries {
            let (Some(name), Some(ext)) = (named.get(&e.name), e.ty.and_then(|t| ctx.exe.ext(t))) else { continue };
            let ext = ext.trim_start_matches('.').to_string();
            if e.virt > 0 && ["dr", "ft"].iter().any(|k| ctx.exe.platform.ext(k)[1..] == ext) {
                files.insert(name.clone(), (ext, Blocks { d: archive.read(&ctx.exe, e)?, virt: e.virt as usize }));
            }
        }
        Ok(Stock { files })
    }

    /// The models without the levels, each once.
    fn models(&self) -> BTreeSet<&str> {
        self.files.keys().map(|n| FILES[..2].iter().find_map(|s| n.strip_suffix(s)).unwrap_or(n)).collect()
    }
}

/// The new gun: `body` for the hand and for farther away, and its magazine the same way.
struct Gun {
    body: Vec<Model>,
    magazine: Vec<Model>,
}

impl Gun {
    /// What takes a point of the magazine's file to the gun's.
    fn clip(&self) -> Result<[f32; 16]> {
        let clip = self.body.first().context("no model")?.at("WAPClip");
        Ok(match self.magazine.first() {
            Some(m) => then(&yft::inverse(&m.at("AAPClip")).context("its magazine has no usable place")?, &clip),
            None => clip,
        })
    }

    /// Makes the magazine a part of the gun itself.
    fn join_magazine(&mut self) -> Result<()> {
        let clip = self.clip()?;
        for (i, body) in self.body.iter_mut().enumerate() {
            let Some(m) = self.magazine.get(i).or(self.magazine.last()) else { break };
            for g in &m.geometries {
                let mut g = g.clone();
                yft::stand(&mut g, &clip)?;
                body.geometries.push(g);
            }
            body.looks.extend(m.looks.iter().cloned());
        }
        // its pictures can be in its own files
        let inside: Vec<Texture> = self.magazine.drain(..).flat_map(|m| m.inside).collect();
        self.body.first_mut().context("no model")?.inside.extend(inside);
        Ok(())
    }

    /// Puts the magazine where the stock gun `to` can have one, with `own` when that has a magazine of its own and
    /// `other` when it has another gun's. Whether it is in the new gun.
    fn fit_magazine(&mut self, to: &str, own: bool, other: Option<&str>, left: &mut Vec<(String, String)>) -> Result<bool> {
        let mut say = |what: &str, why: String| left.push((what.into(), why));
        if self.magazine.is_empty() {
            if own {
                say("the magazine", format!("there is no _mag1.ydr beside the .ydr, so {to} has none that shows"));
            }
            return Ok(false);
        }
        if let (false, Some(other)) = (own, other) {
            self.magazine.clear();
            say("the magazine", format!("{to} has one that isn't its own, {other}, and that one stays"));
            return Ok(false);
        }
        for (models, bone) in [(&self.body, "WAPClip"), (&self.magazine, "AAPClip")] {
            if models.first().is_some_and(|m| !m.has(bone)) {
                say("the place of the magazine", format!("there is no {bone} in the models, so it can stand in a wrong place"));
            }
        }
        if !own {
            self.join_magazine()?;
        }
        Ok(true)
    }
}

/// What a new gun in the place of a stock one changes.
#[derive(PartialEq, Debug, Default)]
struct Changes {
    /// The weapons of the game that have the stock gun's root.
    weapons: BTreeSet<String>,
    /// The others that change with it, each with the parts it has from the stock gun.
    also: BTreeMap<String, Vec<String>>,
    /// The first magazine that `weapons` have and that isn't the stock gun's own.
    other: Option<String>,
}

/// What changes with the gun `to`. `users` are the weapons that have each of its parts and each magazine of the game.
fn changes(to: &str, users: &BTreeMap<String, BTreeSet<String>>) -> Changes {
    let mut out = Changes { weapons: users.get(to).cloned().unwrap_or_default(), ..Default::default() };
    for (part, by) in users {
        if part == to || role(to, part).is_some() {
            by.difference(&out.weapons).for_each(|w| out.also.entry(w.clone()).or_default().push(part.clone()));
        } else if out.other.is_none() && !by.is_disjoint(&out.weapons) {
            out.other = Some(part.clone());
        }
    }
    out
}

/// `changes` for the game's own weapons. `models` are those of the stock gun `to`.
fn game_changes(ctx: &Ctx, game: &Path, to: &str, models: &[&str]) -> Result<Changes> {
    let magazines = catalog::weapon_models().filter(|m| m.split('_').any(|p| p == "mag"));
    let all: Vec<&str> = models.iter().copied().chain(magazines).collect();
    Ok(changes(to, &catalog::weapon_users(ctx, game, &all)?))
}

/// The stock gun's files with the new one in them. `names` are the pictures of the gun and of its magazine.
fn files(stock: &Stock, to: &str, gun: &Gun, names: &[[String; 3]; 2], left: &mut Vec<(String, String)>) -> Result<BTreeMap<String, Vec<u8>>> {
    let clip = gun.clip()?;
    let mut out = BTreeMap::new();
    for suffix in FILES {
        let Some((_, root)) = stock.files.get(&format!("{to}{suffix}")) else { bail!("the game has no {to}{suffix}") };
        let root_bones = root.bones().context("the gun's root")?;
        let parts: Vec<(&String, &(String, Blocks), Role)> = stock.files.iter().filter_map(|(n, f)| {
            let part = FILES[..2].iter().find_map(|s| n.strip_suffix(s)).map_or((n.as_str(), ""), |p| (p, &n[p.len()..]));
            (part.1 == suffix).then_some(())?;
            Some((n, f, role(to, part.0)?))
        }).collect();
        // the magazine stands on the frame or the receiver
        let main = parts.iter().find(|p| p.2 == Role::Gun).with_context(|| format!("{to}{suffix} has no frame or receiver of its own"))?;
        let main_bones = main.1 .1.bones()?;
        let on_main = onto(&root_bones, &main_bones, &IDENTITY).with_context(|| main.0.clone())?;
        // or on a part between the two, as a trigger
        let between: Vec<Vec<Bone>> = parts.iter().filter(|p| p.2 == Role::Empty).filter_map(|p| p.1 .1.bones().ok()).collect();
        let seat = |magazine: &[Bone]| onto(&main_bones, magazine, &on_main).or_else(|why| {
            between.iter().find_map(|b| onto(b, magazine, &onto(&main_bones, b, &on_main).ok()?).ok()).ok_or(why)
        });
        let pick = |of: &'_ [Model]| if suffix == "_hi" { 0 } else { of.len().saturating_sub(1) };
        let made = parts.par_iter().map(|(name, (ext, part), role)| -> Result<_> {
            let one = || -> Result<Vec<u8>> {
                let bones = part.bones()?;
                let first = &bones.first().context("it has no bones")?.name;
                let (mesh, pictures) = match role {
                    Role::Gun => (gun.body[pick(&gun.body)].mesh(&onto(&root_bones, &bones, &IDENTITY)?, first)?, &names[0]),
                    Role::Magazine if !gun.magazine.is_empty() => {
                        // a reload moves this bone
                        let bone = bones.iter().find(|b| b.name == "Wpn_Anim_Mag").map_or(first, |b| &b.name);
                        (gun.magazine[pick(&gun.magazine)].mesh(&then(&clip, &seat(&bones)?), bone)?, &names[1])
                    }
                    _ => {
                        let at = yft::inverse(&bones[0].inverse_bind).context("its first bone has no usable place")?;
                        (speck(place(&at, [0.0; 3]), first), &names[0])
                    }
                };
                let mut new = graft(part, root)?;
                new.paint(pictures)?;
                let new = new.draw(&mesh)?;
                Ok(carwrite::to_sized(&new.d, new.virt))
            };
            match one() {
                Ok(d) => Ok((format!("{MODELS}/{name}.{ext}"), Ok(d))),
                // without one of the small parts the gun still works
                Err(e) if *role == Role::Empty => Ok((name.to_string(), Err(format!("{e:#}")))),
                Err(e) => Err(e.context(name.to_string())),
            }
        }).collect::<Result<Vec<_>>>()?;
        for (name, made) in made {
            match made {
                Ok(d) => drop(out.insert(name, d)),
                Err(why) => left.push((format!("the stock {name} stays"), why)),
            }
        }
    }
    Ok(out)
}

/// `vicerpf gta5 weapon`: writes the mod folder `out`, in which the gun `to` of the game folder looks like `ydr`.
pub fn print(ctx: &Ctx, ydr: &Path, game: &Path, to: &str, out: &Path) -> Result<()> {
    let to = to.to_ascii_lowercase();
    ensure!(guns().contains(to.as_str()), "--to {to}: give the model of one of the game's guns: {}", guns().into_iter().collect::<Vec<_>>().join(", "));
    crate::mcp::out_allowed(game, out)?;
    newcar::check_out(out)?;
    let beside = Beside::of(ydr)?;
    let mut gun = Gun { body: beside.models("")?, magazine: beside.models("_mag1")? };
    let mut left = Vec::new();
    for l in gun.body.iter().chain(&gun.magazine).flat_map(|m| &m.left) {
        if !left.contains(l) {
            left.push(l.clone());
        }
    }
    let stock = Stock::read(ctx, game, &to)?;
    let models: Vec<&str> = stock.models().into_iter().collect();
    let Changes { weapons, also, other } = game_changes(ctx, game, &to, &models)?;
    let magazine = gun.fit_magazine(&to, models.iter().any(|m| role(&to, m) == Some(Role::Magazine)), other.as_deref(), &mut left)?;
    let names = ["", "_mag"].map(|part| ["d", "n", "s"].map(|kind| format!("{to}_{}{part}_{kind}", beside.gun)));
    let mut all = BTreeMap::new();
    // a magazine can have its picture with the gun's, and it can be a part of the gun
    let textures = beside.textures("", &mut left)?;
    let own = if magazine { beside.textures("_mag1", &mut left)? } else { Vec::new() };
    for (models, stored, names) in [(&mut gun.body, [&textures, &own], &names[0]), (&mut gun.magazine, [&own, &textures], &names[1])] {
        if models.is_empty() {
            continue;
        }
        let stored: Vec<&Texture> = stored.into_iter().flatten().collect();
        for ((ext, d), name) in pictures(models, &stored, &mut left)?.into_iter().zip(names) {
            all.insert(format!("{STORE}/{name}.{ext}"), d);
        }
    }
    let made = files(&stock, &to, &gun, &names, &mut left)?;
    let count = made.len();
    all.extend(made);
    let triangles = gun.body.iter().map(Model::triangles).max().unwrap_or(0);
    let manifest = serde_json::json!({
        "name": format!("{} as {to}", beside.gun),
        "version": "1.0.0",
        "author": "",
        "description": format!("The gun {to} looks like {}", beside.gun),
        "build": mods::game_build(game)?,
        "files": all.keys().collect::<Vec<_>>(),
    });
    newcar::write_mod(&all, &manifest, out)?;
    if ctx.json {
        println!("{}", serde_json::json!({ "out": crate::shown(out), "gun": beside.gun, "to": to, "triangles": triangles, "models": count, "magazine": magazine, "weapons": weapons,
            "also_changes": also.iter().map(|(w, parts)| serde_json::json!({ "weapon": w, "parts": parts })).collect::<Vec<_>>(), "files": all.keys().collect::<Vec<_>>(),
            "left_out": left.iter().map(|(n, why)| serde_json::json!({ "name": n, "why": why })).collect::<Vec<_>>() }));
        return Ok(());
    }
    println!("{to} looks like {}: {triangles} triangles, in {count} models, written in {}", beside.gun, out.display());
    match weapons.len() {
        0 => println!("  no weapon in the game's data has {to} as its model, so this may show nowhere"),
        _ => println!("  the weapon is {}", weapons.into_iter().collect::<Vec<_>>().join(" and ")),
    }
    for (weapon, parts) in also {
        println!("  this changes {weapon} too, which can have these parts: {}", parts.join(", "));
    }
    for (n, why) in left {
        println!("  left out: {n}: {why}");
    }
    println!("Put it in the game with: vicerpf mod install \"{}\" \"{}\"", game.display(), out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carwrite::tests::{weapon, DRAWABLE, JOINTED};
    use crate::texture::read_png;

    const V: u64 = 0x5000_0000;
    const P: u64 = 0x6000_0000;
    /// Free places in the virtual block of `weapon`.
    const GROUP: usize = 0x3000;
    const NUMBERS: usize = 0x3400;

    /// A part of a gun: one level with one geometry, of four corners on bones of their own.
    fn part() -> Blocks {
        let mut d = weapon();
        put(&mut d, 0x160, &(V + 0x800).to_le_bytes());
        put(&mut d, 0x156, &1u16.to_le_bytes());
        Blocks { d, virt: JOINTED }
    }

    /// `part` with a shader as a root has: three textures, after them two values and one more.
    fn root() -> Blocks {
        let Blocks { mut d, virt } = part();
        let mut to = |at: usize, o: usize| put(&mut d, at, &(V + o as u64).to_le_bytes());
        to(DRAWABLE + 0x10, GROUP);
        to(GROUP + 0x10, GROUP + 0x20);
        to(GROUP + 0x20, GROUP + 0x40);
        to(GROUP + 0x40 + 8, NUMBERS);
        to(GROUP + 0x40 + 0x10, GROUP + 0x80);
        to(GROUP + 0x40 + 0x20, GROUP + 0xA0);
        for i in 0..3 {
            to(GROUP + 0x80 + 8 * i, GROUP + 0x100 + 0x40 * i);
            to(GROUP + 0x100 + 0x40 * i + 0x30, GROUP + 0x200 + 0x20 * i);
        }
        put(&mut d, GROUP + 0xA0, &(3u16 << 8).to_le_bytes());
        let numbers = [(VALUES[1].0, 3 | 4 << 8 | 1 << 22), (0x1234_5678, 3 | 4 << 22), (VALUES[0].0, 3 | 32 << 8 | 1 << 22)];
        for (i, (hash, word)) in [(TEXTURES[1], 0u32), (TEXTURES[2], 0), (TEXTURES[0], 0)].into_iter().chain(numbers).enumerate() {
            put(&mut d, GROUP + 0xA8 + 8 * i, &hash.to_le_bytes());
            put(&mut d, GROUP + 0xAC + 8 * i, &word.to_le_bytes());
        }
        Blocks { d, virt }
    }

    fn word(d: &[u8], o: usize) -> u64 {
        u64::from_le_bytes(d[o..o + 8].try_into().unwrap())
    }

    fn float(d: &[u8], o: usize) -> f32 {
        f32::from_le_bytes(d[o..o + 4].try_into().unwrap())
    }

    fn moved(x: f32, y: f32, z: f32) -> [f32; 16] {
        let mut m = IDENTITY;
        m[12..15].copy_from_slice(&[x, y, z]);
        m
    }

    fn bone(name: &str, inverse_bind: [f32; 16]) -> Bone {
        Bone { name: name.into(), hash: joaat(name), parent: None, on: 0, translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], inverse_bind }
    }

    fn triangle(at: f32, uv: [[f32; 2]; 3]) -> Geometry {
        Geometry { positions: vec![[at, 0.0, 0.0], [at + 1.0, 0.0, 0.0], [at, 1.0, 0.0]], uvs: Some(uv.to_vec()), more_uvs: Vec::new(), normals: vec![[0.0, 0.0, 1.0]; 3], indices: vec![0, 1, 2], shader: 0, joints: Vec::new(), weights: Vec::new() }
    }

    #[test]
    fn a_part_is_the_gun_its_magazine_or_nothing() {
        let of = |part| role("w_pi_duke_01", part);
        assert_eq!([of("w_pi_duke_01_frame"), of("w_pi_duke_01_receiver_02")], [Some(Role::Gun); 2]);
        assert_eq!([of("w_pi_duke_01_mag"), of("w_pi_duke_01_mag_01")], [Some(Role::Magazine); 2]);
        assert_eq!([of("w_pi_duke_01_slide_01"), of("w_pi_duke_01_magwell_01"), of("w_pi_duke_01_frame_grip")], [Some(Role::Empty); 3]);
        // the rocket is what it fires, so it stays
        assert_eq!(role("w_lr_hauners_01", "w_lr_hauners_01_rocket_01"), None);
        // the gun itself, and what is another one's
        assert_eq!([of("w_pi_duke_01"), of("w_pi_duke_012_frame"), of("w_pi_colt_01_frame")], [None; 3]);
    }

    #[test]
    fn the_guns_are_those_with_a_frame_or_a_receiver() {
        let guns = guns();
        assert!(guns.contains("w_pi_duke_01") && !guns.contains("w_lr_speargun") && guns.len() > 20, "{guns:?}");
        assert!(!guns.contains("w_kit_binoculars_01") && !guns.contains("w_kit_detector_01") && guns.iter().all(|g| !g.contains("_frame") && !g.contains("_receiver")));
    }

    #[test]
    fn a_graft_has_the_roots_shader_and_model_and_its_own_bones() {
        let (mut part, mut root) = (part(), root());
        let own = part.levels().unwrap()[0];
        // the numbers that say how the model goes with the bones, and a box
        put(&mut part.d, own.1 + 0x30, &[7; 6]);
        put(&mut part.d, own.2 + 0x2C, &[9, 1]);
        put(&mut root.d, DRAWABLE + 0x30, &2.5f32.to_le_bytes());
        put(&mut root.d, DRAWABLE + 0x20, &0.25f32.to_le_bytes());
        let new = graft(&part, &root).unwrap();
        assert_eq!(new.drawable().unwrap(), DRAWABLE);
        let (level, model, geometry) = new.levels().unwrap()[0];
        assert!(level == 0 && model >= JOINTED && geometry >= JOINTED);
        assert_eq!((&new.d[model + 0x30..model + 0x36], &new.d[geometry + 0x2C..geometry + 0x2E]), (&[7u8; 6][..], &[9u8, 1][..]));
        // the shader is the root's, the skeleton the part's
        assert!(word(&new.d, DRAWABLE + 0x10) >= V + JOINTED as u64);
        assert_eq!(word(&new.d, DRAWABLE + 0x18), word(&part.d, DRAWABLE + 0x18));
        assert_eq!((float(&new.d, DRAWABLE + 0x30), float(&new.d, DRAWABLE + 0x20), float(&new.d, 0x80)), (2.5, 0.25, 0.25));
        // the vertices are the root's in the physical block
        let buffer = new.r().v(geometry + 8).unwrap();
        let at = new.virt + (word(&new.d, buffer + 0x18) - P) as usize;
        let was = root.virt + (word(&root.d, 0x880 + 0x18) - P) as usize;
        assert!(at >= new.virt + part.d.len() - part.virt);
        assert_eq!(new.d[at..at + 0x100], root.d[was..was + 0x100]);
        // what is the part's own stays where it was
        assert_eq!(new.d[new.virt..][..part.d.len() - part.virt], part.d[part.virt..]);
        let bones = |b: &Blocks| b.bones().unwrap().into_iter().map(|b| b.name).collect::<Vec<_>>();
        assert_eq!(bones(&new), bones(&part));

        // it takes the new mesh and the pictures
        let mut new = graft(&part, &root).unwrap();
        new.paint(&["a_d", "a_n", "a_s"].map(String::from)).unwrap();
        let done = new.draw(&speck([0.25, 0.5, 0.0], "door_b")).unwrap();
        let (_, _, geometry) = done.levels().unwrap()[0];
        assert_eq!(done.r().u16(done.r().v(geometry + 0x40).unwrap() + 0xA).unwrap(), 1, "one triangle");
    }

    #[test]
    fn a_graft_needs_the_same_levels() {
        let (part, mut root) = (part(), root());
        root.d.copy_within(DRAWABLE + 0x50..DRAWABLE + 0x58, DRAWABLE + 0x58);
        assert_eq!(graft(&part, &root).err().unwrap().to_string(), "it has other levels than the gun's root");
        // two geometries in one model are not handled
        let two = Blocks { d: weapon(), virt: JOINTED };
        assert_eq!(format!("{:#}", graft(&part, &two).err().unwrap()), "the gun's root: level 0 has more than one geometry");
    }

    #[test]
    fn a_shader_takes_the_pictures_and_the_two_values() {
        let mut b = root();
        put(&mut b.d, NUMBERS + 8 + 4, &0.05f32.to_le_bytes());
        put(&mut b.d, NUMBERS + 8 + 32, &0.2f32.to_le_bytes());
        let names = ["a_d", "a_n", "a_s"].map(String::from);
        b.paint(&names).unwrap();
        // in the shader the bumps come first, then the shine and the colours
        for (i, name) in [&names[1], &names[2], &names[0]].into_iter().enumerate() {
            let record = GROUP + 0x200 + 0x20 * i;
            assert_eq!((word(&b.d, record + 8), word(&b.d, record - 8) as u32), (name64(name), joaat(name)));
        }
        assert_eq!((float(&b.d, NUMBERS + 8 + 4), float(&b.d, NUMBERS + 8 + 32)), (1.0, 0.0));
        let mut b = root();
        put(&mut b.d, GROUP + 0xA8, &[0; 4]);
        assert_eq!(b.paint(&names).unwrap_err().to_string(), "its shader has no texture parameter 0x1E77BF4C");
        let mut b = root();
        put(&mut b.d, GROUP + 0xA8 + 24, &[0; 4]);
        assert_eq!(b.paint(&names).unwrap_err().to_string(), "its shader has no value 0x48A892C5");
    }

    #[test]
    fn a_part_stands_on_the_place_the_gun_has_for_it() {
        // the frame's place is at 1, 0, 0 of the gun, the magazine's at 0, 2, 0 of the frame
        let gun = [bone("gun_root", IDENTITY), bone("WAP_Frame", moved(-1.0, 0.0, 0.0))];
        let frame = [bone("AAP_Frame", moved(0.0, 0.0, -0.5)), bone("WAP_Mag", moved(0.0, -2.0, 0.0))];
        let magazine = [bone("AAP_Mag", IDENTITY)];
        let on_frame = onto(&gun, &frame, &IDENTITY).unwrap();
        // the frame's own first bone is half a metre up in its file
        assert_eq!(place(&on_frame, [1.0, 0.0, 0.0]), [0.0, 0.0, 0.5]);
        assert_eq!(place(&onto(&frame, &magazine, &on_frame).unwrap(), [1.0, 2.0, -0.5]), [0.0; 3]);
        assert_eq!(onto(&gun, &magazine, &IDENTITY).unwrap_err().to_string(), "the gun has no place for \"Mag\"");
        assert_eq!(onto(&gun, &gun, &IDENTITY).unwrap_err().to_string(), "its first bone is \"gun_root\", not one that says where it goes");
    }

    fn model(looks: &[(&str, Option<&str>, Option<&str>)]) -> Model {
        let looks: Vec<Look> = looks.iter().map(|(c, b, s)| Look { colours: c.to_string(), palette: None, bumps: b.map(String::from), shine: s.map(String::from) }).collect();
        let geometries = (0..looks.len()).map(|i| triangle(i as f32, [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]])).collect();
        Model { geometries, looks, world: vec![("WAPClip".into(), moved(0.0, 0.0, 3.0))], inside: Vec::new(), left: Vec::new() }
    }

    #[test]
    fn a_gun_without_its_pictures_is_refused_and_a_missing_one_is_told() {
        let mut notes = Vec::new();
        assert_eq!(pictures(&mut [model(&[("gun", Some("gun_n"), None)])], &[], &mut notes).unwrap_err().to_string(), "none of its pictures is there");
        let notes: Vec<(&str, &str)> = notes.iter().map(|(n, why): &(String, String)| (n.as_str(), why.as_str())).collect();
        assert_eq!(notes, [("gun", "gun is not in its .ytd files"), ("gun_n", "gun_n is not in its .ytd files")]);
    }

    /// The textures of a made-up `.ytd`: 64 x 64, each of one colour (blue, green, red, alpha).
    fn painted(of: &[(&str, [u8; 4])]) -> Vec<Texture> {
        let made: Vec<_> = of.iter().map(|(n, c)| (*n, 64, 64, &[21, 0, 0, 0], 1, c.repeat(64 * 64))).collect();
        textures(&ytd::tests::ytd(&made)).unwrap().0
    }

    #[test]
    fn one_set_of_textures_is_kept_and_more_go_in_one_picture() {
        let all = painted(&[("gun", [30, 20, 200, 0]), ("gun_n", [255, 128, 128, 255]), ("gun_s", [0, 0, 27, 255]), ("stock", [90, 90, 10, 255])]);
        let stored: Vec<&Texture> = all.iter().collect();
        let mut notes = Vec::new();
        let mut one = [model(&[("gun", None, None)]), model(&[("gun", Some("gun_n"), Some("gun_s"))])];
        let own = one[0].geometries[0].uvs.clone();
        let files = pictures(&mut one, &stored, &mut notes).unwrap();
        assert_eq!(files.each_ref().map(|f| f.0), ["png", "dds", "dds"]);
        let png = read_png(&files[0].1).unwrap();
        assert_eq!(((png.width, png.height), &png.px[..3]), (mapmod::fit(64, 64), &[200, 20, 30][..]));
        assert_eq!(one[0].geometries[0].uvs, own);
        assert_eq!(notes, []);
        // the shine is the gun's own, not the one for a gun without
        let bare = pictures(&mut [model(&[("gun", None, None)])], &stored, &mut Vec::new()).unwrap();
        assert!(files[2].1.len() == bare[2].1.len() && files[2].1 != bare[2].1);
        // one picture with a palette and without is two, whichever comes first
        for first in [None, Some("gun_n".to_string())] {
            let mut m = model(&[("gun", None, None), ("gun", None, None)]);
            (m.looks[0].palette, m.looks[1].palette) = (first.clone(), if first.is_some() { None } else { Some("gun_n".into()) });
            let png = read_png(&pictures(&mut [m], &stored, &mut Vec::new()).unwrap()[0].1).unwrap();
            assert_eq!(png.width, pedpicture::SIDE as u32);
        }
        // two: both are in one, and each geometry looks at its own
        let mut two = [model(&[("gun", Some("gun_n"), None), ("stock", None, None)])];
        let png = read_png(&pictures(&mut two, &stored, &mut notes).unwrap()[0].1).unwrap();
        assert_eq!((png.width, png.height), (pedpicture::SIDE as u32, pedpicture::SIDE as u32));
        let step = png.px.len() / (png.width * png.height) as usize;
        for (g, colour) in two[0].geometries.iter().zip([[200, 20, 30], [10, 90, 90]]) {
            let uv = g.uvs.as_ref().unwrap();
            let middle = [0, 1].map(|k| ((uv[0][k] + uv[1][k] + uv[2][k]) / 3.0 * png.width as f32) as usize);
            assert_eq!(png.px[step * (middle[1] * png.width as usize + middle[0])..][..3], colour);
        }
        assert_eq!(notes.iter().map(|n| n.0.as_str()).collect::<Vec<_>>(), ["the shine of gun", "the bumps of stock", "the shine of stock"]);
    }

    #[test]
    fn a_mesh_is_moved_white_and_on_one_bone() {
        let m = model(&[("gun", None, None)]);
        assert_eq!((m.at("wapclip")[14], m.at("other")), (3.0, IDENTITY));
        let mesh = m.mesh(&moved(0.0, 0.0, 2.0), "AAP_Frame").unwrap();
        assert_eq!(mesh.vertices[1].position, [1.0, 0.0, 2.0]);
        assert!(mesh.vertices.iter().all(|v| v.bone.as_deref() == Some("AAP_Frame") && v.colours[0] == Some([255; 4])));
    }

    #[test]
    fn a_picture_gets_a_size_the_game_has() {
        let of = |width: u32, height: u32| sized(Image { width, height, kind: Px::Rgba8, px: [10, 20, 30, 0].repeat((width * height) as usize) }, Kind::Colours);
        let small = of(100, 60);
        assert_eq!((small.width, small.height), mapmod::fit(100, 60));
        assert_eq!(&small.px[..4], [10, 20, 30, 255]);
        // a size without a form for colours becomes the next one that has it
        assert_eq!([of(256, 100), of(200, 512), of(1024, 200), of(100, 500)].map(|i| (i.width, i.height)), [(256, 256), (512, 512), (1024, 512), (512, 512)]);
        let large = of(4096, 1024);
        assert!(large.width <= 2048 && large.height <= 2048);
        assert_eq!((read_png(&pedpicture::png(&small).unwrap()).unwrap().px), small.px);
    }

    #[test]
    fn a_magazine_goes_where_the_stock_gun_can_have_one() {
        let gun = |magazines: usize| Gun { body: (0..2).map(|_| model(&[("gun", None, None)])).collect(), magazine: (0..magazines).map(|_| Model { world: vec![("AAPClip".into(), moved(0.0, 0.0, 1.0))], ..model(&[("mag", None, None)]) }).collect() };
        let fit = |g: &mut Gun, own, other| {
            let mut left = Vec::new();
            let is = g.fit_magazine("w_x", own, other, &mut left).unwrap();
            (is, left.into_iter().map(|(n, why)| format!("{n}: {why}")).collect::<Vec<_>>())
        };
        // the stock gun has a magazine of its own: the new one takes its place, and one that isn't there is told
        let mut g = gun(1);
        assert_eq!((fit(&mut g, true, None), g.magazine.len(), g.body[0].geometries.len()), ((true, vec![]), 1, 1));
        assert_eq!(fit(&mut gun(0), true, None), (false, vec!["the magazine: there is no _mag1.ydr beside the .ydr, so w_x has none that shows".into()]));
        // another gun's magazine stays
        let mut g = gun(1);
        assert_eq!((fit(&mut g, false, Some("w_y_mag_01")), g.magazine.len()), ((false, vec!["the magazine: w_x has one that isn't its own, w_y_mag_01, and that one stays".into()]), 0));
        // none at all: it is drawn with the gun, 3 up where the gun has it and 1 down for its own
        let mut g = gun(1);
        assert_eq!((fit(&mut g, false, None), g.magazine.len()), ((true, vec![]), 0));
        for body in &g.body {
            assert_eq!((body.geometries.len(), body.looks[1].colours.as_str(), body.geometries[1].positions[0]), (2, "mag", [0.0, 0.0, 2.0]));
        }
        assert_eq!(fit(&mut gun(0), false, None), (false, vec![]));
        // nothing says where it goes
        let mut g = gun(1);
        g.body[0].world.clear();
        assert_eq!(fit(&mut g, true, None), (true, vec!["the place of the magazine: there is no WAPClip in the models, so it can stand in a wrong place".into()]));
    }

    #[test]
    fn the_other_guns_that_change_are_named() {
        let of = |w: &[&str]| w.iter().map(|w| w.to_string()).collect::<BTreeSet<_>>();
        let mut users = BTreeMap::from([("w_x".to_string(), of(&["weapon_micro"])), ("w_x_mag_01".to_string(), of(&["weapon_heavy", "weapon_micro"])), ("w_x_slide_01".to_string(), of(&["weapon_micro"])), ("w_a_mag_01".to_string(), of(&["weapon_heavy"]))]);
        let mut want = Changes { weapons: of(&["weapon_micro"]), also: BTreeMap::from([("weapon_heavy".to_string(), vec!["w_x_mag_01".to_string()])]), other: None };
        assert_eq!(changes("w_x", &users), want);
        // a magazine of another gun changes nothing, and is told
        users.insert("w_y_mag_01".into(), of(&["weapon_micro", "weapon_y"]));
        want.other = Some("w_y_mag_01".into());
        assert_eq!(changes("w_x", &users), want);
        assert_eq!(changes("w_z", &BTreeMap::new()), Changes::default());
    }

    /// Every gun of the game takes a new one in its files, and none loses the rocket it fires. Nothing is written.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_stock_gun_takes_a_new_one() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let names = [["a_d", "a_n", "a_s"], ["b_d", "b_n", "b_s"]].map(|n| n.map(String::from));
        let mut bad = Vec::new();
        for to in guns() {
            let stock = Stock::read(&ctx, &dir, to).unwrap();
            let gun = Gun { body: vec![model(&[("gun", None, None)])], magazine: vec![model(&[("gun", None, None)])] };
            let mut left = Vec::new();
            match files(&stock, to, &gun, &names, &mut left) {
                Ok(f) => {
                    let models = stock.models();
                    let Changes { weapons, also, other } = game_changes(&ctx, &dir, to, &models.iter().copied().collect::<Vec<_>>()).unwrap();
                    println!("{to}: {} of {} files, {:.1} MB, own magazine {}, other {other:?}, {weapons:?}, also {also:?}", f.len(), stock.files.len(), f.values().map(Vec::len).sum::<usize>() as f64 / 1e6, models.iter().any(|m| role(to, m) == Some(Role::Magazine)));
                    bad.extend(left.iter().map(|(n, w)| format!("{to}: {n}: {w}")));
                    bad.extend(f.keys().filter(|n| n.contains("rocket")).map(|n| format!("{n} is written")));
                    // the first has its magazine inside, the second has another gun's
                    if to == "w_sr_fortune_01" && other.is_some() || to == "w_smg_bzi_01" && other.as_deref() != Some("w_smg_wortham_01_mag_01") {
                        bad.push(format!("{to}: its magazine is {other:?}"));
                    }
                    if to == "w_smg_wortham_01" && !also.contains_key("weapon_smg_heavy") {
                        bad.push(format!("{to}: the heavy SMG has its magazine, and it isn't named"));
                    }
                }
                Err(e) => bad.push(format!("{to}: {e:#}")),
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    #[test]
    fn a_guns_bumps_have_the_way_up_in_the_blue() {
        let mut i = Image { width: 2, height: 1, kind: Px::Rgba8, px: vec![128, 128, 0, 255, 204, 128, 0, 255] };
        directions(&mut i);
        assert_eq!(i.px, [128, 128, 255, 255, 204, 128, 229, 255]);
    }

    /// Bumps and shine are data, in a plain format, and no larger than the store has one of.
    #[test]
    fn bumps_and_shine_are_plain_and_up_to_1024() {
        // the bumps and the shine have the first one's pixels: three of this size are more than the test file holds
        let one = |n, pixels| (n, 2048, 1024, &[21, 0, 0, 0], 1, pixels);
        let all = textures(&ytd::tests::ytd(&[one("gun", [30, 20, 200, 255].repeat(2048 * 1024)), one("gun_n", Vec::new()), one("gun_s", Vec::new())])).unwrap().0;
        let files = pictures(&mut [model(&[("gun", Some("gun_n"), Some("gun_s"))])], &all.iter().collect::<Vec<_>>(), &mut Vec::new()).unwrap();
        assert_eq!(read_png(&files[0].1).map(|p| (p.width, p.height)).unwrap(), (2048, 1024));
        for f in &files[1..] {
            let form = texture::dds_form(&f.1, "").unwrap();
            assert_eq!((form.width, form.height, form.dxgi), (1024, 512, texture::BC1));
        }
    }

    #[test]
    fn a_gun_has_the_colours_of_its_palettes_first_finish() {
        let of = |width, height, px: &[[u8; 4]]| Image { width, height, kind: Px::Rgba8, px: px.concat() };
        let mut row = vec![[0, 0, 0, 255]; 256];
        (row[0], row[10], row[127], row[128]) = ([255, 0, 51, 255], [128, 128, 128, 255], [51, 102, 255, 255], [255; 4]);
        let mut i = of(5, 1, &[[200, 100, 50, 0], [200, 100, 50, 32], [200, 100, 50, 42], [200, 100, 50, 159], [200, 100, 50, 255]]);
        finish(&mut i, &of(128, 2, &row));
        assert_eq!(i.px, [[200, 0, 10, 0], [200, 0, 10, 32], [100, 50, 25, 42], [40, 40, 50, 159], [40, 40, 50, 255]].concat());
        // the picture of a gun with one, and one that is missing is told
        let all = painted(&[("gun", [30, 20, 200, 40]), ("gun_pal", [51, 255, 102, 255])]);
        let stored: Vec<&Texture> = all.iter().collect();
        for (palette, colour) in [("gun_pal", [80, 20, 6]), ("other", [200, 20, 30])] {
            let mut m = model(&[("gun", None, None)]);
            m.looks[0].palette = Some(palette.into());
            let mut notes = Vec::new();
            let png = read_png(&pictures(&mut [m], &stored, &mut notes).unwrap()[0].1).unwrap();
            assert_eq!(png.px[..3], colour);
            assert_eq!(notes.iter().any(|n| n.0 == "other"), palette == "other");
        }
    }

    #[test]
    fn a_guns_shine_is_a_roughness_with_the_blue_of_stock_guns() {
        let mut i = Image { width: 2, height: 1, kind: Px::Rgba8, px: vec![184, 184, 184, 255, 0, 0, 0, 255] };
        roughness(&mut i);
        assert_eq!(i.px, [0, 110, 127, 255, 0, 245, 127, 255]);
    }
}
