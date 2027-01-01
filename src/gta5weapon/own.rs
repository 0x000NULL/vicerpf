//! A gun of your own, from a `.glb`, in the place of a stock one (`vicerpf weapon replace`).
//!
//! The names of its objects say what they are. The body is drawn as the stock gun's frame or receiver, and the slide, the
//! trigger and the magazine as the stock gun's own, on the bones that move those.
//!
//! shortcut: every level of detail gets the whole mesh, so a heavy gun stays heavy from far away. `thin` can make coarser ones.

use super::*;
use crate::modeledit::{self, Gltf};
use serde_json::{json, Value};

/// The names an object can have, and the part each is. A number after it is fine, as Blender's `.001`.
const NAMES: [(&str, &str); 5] = [("body", BODY), ("slide", "slide"), ("magazine", MAGAZINE), ("mag", MAGAZINE), ("trigger", TRIGGER)];
const BODY: &str = "body";
const MAGAZINE: &str = "magazine";
const TRIGGER: &str = "trigger";
/// The empty that says where the hand goes.
const GRIP: &str = "grip";

/// The bone of a stock part of the kind `kind` that moves it.
pub(super) fn bone(kind: &str) -> &'static str {
    match kind {
        TRIGGER => "Wpn_Anim_Trigger",
        _ => "Wpn_Anim_Bolt",
    }
}

fn is_named(name: &str, key: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    name.strip_prefix(key).is_some_and(|r| r.is_empty() || r.starts_with(['.', '_', '-', ' ']) && r[1..].bytes().all(|c| c.is_ascii_digit()))
}

/// An object of the file.
struct Object {
    node: usize,
    name: String,
    /// What it is by its own name, or by the nearest one it hangs under.
    part: Option<&'static str>,
    /// Where its zero point is, in the game's axes.
    at: [f32; 3],
    mesh: Option<usize>,
}

/// The objects of the scene.
fn objects(doc: &Value) -> Result<Vec<Object>> {
    let nodes = doc["nodes"].as_array().context("it has no objects")?;
    let numbers = |v: &Value| -> Vec<usize> { v.as_array().into_iter().flatten().filter_map(Value::as_u64).map(|n| n as usize).collect() };
    let roots = match doc["scenes"].get(doc["scene"].as_u64().unwrap_or(0) as usize) {
        Some(s) => numbers(&s["nodes"]),
        None => (0..nodes.len()).collect(),
    };
    let (mut out, mut stack) = (Vec::new(), roots.into_iter().map(|n| (n, modeledit::IDENTITY, None, 0)).collect::<Vec<_>>());
    while let Some((n, parent, above, depth)) = stack.pop() {
        ensure!(depth < 256 && out.len() <= nodes.len(), "its objects hang on each other in a circle, or more than 256 deep");
        let node = nodes.get(n).with_context(|| format!("object {n} is missing"))?;
        let name = node["name"].as_str().map_or(format!("object {n}"), str::to_string);
        let world = modeledit::mul(&parent, &modeledit::local(node));
        let part = NAMES.iter().find(|(key, _)| is_named(&name, key)).map(|k| k.1).or(above);
        out.push(Object { node: n, name, part, at: [world[12] as f32, -world[14] as f32, world[13] as f32], mesh: node["mesh"].as_u64().map(|m| m as usize) });
        stack.extend(numbers(&node["children"]).into_iter().map(|c| (c, world, part, depth + 1)));
    }
    out.sort_by_key(|o| o.node);
    Ok(out)
}

/// A material of the file.
struct Paint {
    name: String,
    /// The image of each, by its number.
    colours: Option<usize>,
    bumps: Option<usize>,
    shine: Option<usize>,
    /// What the colours are multiplied with, as light.
    colour: [f64; 3],
    rough: f64,
    /// The UV map of the pictures.
    set: usize,
    clear: bool,
}

impl Paint {
    fn read(doc: &Value, m: &Value, n: usize, left: &mut Vec<(String, String)>) -> Result<Paint> {
        let name = m["name"].as_str().map_or(format!("material {n}"), str::to_string);
        let pbr = &m["pbrMetallicRoughness"];
        let mut set = None;
        let mut picture = |of: &Value, what: &str| -> Result<Option<usize>> {
            let Some(t) = of["index"].as_u64() else { return Ok(None) };
            let moved = &of["extensions"]["KHR_texture_transform"];
            let is = |key: &str, plain: f64| moved[key].as_array().is_none_or(|a| a.iter().all(|v| v.as_f64() == Some(plain)));
            ensure!(is("offset", 0.0) && is("scale", 1.0) && moved["rotation"].as_f64().unwrap_or(0.0) == 0.0,
                "the material {name} moves, turns or scales its picture (a Mapping node in Blender): change the UV map instead, and take the node out");
            let own = of["texCoord"].as_u64().unwrap_or(0) as usize;
            if *set.get_or_insert(own) != own {
                left.push((format!("the {what} of {name}"), "its picture is on another UV map than the material's first one, and a gun has one".into()));
                return Ok(None);
            }
            let image = doc["textures"].get(t as usize).and_then(|t| t["source"].as_u64());
            Ok(Some(image.with_context(|| format!("the {what} of the material {name} is not a PNG: save the picture as PNG and export again"))? as usize))
        };
        let (colours, bumps, shine) = (picture(&pbr["baseColorTexture"], "colours")?, picture(&m["normalTexture"], "bumps")?, picture(&pbr["metallicRoughnessTexture"], "shine")?);
        let colour = std::array::from_fn(|k| pbr["baseColorFactor"][k].as_f64().unwrap_or(1.0).clamp(0.0, 1.0));
        let clear = m["alphaMode"].as_str().is_some_and(|a| a != "OPAQUE");
        Ok(Paint { name, colours, bumps, shine, colour, rough: pbr["roughnessFactor"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0), set: set.unwrap_or(0), clear })
    }

    fn textured(&self) -> bool {
        self.colours.is_some() || self.bumps.is_some() || self.shine.is_some()
    }

    /// Its colours, its bumps and its shine as a gun of the game has them.
    fn images(&self, gltf: &Gltf) -> Result<[Option<Image>; 3]> {
        let of = |i: Option<usize>| i.map(|i| picture(gltf, i)).transpose().with_context(|| format!("the material {}", self.name));
        let tone: [Vec<u8>; 3] = self.colour.map(|by| (0..=255).map(|c| tone(c as f64 / 255.0, by)).collect());
        let mut colours = of(self.colours)?.unwrap_or_else(|| flat([255; 4]));
        for p in colours.px.chunks_exact_mut(4) {
            (0..3).for_each(|k| p[k] = tone[k][p[k] as usize]);
            p[3] = 255;
        }
        let mut bumps = of(self.bumps)?;
        if let Some(i) = &mut bumps {
            // a glTF's green points up in the picture, and the game's points down
            i.px.chunks_exact_mut(4).for_each(|p| p[1] = 255 - p[1]);
            directions(i);
        }
        let mut shine = of(self.shine)?.unwrap_or_else(|| flat([255; 4]));
        // shortcut: what the red of a gun does isn't known for sure, so metal isn't told apart
        shine.px.chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0, (p[1] as f64 * self.rough).round() as u8, HALF, 255]));
        Ok([Some(colours), bumps, Some(shine)])
    }
}

/// The colour `c` of a picture with its light multiplied with `by`.
fn tone(c: f64, by: f64) -> u8 {
    let light = by * if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    (255.0 * if light <= 0.0031308 { light * 12.92 } else { 1.055 * light.powf(1.0 / 2.4) - 0.055 }).round() as u8
}

fn flat(colour: [u8; 4]) -> Image {
    Image { width: 128, height: 128, kind: Px::Rgba8, px: colour.repeat(128 * 128) }
}

/// The image `i` of the file, 8 bits a colour.
fn picture(gltf: &Gltf, i: usize) -> Result<Image> {
    let image = gltf.doc["images"].get(i).with_context(|| format!("picture {i} is missing"))?;
    let name = image["name"].as_str().map_or(format!("picture {i}"), str::to_string);
    let view = image["bufferView"].as_u64().and_then(|v| gltf.doc["bufferViews"].get(v as usize)).with_context(|| format!("{name} is not inside the .glb: export as glTF Binary with its pictures"))?;
    let (at, long) = (view["byteOffset"].as_u64().unwrap_or(0) as usize, view["byteLength"].as_u64().unwrap_or(0) as usize);
    let bytes = at.checked_add(long).and_then(|end| gltf.bin.get(at..end)).with_context(|| format!("{name} goes past the end of the file"))?;
    ensure!(bytes.starts_with(b"\x89PNG") && bytes.len() > 24, "{name} is not a PNG ({}): save the picture as PNG and export again", image["mimeType"].as_str().unwrap_or("its kind is not said"));
    let side = |o: usize| bytes[o..o + 4].iter().fold(0u32, |n, b| n << 8 | *b as u32);
    ensure!(side(16).saturating_mul(side(20)) <= ytd::MOST_PIXELS, "{name} is {} x {}, which is too large", side(16), side(20));
    let mut out = texture::read_png(bytes).with_context(|| name.clone())?;
    // the high byte of each
    out.px = match out.kind {
        Px::Rgba8 => return Ok(out),
        Px::Rgba16 => out.px.chunks_exact(2).map(|p| p[1]).collect(),
        Px::Grey16 => out.px.chunks_exact(2).flat_map(|p| [p[1], p[1], p[1], 255]).collect(),
        #[allow(unreachable_patterns)]
        _ => bail!("{name} has a kind of colours that isn't read"),
    };
    out.kind = Px::Rgba8;
    Ok(out)
}

/// A gun from a `.glb`, before it stands on a stock one.
struct Own {
    gun: Gun,
    looks: Vec<Look>,
    pictures: [Vec<Option<Image>>; 3],
    /// Where the empty for the hand is.
    grip: Option<[f32; 3]>,
    left: Vec<(String, String)>,
}

fn read(b: &[u8]) -> Result<Own> {
    let mut gltf = Gltf::parse(b)?;
    let packed = gltf.doc["extensionsRequired"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|e| e.contains("compression"));
    ensure!(packed.is_none(), "its meshes are compressed ({}): turn Compression off in Blender's export", packed.unwrap_or_default());
    // below they are changed in place
    let whole = |m: &Value| m.is_object() && m["primitives"].as_array().is_some_and(|p| p.iter().all(Value::is_object));
    ensure!(gltf.doc["meshes"].as_array().into_iter().flatten().all(whole), "a mesh in it is broken: export it again");
    let all = objects(&gltf.doc)?;
    let with_mesh: Vec<&Object> = all.iter().filter(|o| o.mesh.is_some()).collect();
    let list = |of: &[&Object]| of.iter().map(|o| o.name.as_str()).collect::<Vec<_>>().join(", ");
    ensure!(!with_mesh.is_empty(), "it has no object with a mesh");
    ensure!(with_mesh.iter().any(|o| o.part == Some(BODY)), "no object is called body, and the gun needs one. It has: {}. Name the main part body, and the others slide, magazine and trigger", list(&with_mesh));
    let mut left = Vec::new();
    let others: Vec<&Object> = with_mesh.iter().copied().filter(|o| o.part.is_none()).collect();
    if !others.is_empty() {
        left.push((format!("the movement of {}", list(&others)), "the name isn't body, slide, magazine or trigger, so it is a fixed part of the body".into()));
    }
    // an object's name is the one its maker knows, and a material's number finds it again
    for o in &with_mesh {
        if let Some(m) = o.mesh.and_then(|m| gltf.doc["meshes"].get_mut(m)) {
            m["name"] = json!(o.name);
        }
    }
    let mut materials = gltf.doc["materials"].as_array().cloned().unwrap_or_default();
    for m in gltf.doc["meshes"].as_array_mut().into_iter().flatten() {
        for p in m["primitives"].as_array_mut().into_iter().flatten().filter(|p| p["material"].is_null()) {
            p["material"] = json!(materials.len());
        }
    }
    materials.push(json!({ "name": "of a part without one" }));
    gltf.doc["materials"] = (0..materials.len()).map(|i| json!({ "name": i.to_string() })).collect();

    let mut paints: BTreeMap<usize, Paint> = BTreeMap::new();
    let mut part = |kind: &str| -> Result<Option<Model>> {
        // the reader takes the whole scene, so it sees only the objects of this part
        for o in &with_mesh {
            let node = &mut gltf.doc["nodes"][o.node];
            node["mesh"] = if o.part.unwrap_or(BODY) == kind { json!(o.mesh) } else { Value::Null };
        }
        let (mut geometries, mut looks) = (Vec::new(), Vec::new());
        for p in gltf.primitives()? {
            // the reader adds the number of the primitive
            let object = p.mesh.rsplit_once(", primitive").map_or(p.mesh.as_str(), |o| o.0);
            let n: usize = p.material.as_deref().and_then(|m| m.parse().ok()).with_context(|| format!("{object}: its material is missing"))?;
            if !paints.contains_key(&n) {
                paints.insert(n, Paint::read(&gltf.doc, materials.get(n).context("a material is missing")?, n, &mut left)?);
            }
            let paint = &paints[&n];
            let mut g = modeledit::shape(&p, 0);
            g.uvs = if paint.set == 0 { g.uvs } else { g.more_uvs.get_mut(paint.set - 1).and_then(Option::take) };
            g.more_uvs.clear();
            ensure!(g.positions.iter().flatten().all(|c| c.is_finite()), "{object}: a position is not a number");
            ensure!(g.uvs.is_some() || !paint.textured(), "{object}: it has no UV map, and its material {} has a picture", paint.name);
            g.uvs.get_or_insert_with(|| vec![[0.0; 2]; p.positions.len()]);
            if !g.indices.is_empty() {
                geometries.push(g);
                looks.push(Look { colours: n.to_string(), palette: None, bumps: None, shine: None });
            }
        }
        Ok((!geometries.is_empty()).then(|| Model { geometries, looks, world: Vec::new(), inside: Vec::new(), left: Vec::new() }))
    };
    let mut body = part(BODY)?.context("its body has no triangles")?;
    let magazine = part(MAGAZINE)?.into_iter().collect();
    let mut moving = Vec::new();
    for kind in ["slide", TRIGGER] {
        moving.extend(part(kind)?.map(|m| (kind, m)));
    }
    let empty = |name: &str| all.iter().find(|o| o.mesh.is_none() && is_named(&o.name, name)).map(|o| o.at);
    let grip = empty(GRIP);
    for name in [places::MUZZLE, places::SIGHT] {
        body.world.extend(empty(name).map(|[x, y, z]| {
            let mut at = IDENTITY;
            at[12..15].copy_from_slice(&[x, y, z]);
            (name.to_string(), at)
        }));
    }
    let gun = Gun { body: vec![body], magazine, moving, zero: IDENTITY };
    let mut looks: Vec<Look> = Vec::new();
    for l in gun.body.iter().chain(&gun.magazine).chain(gun.moving.iter().map(|m| &m.1)).flat_map(|m| &m.looks) {
        if !looks.contains(l) {
            looks.push(l.clone());
        }
    }
    let mut pictures: [Vec<Option<Image>>; 3] = Default::default();
    for l in &looks {
        let paint = &paints[&l.colours.parse::<usize>()?];
        if paint.clear {
            left.push((format!("the see-through places of {}", paint.name), "a gun's material is solid".into()));
        }
        pictures.iter_mut().zip(paint.images(&gltf)?).for_each(|(all, one)| all.push(one));
    }
    Ok(Own { gun, looks, pictures, grip, left })
}

/// The box around some corners: the lowest and the highest.
type Around = [[f32; 3]; 2];

fn around(points: impl Iterator<Item = [f32; 3]>) -> Option<Around> {
    points.map(|p| [p, p]).reduce(|a, b| [std::array::from_fn(|k| a[0][k].min(b[0][k])), std::array::from_fn(|k| a[1][k].max(b[1][k]))])
}

fn middle(b: Around) -> [f32; 3] {
    std::array::from_fn(|k| (b[0][k] + b[1][k]) / 2.0)
}

fn corners(m: &Model) -> impl Iterator<Item = [f32; 3]> + '_ {
    m.geometries.iter().flat_map(|g| g.indices.iter().map(|i| g.positions[*i as usize]))
}

/// What is compared of a gun and the stock one, in metres.
struct Measure {
    size: [f32; 3],
    /// Where the middle of its magazine is from its trigger.
    magazine: Option<[f32; 3]>,
}

impl Measure {
    fn of(all: Around, magazine: Option<Around>, trigger: Option<[f32; 3]>) -> Measure {
        Measure { size: std::array::from_fn(|k| all[1][k] - all[0][k]), magazine: magazine.zip(trigger).map(|(m, t)| std::array::from_fn(|k| middle(m)[k] - t[k])) }
    }

    /// What looks wrong with this gun in the place of `to`, which is as `stock` says.
    fn warnings(&self, stock: &Measure, to: &str) -> Vec<String> {
        let mut out = Vec::new();
        let cm = |m: f32| format!("{:.1} cm", m * 100.0);
        let most = |m: &Measure| m.size.iter().copied().fold(0.0, f32::max);
        let (long, usual) = (most(self), most(stock));
        let times = long / usual;
        if !(0.5..=2.0).contains(&times) {
            let times = if times >= 1.0 { format!("{times:.1} times as long") } else { format!("{:.1} times shorter", 1.0 / times) };
            out.push(format!("the gun is {} long and {to} is {}, so it is {times}. A unit of the .glb is a metre: scale the gun and export again", cm(long), cm(usual)));
        }
        let [x, y, z] = self.size;
        if y.max(z) > 1.2 * x {
            let (way, side) = if y > z { ("Y", y) } else { ("Z", z) };
            out.push(format!("the gun is {} long along {way} and {} along X. Its barrel has to point along X: turn it and export again", cm(side), cm(x)));
            return out;
        }
        if y > z {
            out.push(format!("the gun lies on its side: it is {} wide (Y) and {} high (Z), and {to} is {} and {}. Turn it and export again", cm(y), cm(z), cm(stock.size[1]), cm(stock.size[2])));
            return out;
        }
        if let (Some(own), Some(stock)) = (self.magazine, stock.magazine) {
            for (k, wrong, above, under) in [(0, "points backwards", "in front of", "behind"), (2, "is upside down", "above", "under")] {
                if own[k] * stock[k] < 0.0 && own[k].abs().min(stock[k].abs()) > 0.01 {
                    let side = |v: f32| format!("{} {}", cm(v.abs()), if v > 0.0 { above } else { under });
                    out.push(format!("the gun {wrong}: its magazine is {} the trigger, and that of {to} is {} it. Turn it and export again", side(own[k]), side(stock[k])));
                }
            }
        }
        out
    }
}

impl Stock {
    /// The box of the gun `gun` and that of its magazine.
    fn around(&self, gun: &str) -> Result<(Around, Option<Around>)> {
        let (mut all, mut magazine) = (Vec::new(), Vec::new());
        for (name, b, _, seat) in self.placed(gun, FILES[0])? {
            let Some(back) = seat.and_then(|s| yft::inverse(&s.0[0])) else { continue };
            let corners: Vec<[f32; 3]> = crate::model::drawables(&b.d, b.virt)?.iter().flat_map(|d| &d.geometries).flat_map(|g| &g.positions).map(|p| place(&back, *p)).collect();
            if role(gun, name) == Some(Role::Magazine) {
                magazine.extend(&corners);
            }
            all.extend(corners);
        }
        Ok((around(all.into_iter()).with_context(|| format!("{gun} has no shape"))?, around(magazine.into_iter())))
    }

    /// Whether the gun `gun` has parts of the kind `kind` that move by themselves, in all of its files.
    fn moves(&self, gun: &str, kind: &str) -> Result<bool> {
        for suffix in FILES {
            let parts: Vec<_> = self.placed(gun, suffix)?.into_iter().filter(|p| is_kind(gun, p.0, kind)).collect();
            if parts.is_empty() || parts.iter().any(|(_, _, bones, seat)| seat.is_none() || !bones.iter().any(|b| b.name == bone(kind))) {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Where the place for the hand `hand` is from the trigger `trigger`, in words.
fn from_trigger(hand: [f32; 3], trigger: [f32; 3]) -> String {
    let side = |by: f32, [less, more]: [&str; 2]| format!("{:.1} cm {}", by.abs() * 100.0, if by < 0.0 { less } else { more });
    format!("{} and {} the middle of the trigger", side(hand[0] - trigger[0], ["behind", "in front of"]), side(hand[2] - trigger[2], ["under", "over"]))
}

impl Own {
    /// Puts the gun where the stock gun `to` is, with what moves on it, and says what looks wrong.
    fn stand(&mut self, stock: &Stock, to: &str) -> Result<Vec<String>> {
        let trigger = self.gun.moving.iter().find(|m| m.0 == TRIGGER).and_then(|m| around(corners(&m.1))).map(middle);
        let hand = stock.bone(to, "Wpn_LOC_GripPrimary")?;
        // where a place of the new gun goes
        let (own, there) = match (self.grip, hand, trigger) {
            (Some(own), Some(there), _) => (own, there),
            (_, _, Some(own)) => (own, stock.trigger(to)?),
            (Some(_), None, None) => bail!("{to} has no place for the hand, so the gun needs an object called trigger"),
            (None, hand, None) => {
                // the place for the hand isn't the middle of the grip, so say where it is
                let empty = match (hand, stock.trigger(to)) {
                    (Some(h), Ok(t)) => format!(", or add an empty called grip {}", from_trigger(h, t)),
                    _ => String::new(),
                };
                bail!("nothing says where the hand goes: name the trigger trigger{empty}")
            }
        };
        let all = self.gun.body.iter().chain(&self.gun.magazine).chain(self.gun.moving.iter().map(|m| &m.1)).flat_map(corners);
        let measure = Measure::of(around(all).context("it has no shape")?, around(self.gun.magazine.iter().flat_map(corners)), trigger);
        let (around, magazine) = stock.around(to)?;
        let warnings = measure.warnings(&Measure::of(around, magazine, stock.trigger(to).ok()), to);
        // sideways to the middle of the game's guns, as a gun can stand anywhere in Blender. The stock place itself is up to
        // 3 mm beside it on two of them.
        self.gun.go([there[0] - own[0], -own[1], there[2] - own[2]])?;
        for (kind, model) in std::mem::take(&mut self.gun.moving) {
            if stock.moves(to, kind)? {
                self.gun.moving.push((kind, model));
            } else {
                self.left.push((format!("the movement of the {kind}"), format!("{to} has no {kind} that moves by itself, so it is a fixed part of the body")));
                self.gun.body[0].geometries.extend(model.geometries);
                self.gun.body[0].looks.extend(model.looks);
            }
        }
        if !self.gun.moving.iter().any(|m| m.0 == "slide") && stock.moves(to, "slide")? {
            self.left.push(("the slide".into(), format!("no object is called slide, so nothing moves on the gun where the slide of {to} does")));
        }
        Ok(warnings)
    }

    /// Puts the magazine where `to` can have one. Whether it is in the gun.
    fn load(&mut self, stock: &Stock, to: &str, other: Option<&str>) -> Result<bool> {
        let own = stock.models().iter().any(|m| role(to, m) == Some(Role::Magazine));
        let why = match (self.gun.magazine.is_empty(), own, other) {
            (true, true, _) => format!("no object is called magazine, so the gun has none that a reload moves, and the one of {to} is gone"),
            (true, false, _) => return Ok(false),
            (false, false, Some(other)) => {
                self.gun.magazine.clear();
                format!("{to} has one that isn't its own, {other}, and that one stays")
            }
            (false, true, _) => return Ok(true),
            (false, false, None) => {
                self.gun.join_magazine()?;
                return Ok(true);
            }
        };
        self.left.push(("the magazine".into(), why));
        Ok(false)
    }

    /// The pictures, for all of the gun together, and the places of the parts in them.
    fn pictures(&mut self) -> Result<[(&'static str, Vec<u8>); 3]> {
        let Gun { body, magazine, moving, .. } = &mut self.gun;
        let mut models: Vec<&mut Model> = body.iter_mut().chain(magazine).chain(moving.iter_mut().map(|m| &mut m.1)).collect();
        sheets(&mut models, &self.looks, std::mem::take(&mut self.pictures))
    }
}

/// `vicerpf weapon replace`: writes the mod folder `out`, in which the gun `to` of the game folder looks like `glb`.
pub(crate) fn print(ctx: &Ctx, glb: &Path, game: &Path, to: &str, out: &Path) -> Result<()> {
    let to = target(game, to, out)?;
    let name: String = glb.file_stem().context("no file name")?.to_string_lossy().to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let made = || -> Result<(Own, Stock, Vec<String>)> {
        let mut own = read(&std::fs::read(glb)?)?;
        let stock = Stock::read(ctx, game, &to)?;
        let warnings = own.stand(&stock, &to)?;
        Ok((own, stock, warnings))
    };
    let (mut own, stock, warnings) = made().with_context(|| glb.display().to_string())?;
    let changes = game_changes(ctx, game, &to, &stock.models().into_iter().collect::<Vec<_>>())?;
    let magazine = own.load(&stock, &to, changes.other.as_deref())?;
    let names = ["d", "n", "s"].map(|kind| format!("{to}_{name}_{kind}"));
    let pictures = own.pictures()?.into_iter().zip(&names).map(|((ext, d), name)| (format!("{STORE}/{name}.{ext}"), d)).collect();
    New { to, name, gun: own.gun, names: [names.clone(), names], pictures, magazine, changes, warnings, left: own.left }.write(ctx, game, &stock, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gta5weapon::tests::close;

    /// A `.glb` made here: each mesh object is a box, in the game's axes.
    struct Made {
        doc: Value,
        bin: Vec<u8>,
    }

    impl Made {
        fn new() -> Made {
            Made { doc: json!({ "asset": { "version": "2.0" }, "scene": 0, "scenes": [{ "nodes": [] }], "nodes": [], "meshes": [], "accessors": [], "bufferViews": [], "materials": [] }), bin: Vec::new() }
        }

        fn push(&mut self, list: &str, v: Value) -> usize {
            if self.doc[list].is_null() {
                self.doc[list] = json!([]);
            }
            let all = self.doc[list].as_array_mut().unwrap();
            all.push(v);
            all.len() - 1
        }

        fn view(&mut self, b: &[u8]) -> usize {
            self.bin.resize(self.bin.len().next_multiple_of(4), 0);
            let at = self.bin.len();
            self.bin.extend(b);
            self.push("bufferViews", json!({ "buffer": 0, "byteOffset": at, "byteLength": b.len() }))
        }

        fn floats(&mut self, of: &[Vec<f32>]) -> usize {
            let view = self.view(&of.iter().flatten().flat_map(|f| f.to_le_bytes()).collect::<Vec<_>>());
            let bound = |f: fn(f32, f32) -> f32| (0..of[0].len()).map(|k| of.iter().map(|v| v[k]).reduce(f).unwrap()).collect::<Vec<_>>();
            self.push("accessors", json!({ "bufferView": view, "componentType": 5126, "count": of.len(), "type": format!("VEC{}", of[0].len()), "min": bound(f32::min), "max": bound(f32::max) }))
        }

        /// The object `name`, on the object `on` or on the scene, a box when it has one.
        fn object(&mut self, name: &str, on: Option<usize>, at: [f32; 3], size: Option<[[f32; 3]; 2]>, material: Option<usize>) -> usize {
            let mut node = json!({ "name": name, "translation": [at[0], at[2], -at[1]] });
            if let Some([low, high]) = size {
                let corner = |i: usize| -> [f32; 3] { std::array::from_fn(|k| if i >> k & 1 == 1 { high[k] } else { low[k] }) };
                let position = self.floats(&(0..8).map(|i| corner(i)).map(|[x, y, z]| vec![x, z, -y]).collect::<Vec<_>>());
                let uv = self.floats(&(0..8).map(|i| vec![(i & 1) as f32, (i >> 1 & 1) as f32]).collect::<Vec<_>>());
                let indices: Vec<u8> = [[0u16, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]].iter().flat_map(|q| [q[0], q[1], q[2], q[0], q[2], q[3]]).flat_map(u16::to_le_bytes).collect();
                let view = self.view(&indices);
                let indices = self.push("accessors", json!({ "bufferView": view, "componentType": 5123, "count": 36, "type": "SCALAR" }));
                let mut p = json!({ "attributes": { "POSITION": position, "TEXCOORD_0": uv }, "indices": indices });
                if let Some(m) = material {
                    p["material"] = json!(m);
                }
                node["mesh"] = json!(self.push("meshes", json!({ "primitives": [p] })));
            }
            let n = self.push("nodes", node);
            let list = match on {
                Some(o) => &mut self.doc["nodes"][o]["children"],
                None => &mut self.doc["scenes"][0]["nodes"],
            };
            if list.is_null() {
                *list = json!([]);
            }
            list.as_array_mut().unwrap().push(json!(n));
            n
        }

        fn png(&mut self, colour: [u8; 4]) -> usize {
            let mut b = Vec::new();
            let mut e = png::Encoder::new(&mut b, 128, 128);
            e.set_color(png::ColorType::Rgba);
            e.set_depth(png::BitDepth::Eight);
            e.write_header().unwrap().write_image_data(&colour.repeat(128 * 128)).unwrap();
            let view = self.view(&b);
            let image = self.push("images", json!({ "name": "paint", "bufferView": view, "mimeType": "image/png" }));
            self.push("textures", json!({ "source": image }))
        }

        fn bytes(&self) -> Vec<u8> {
            let (mut doc, mut bin) = (self.doc.clone(), self.bin.clone());
            doc["buffers"] = json!([{ "byteLength": bin.len() }]);
            let mut text = doc.to_string().into_bytes();
            text.resize(text.len().next_multiple_of(4), b' ');
            bin.resize(bin.len().next_multiple_of(4), 0);
            let word = |n: usize| (n as u32).to_le_bytes();
            [&b"glTF"[..], &word(2), &word(28 + text.len() + bin.len()), &word(text.len()), b"JSON", &text, &word(bin.len()), b"BIN\0", &bin].concat()
        }
    }

    /// A pistol of boxes, 18 cm long, with its trigger 1 cm over the zero point.
    fn pistol() -> Made {
        let mut m = Made::new();
        m.push("materials", json!({ "name": "steel", "pbrMetallicRoughness": { "baseColorFactor": [0.2, 0.2, 0.2, 1.0], "roughnessFactor": 0.5 } }));
        let body = m.object("Body", None, [0.0; 3], Some([[-0.06, -0.01, -0.09], [0.1, 0.01, 0.03]]), Some(0));
        m.object("Slide.001", Some(body), [0.0, 0.0, 0.03], Some([[-0.07, -0.012, 0.0], [0.11, 0.012, 0.02]]), Some(0));
        m.object("magazine", None, [-0.04, 0.0, 0.0], Some([[-0.01, -0.008, -0.1], [0.01, 0.008, 0.0]]), Some(0));
        m.object("trigger", Some(body), [0.0; 3], Some([[-0.005, -0.003, 0.0], [0.005, 0.003, 0.02]]), Some(0));
        m
    }

    /// The pistol with everything `by` to the left.
    fn aside(by: f64, grip: bool) -> Made {
        let mut m = pistol();
        if grip {
            m.object("grip", None, [-0.04, 0.0, -0.04], None, None);
        }
        for n in m.doc["scenes"][0]["nodes"].as_array().unwrap().clone() {
            let side = &mut m.doc["nodes"][n.as_u64().unwrap() as usize]["translation"][2];
            *side = json!(side.as_f64().unwrap() - by);
        }
        m
    }

    fn no(m: &Made) -> String {
        format!("{:#}", read(&m.bytes()).err().expect("it is taken"))
    }

    #[test]
    fn an_object_is_what_its_name_says() {
        let part = |name: &str| NAMES.iter().find(|(key, _)| is_named(name, key)).map(|k| k.1);
        for (name, is) in [("body", Some(BODY)), ("Body.001", Some(BODY)), ("MAG_2", Some(MAGAZINE)), ("magazine", Some(MAGAZINE)), (" Slide 1", Some("slide")), ("trigger-", Some(TRIGGER)),
            ("trigger guard", None), ("slider", None), ("bodywork", None), ("slide.é", None), ("", None)] {
            assert_eq!(part(name), is, "{name}");
        }
        assert!(is_named("Grip.001", GRIP) && !is_named("gripé", GRIP));
    }

    #[test]
    fn a_pistol_is_told_apart_by_its_names() {
        let mut m = pistol();
        m.object("Front sight", None, [0.09, 0.0, 0.05], Some([[0.0, -0.002, 0.0], [0.005, 0.002, 0.005]]), None);
        m.object("serrations", Some(1), [0.0; 3], Some([[-0.07, -0.013, 0.0], [-0.05, 0.013, 0.01]]), Some(0));
        m.object("Grip", Some(0), [-0.04, 0.0, -0.04], None, None);
        let own = read(&m.bytes()).unwrap();
        let triangles = |m: &Model| m.triangles();
        // the sight is the body's, and what hangs on the slide is the slide's
        assert_eq!((triangles(&own.gun.body[0]), triangles(&own.gun.magazine[0])), (24, 12));
        assert_eq!(own.gun.moving.iter().map(|m| (m.0, triangles(&m.1))).collect::<Vec<_>>(), [("slide", 24), (TRIGGER, 12)]);
        assert!(close(own.grip.unwrap(), [-0.04, 0.0, -0.04]), "{:?}", own.grip);
        // a mesh called muzzle is a part of the gun, and an empty is the place
        assert!(own.gun.body[0].world.is_empty());
        m.object("muzzle", None, [0.5, 0.0, 0.0], Some([[0.0; 3], [0.01; 3]]), Some(0));
        m.object("Muzzle.002", Some(0), [0.12, 0.0, 0.04], None, None);
        let mut with = read(&m.bytes()).unwrap().gun;
        with.go([1.0, 0.0, 2.0]).unwrap();
        let at = with.body[0].at(places::MUZZLE);
        assert!(with.body[0].world.len() == 1 && close([at[12], at[13], at[14]], [1.12, 0.0, 2.04]), "{at:?}");
        let b = around(corners(&own.gun.moving[1].1)).unwrap();
        assert!(close(b[0], [-0.005, -0.003, 0.0]) && close(b[1], [0.005, 0.003, 0.02]), "{b:?}");
        assert!(close(around(corners(&own.gun.magazine[0])).unwrap()[0], [-0.05, -0.008, -0.1]));
        assert_eq!(own.left.len(), 1);
        assert!(own.left[0].0.contains("Front sight") && !own.left[0].0.contains("serrations"), "{:?}", own.left);
        // the sight has no material of its own
        assert_eq!(own.looks.len(), 2);
    }

    #[test]
    fn what_cannot_be_a_gun_says_why() {
        let mut m = pistol();
        m.doc["nodes"][0]["name"] = json!("Cube");
        let why = no(&m);
        assert!(why.contains("no object is called body") && why.contains("Cube, Slide.001, magazine, trigger"), "{why}");
        assert!(no(&Made::new()).contains("no object with a mesh"));
        let mut m = pistol();
        m.doc["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]);
        assert!(no(&m).contains("turn Compression off"));
        for broken in ["/meshes/0", "/meshes/0/primitives/0", "/meshes/0/primitives"] {
            let mut m = pistol();
            *m.doc.pointer_mut(broken).unwrap() = json!(5);
            assert!(no(&m).contains("a mesh in it is broken"), "{broken}");
        }

        // a picture, and what can be wrong with it
        let mut m = pistol();
        let t = m.png([100, 110, 120, 255]);
        m.doc["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"] = json!({ "index": t });
        assert!(read(&m.bytes()).is_ok());
        let change = |f: &dyn Fn(&mut Value)| {
            let mut m = Made { doc: m.doc.clone(), bin: m.bin.clone() };
            f(&mut m.doc);
            no(&m)
        };
        assert!(change(&|d| { d["meshes"][0]["primitives"][0]["attributes"].as_object_mut().unwrap().remove("TEXCOORD_0"); }).contains("Body: it has no UV map"));
        assert!(change(&|d| d["images"][0] = json!({ "name": "paint", "uri": "paint.png" })).contains("not inside the .glb"));
        assert!(change(&|d| d["images"][0] = json!({ "name": "paint", "bufferView": 0, "mimeType": "image/jpeg" })).contains("paint is not a PNG (image/jpeg)"));
        assert!(change(&|d| { d["textures"][0].as_object_mut().unwrap().remove("source"); }).contains("is not a PNG"));
        assert!(change(&|d| d["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["extensions"] = json!({ "KHR_texture_transform": { "scale": [2.0, 2.0] } })).contains("Mapping node"));
        // one that changes nothing is fine
        m.doc["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["extensions"] = json!({ "KHR_texture_transform": { "scale": [1.0, 1.0], "offset": [0.0, 0.0] } });
        assert!(read(&m.bytes()).is_ok());
    }

    #[test]
    fn the_place_for_the_hand_is_told_in_words() {
        assert_eq!(from_trigger([-0.05, 0.0, -0.023], [0.0; 3]), "5.0 cm behind and 2.3 cm under the middle of the trigger");
        assert_eq!(from_trigger([0.01, 0.0, 0.02], [0.0; 3]), "1.0 cm in front of and 2.0 cm over the middle of the trigger");
    }

    #[test]
    fn a_material_is_as_the_game_has_it() {
        let mut m = pistol();
        let (colours, bumps, shine) = (m.png([188, 188, 188, 90]), m.png([128, 200, 255, 255]), m.png([9, 200, 255, 255]));
        m.doc["materials"][0] = json!({ "name": "steel", "normalTexture": { "index": bumps }, "pbrMetallicRoughness": { "baseColorFactor": [0.5, 1.0, 0.0, 1.0], "roughnessFactor": 0.5,
            "baseColorTexture": { "index": colours }, "metallicRoughnessTexture": { "index": shine } } });
        let own = read(&m.bytes()).unwrap();
        let first = |k: usize| own.pictures[k][0].as_ref().unwrap().px[..4].to_vec();
        // half the light of 188 is 137
        assert_eq!(first(0), [137, 188, 0, 255]);
        assert_eq!(first(1)[1], 55);
        assert_eq!(first(2), [0, 100, HALF, 255]);
        // without pictures it is flat
        let own = read(&pistol().bytes()).unwrap();
        assert_eq!(own.pictures[0][0].as_ref().unwrap().px[..4], [124, 124, 124, 255]);
        assert!(own.pictures[1][0].is_none());
        assert_eq!(own.pictures[2][0].as_ref().unwrap().px[..4], [0, 128, HALF, 255]);
    }

    #[test]
    fn a_gun_that_looks_wrong_gets_a_warning_with_the_number() {
        let stock = Measure { size: [0.27, 0.03, 0.15], magazine: Some([-0.05, 0.0, -0.06]) };
        let said = |size: [f32; 3], magazine: Option<[f32; 3]>| Measure { size, magazine }.warnings(&stock, "w_pi_duke_01").join("|");
        assert_eq!(said([0.2, 0.03, 0.14], Some([-0.04, 0.0, -0.05])), "");
        assert_eq!(said([0.2, 0.03, 0.14], None), "");
        let large = said([20.0, 3.0, 14.0], None);
        assert!(large.contains("the gun is 2000.0 cm long and w_pi_duke_01 is 27.0 cm, so it is 74.1 times as long"), "{large}");
        assert!(said([0.02, 0.003, 0.014], None).contains("13.5 times shorter"));
        assert!(said([0.03, 0.2, 0.14], None).contains("20.0 cm long along Y and 3.0 cm along X"));
        assert!(said([0.14, 0.03, 0.2], None).contains("long along Z"));
        assert!(said([0.2, 0.14, 0.03], None).contains("lies on its side: it is 14.0 cm wide (Y) and 3.0 cm high (Z)"));
        assert!(said([0.2, 0.03, 0.14], Some([0.04, 0.0, -0.05])).contains("points backwards: its magazine is 4.0 cm in front of the trigger, and that of w_pi_duke_01 is 5.0 cm behind it"));
        assert!(said([0.2, 0.03, 0.14], Some([-0.04, 0.0, 0.05])).contains("upside down"));
        // too near to the trigger to say, and a gun without one
        assert_eq!(said([0.2, 0.03, 0.14], Some([0.005, 0.0, -0.05])), "");
        let box_at = |x: f32| [[x, 0.0, 0.0], [x + 0.02, 0.01, 0.1]];
        assert!(Measure::of(box_at(0.0), Some(box_at(0.0)), None).magazine.is_none());
        assert!(close(Measure::of(box_at(0.0), Some(box_at(0.1)), Some([0.01, 0.005, 0.0])).magazine.unwrap(), [0.1, 0.0, 0.05]));
    }

    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_stock_gun_takes_one_from_a_glb() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let names = ["d", "n", "s"].map(|k| format!("own_{k}"));
        let mut bad = Vec::new();
        for to in guns() {
            let one = || -> Result<()> {
                let stock = Stock::read(&ctx, &dir, to)?;
                let mut own = read(&pistol().bytes())?;
                let warnings = own.stand(&stock, to)?;
                let own_mag = stock.models().iter().any(|m| role(to, m) == Some(Role::Magazine));
                let magazine = own.load(&stock, to, None)?;
                ensure!(magazine && own.gun.magazine.len() == own_mag as usize, "its magazine is lost");
                // the middle of the trigger is where the stock one is
                let at = stock.trigger(to)?;
                ensure!(at[1].abs() < 0.004, "the stock trigger is {:.4} m aside", at[1]);
                // and one that stands beside the middle in Blender is in the same place, also with a place for the hand
                let hand = stock.bone(to, "Wpn_LOC_GripPrimary")?;
                for grip in [false, true] {
                    let mut own = read(&aside(0.05, grip).bytes())?;
                    own.stand(&stock, to)?;
                    let meant = hand.filter(|_| grip).map_or([at[0], 0.0, at[2]], |h| [h[0] + 0.04, 0.0, h[2] + 0.05]);
                    let body = around(corners(&own.gun.body[0])).map(middle).context("no body")?;
                    ensure!(body[1].abs() < 0.001, "with grip {grip} its middle is {:.4} m aside", body[1]);
                    let trigger = own.gun.moving.iter().find(|m| m.0 == TRIGGER).and_then(|m| around(corners(&m.1))).map(middle);
                    ensure!(trigger.is_none_or(|t| (0..3).all(|k| (t[k] - meant[k]).abs() < 0.001)), "with grip {grip} its trigger is at {trigger:.4?} and not at {meant:.4?}");
                }
                let trigger = own.gun.moving.iter().find(|m| m.0 == TRIGGER).and_then(|m| around(corners(&m.1))).map(middle);
                ensure!(trigger.is_none_or(|t| (t[0] - at[0]).hypot(t[2] - at[2]) < 0.001 && t[1].abs() < 0.001), "its trigger is at {trigger:?}, the stock one at {at:?}");
                let pictures = own.pictures()?;
                ensure!(pictures.iter().all(|p| !p.1.is_empty()), "a picture is empty");
                let moving: Vec<&str> = own.gun.moving.iter().map(|m| m.0).collect();
                let f = files(&stock, to, &own.gun, &[names.clone(), names.clone()], &mut own.left)?;
                // the front of the slide and its top, and then where the empties are
                let from = |x: f32, z: f32| [at[0] + x, 0.0, at[2] - 0.01 + z];
                let (n, mut wrong) = places::tests::wrong(&stock, to, &f, from(0.11, 0.04), None, from(0.0, 0.05)[2]);
                let mut with = pistol();
                with.object("Muzzle", None, [0.13, 0.0, 0.035], None, None);
                with.object("sight.001", None, [-0.03, 0.0, 0.06], None, None);
                let mut with = read(&with.bytes())?;
                with.stand(&stock, to)?;
                with.load(&stock, to, None)?;
                let f2 = files(&stock, to, &with.gun, &[names.clone(), names.clone()], &mut with.left)?;
                wrong.extend(places::tests::wrong(&stock, to, &f2, from(0.13, 0.035), Some(from(-0.03, 0.06)), from(0.0, 0.05)[2]).1);
                ensure!(wrong.is_empty(), "{n} places, and wrong are {}", wrong.join("; "));
                // each part draws its own triangles and no others: a box has 12, and a speck one or a few
                let boxes = |n: usize| n * 12;
                for suffix in FILES {
                    let (mut frames, mut kinds) = (0, BTreeSet::new());
                    for (part, ..) in stock.placed(to, suffix)? {
                        let (ext, _) = &stock.files[&format!("{part}{suffix}")];
                        let Some(d) = f.get(&format!("{MODELS}/{part}{suffix}.{ext}")) else { continue };
                        // the parts that move have room for a mesh added, so their first block is longer than the stock one
                        let (virt, d) = crate::modpack::sized(d).context("not a sized file")?;
                        let n: usize = crate::model::drawables(d, virt as usize)?.iter().flat_map(|d| &d.geometries).map(|g| g.indices.len() / 3).max().unwrap_or(0);
                        let moves = moving.iter().find(|k| is_kind(to, part, k)).copied();
                        let of = match role(to, part) {
                            Some(Role::Gun) => boxes(4 - moving.len() - own_mag as usize),
                            Some(Role::Magazine) => boxes(1),
                            _ if moves.is_some() => boxes(1),
                            _ => 0,
                        };
                        frames += (role(to, part) == Some(Role::Gun)) as usize;
                        kinds.extend(moves);
                        ensure!(if of == 0 { n < 12 } else { n == of }, "{part}{suffix} has {n} triangles, and {of} are meant");
                    }
                    ensure!(frames > 0 && kinds.len() == moving.len(), "{to}{suffix} draws {frames} bodies and {kinds:?}");
                }
                // the magazine is as far from the trigger as in the .glb
                if own_mag {
                    for (part, _, _, seat) in stock.placed(to, FILES[0])?.into_iter().filter(|p| role(to, p.0) == Some(Role::Magazine)) {
                        let d = f.get(&format!("{MODELS}/{part}{}.{}", FILES[0], stock.files[&format!("{part}{}", FILES[0])].0)).context("no magazine")?;
                        let (virt, d) = crate::modpack::sized(d).context("not a sized file")?;
                        let back = seat.and_then(|s| yft::inverse(&s.0[0])).context("the magazine has no place")?;
                        let drawn = crate::model::drawables(d, virt as usize)?;
                        let is = around(drawn.iter().flat_map(|d| &d.geometries).filter(|g| g.indices.len() >= 36).flat_map(|g| &g.positions).map(|p| place(&back, *p))).map(middle).context("no magazine")?;
                        let meant = [at[0] - 0.04, 0.0, at[2] - 0.06];
                        ensure!((0..3).all(|k| (is[k] - meant[k]).abs() < 0.001), "{part} is at {is:.4?} and not at {meant:.4?}");
                    }
                }
                let (all, mag) = stock.around(to)?;
                let m = Measure::of(all, mag, Some(at));
                let same = m.warnings(&m, to);
                println!("{to}: hand {}", hand.map_or("nowhere".into(), |h| from_trigger(h, at)));
                println!("{to}: {:.3?}, magazine {:.3?}, moving {moving:?}, warnings {warnings:?}, left {:?}", m.size, m.magazine, own.left);
                ensure!(same.is_empty(), "the stock gun itself gets {same:?}");
                Ok(())
            };
            if let Err(e) = one() {
                bad.push(format!("{to}: {e:#}"));
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
