//! Vehicles: the paint colour of a vehicle fragment, from the vehicle's own metadata (docs/FORMAT.md,
//! "A vehicle's colour and wheels").
//!
//! packs.rpf's `packs/base/data/vehicles/vehicle_metadata.rpf` has a folder a vehicle, and its
//! `vehicleinfo.zmt` is a PSO resource whose objects include the vehicle's recipes: each holds the
//! vehicle's joaat (member 0xFB1F80FF), the parts it is built of, and joaat("colour"), a u32 whose bytes
//! are red, green, blue and alpha. The first recipe's colour becomes the base colour factor of the
//! materials whose shader names no diffuse texture (the paint shaders). When it is 0xFFFF00FF
//! (magenta: the first recipe of 22 vehicles, every recipe of 16 of them), whose meaning was not
//! found, the vehicle is not painted.
//!
//! shortcut: no wheels. The recipes name a rim and a tyre of vehicles_wheels.rpf, but those are
//! generic models that the game sizes through their bones from values vicerpf does not decode (no
//! single scale of them fits every vehicle's wheel arches); write them once those sizes are known.

use crate::model::Drawable;
use anyhow::{ensure, Context, Result};
use std::path::Path;
use vicerpf_core::{exe::Exe, hash, platform::Platform, rpf::Archive};

/// joaat("colour"): a recipe's colour.
const COLOUR: u32 = 0x5BDC_13E3;
/// The member of a recipe that holds the joaat of its vehicle's name.
const VEHICLE: u32 = 0xFB1F_80FF;
/// Magenta: the first recipe's colour of 22 vehicles, not painted (what it stands for was not found).
const UNSET: u32 = 0xFFFF_00FF;
/// The texture hash a shader names when it has no texture (docs/FORMAT.md, "Models").
const NO_TEXTURE: u64 = 0x5D7A_3A87_CC19_967D;

/// The vehicle a fragment entry is a model of: `picador` for `picador.zft`, `picador_mid.zft` and
/// `picador_hi.zft` (each of the 327 vehicles has these three).
fn vehicle_of<'a>(pf: &Platform, name: &'a str) -> Option<&'a str> {
    let stem = name.rsplit('/').next()?.strip_suffix(pf.ext("ft").as_str())?;
    Some(stem.strip_suffix("_hi").or_else(|| stem.strip_suffix("_mid")).unwrap_or(stem))
}

/// The colour, as its four bytes (red, green, blue, alpha), of the first recipe of the vehicle whose
/// name has the joaat `vehicle`, in a PSO resource; None when that colour is magenta. A recipe is an
/// object of a structure with a u32 (PSO type 21) member `COLOUR` and a name hash (type 74) member
/// `VEHICLE`; the objects of a structure lie in the regions of its kind, in the order of the root's
/// list (327 of 327 files).
pub fn colour(d: &[u8], vehicle: u32) -> Result<Option<[u8; 4]>> {
    ensure!(d.get(0x10..0x14) == Some(b"0DRP"), "not a PSO resource");
    let u16_ = |o: usize| -> Result<usize> { Ok(u16::from_le_bytes(d.get(o..o + 2).context("PSO: read past the end")?.try_into()?) as usize) };
    let u32_ = |o: usize| -> Result<u32> { Ok(u32::from_le_bytes(d.get(o..o + 4).context("PSO: read past the end")?.try_into()?)) };
    let ptr = |o: usize| -> Result<usize> {
        let p = u64::from_le_bytes(d.get(o..o + 8).context("PSO: read past the end")?.try_into()?);
        ensure!((0x5000_0000..0x5000_0000 + d.len() as u64).contains(&p), "PSO: pointer 0x{p:x} out of the resource");
        Ok((p - 0x5000_0000) as usize)
    };
    // structure schemas, 32 bytes each: { u64 name, 8 bytes, u64 members, u32 size, u16, u16 count };
    // members, 16 bytes each: { u32 name, u32 offset, u8 type, ... }
    let mut recipes = Vec::new();
    let schemas = ptr(0x28)?;
    for s in (0..u16_(0x48)?).map(|i| schemas + 32 * i) {
        let (members, size, n) = (ptr(s + 16)?, u32_(s + 24)? as usize, u16_(s + 30)?);
        let find = |name: u32, ty: u8| (0..n).map(|k| members + 16 * k).find(|&m| u32_(m).ok() == Some(name) && d.get(m + 8) == Some(&ty));
        if let (Some(c), Some(v), true) = (find(COLOUR, 21), find(VEHICLE, 74), size > 0) {
            recipes.push((u32_(s)?, size, u32_(c + 4)? as usize, u32_(v + 4)? as usize));
        }
    }
    // regions, 16 bytes each: { u32 kind (the low 32 bits of a structure's name), u32 bytes, u64 pointer }
    let regions = ptr(0x38)?;
    for r in (0..u16_(0x4C)?).map(|i| regions + 16 * i) {
        let (kind, bytes) = (u32_(r)?, u32_(r + 4)? as usize);
        for &(_, size, c, v) in recipes.iter().filter(|x| x.0 == kind) {
            let at = ptr(r + 8)?;
            for o in (0..bytes / size).map(|j| at + j * size) {
                if u32_(o + v)? == vehicle {
                    return Ok(Some(u32_(o + c)?).filter(|&c| c != UNSET).map(u32::to_le_bytes));
                }
            }
        }
    }
    Ok(None)
}

/// The glTF binary `glb` of `ds` with `rgba` as the base colour factor of every material whose shader
/// names no diffuse texture. The four bytes are taken as linear values, which is what glTF's factor is
/// (the recipes' colours are dark: their brightest channel's median is 30 of 255, against 102 and 123
/// in the palettes the same member `colour` holds, as linear values of such colours would be; not
/// checked against the executable).
pub fn paint(glb: &[u8], ds: &[Drawable], rgba: [u8; 4]) -> Result<Vec<u8>> {
    ensure!(glb.len() >= 20 && glb.starts_with(b"glTF"), "not glTF binary");
    let n = u32::from_le_bytes(glb[12..16].try_into()?) as usize;
    // the factor goes into the JSON text: parsing it and writing it again would move other numbers by
    // their last digit (serde_json's parser does not round every float exactly)
    let mut js = std::str::from_utf8(glb.get(20..20 + n).context("glTF: JSON chunk cut short")?)?.trim_end().to_string();
    let factor = format!("\"baseColorFactor\":[{:?},{:?},{:?},{:?}],", rgba[0] as f64 / 255.0, rgba[1] as f64 / 255.0, rgba[2] as f64 / 255.0, rgba[3] as f64 / 255.0);
    for (di, d) in ds.iter().enumerate() {
        for si in (0..d.diffuse.len()).filter(|&si| d.diffuse[si] == Some(NO_TEXTURE)) {
            // model::glb names a material after its drawable and shader
            let name = format!("\"name\":\"drawable{di}_shader{si}\"");
            let at = js.find(&name).and_then(|at| Some(at + js[at..].find("\"pbrMetallicRoughness\":{")? + 24));
            js.insert_str(at.with_context(|| format!("glTF: no material drawable{di}_shader{si}"))?, &factor);
        }
    }
    let mut js = js.into_bytes();
    while js.len() % 4 != 0 {
        js.push(b' ');
    }
    let bin = &glb[20 + n..];
    let total = 20 + js.len() + bin.len();
    ensure!(total <= u32::MAX as usize, "the model is over 4 GiB");
    Ok([b"glTF", &2u32.to_le_bytes()[..], &(total as u32).to_le_bytes(), &(js.len() as u32).to_le_bytes(), b"JSON", &js, bin].concat())
}

/// vehicle_metadata.rpf, opened once a process (None when the package has none).
static METADATA: std::sync::Mutex<Option<Option<Archive>>> = std::sync::Mutex::new(None);

fn open_metadata(exe: &Exe, game: &Path) -> Result<Option<Archive>> {
    let packs = Archive::open(exe, &game.join("packs.rpf"))?;
    let name = hash::name64("packs/base/data/vehicles/vehicle_metadata");
    packs.entries.iter().find(|e| e.name == name && packs.is_archive(e)).map(|e| packs.nested(exe, e, "vehicle_metadata.rpf")).transpose()
}

/// The decoded `<vehicle>/vehicleinfo.zmt` of vehicle_metadata.rpf, when the package has one.
fn metadata(exe: &Exe, game: &Path, vehicle: &str) -> Result<Option<Vec<u8>>> {
    let mut m = METADATA.lock().unwrap();
    if m.is_none() {
        *m = Some(open_metadata(exe, game).map_err(|err| eprintln!("vehicle metadata: {err:#}")).ok().flatten());
    }
    let Some(Some(a)) = m.as_ref() else { return Ok(None) };
    let name = hash::name64(&format!("{vehicle}/vehicleinfo"));
    a.entries.iter().find(|e| e.name == name).map(|e| a.read(exe, e)).transpose()
}

/// For `convert`: the glTF binary of a fragment entry `name` (its drawables `ds`) with the paint colour
/// of its vehicle, when the package's vehicle metadata has one; else `glb` as it is.
pub fn painted(exe: &Exe, game: &Path, name: &str, ds: &[Drawable], glb: Vec<u8>) -> Vec<u8> {
    let Some(vehicle) = vehicle_of(exe.platform, name) else { return glb };
    if !ds.iter().any(|d| d.diffuse.contains(&Some(NO_TEXTURE))) {
        return glb;
    }
    let got = metadata(exe, game, vehicle).and_then(|d| d.map_or(Ok(None), |d| colour(&d, hash::joaat(vehicle))));
    match got.and_then(|c| c.map(|c| paint(&glb, ds, c)).transpose()) {
        Ok(Some(painted)) => painted,
        Ok(None) => glb,
        Err(err) => {
            eprintln!("{name}: vehicle colour: {err:#}");
            glb
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use vicerpf_core::platform::XBOX_SERIES;

    fn put(d: &mut [u8], o: usize, b: &[u8]) {
        d[o..o + b.len()].copy_from_slice(b);
    }

    /// A PSO resource built by hand: a recipe structure (size 0x10: vehicle at +4, colour at +8) and
    /// a structure without a colour; two regions of recipes. The vehicle's first recipe gives the
    /// colour, none when it is magenta (not the next recipe's); another vehicle's recipe and the other
    /// structure's objects are not read; a vehicle without a recipe has none.
    #[test]
    fn a_recipe_gives_the_vehicle_colour() {
        let v = |o: usize| (0x5000_0000 + o as u64).to_le_bytes();
        let mut d = vec![0u8; 0x200];
        put(&mut d, 0x10, b"0DRP");
        put(&mut d, 0x28, &v(0x60)); // schemas
        put(&mut d, 0x48, &2u16.to_le_bytes());
        put(&mut d, 0x38, &v(0xA0)); // regions
        put(&mut d, 0x4C, &3u16.to_le_bytes());
        put(&mut d, 0x60, &0x1111_2222_AAAA_0001u64.to_le_bytes()); // the recipe structure
        put(&mut d, 0x70, &v(0xE0));
        put(&mut d, 0x78, &0x10u32.to_le_bytes());
        put(&mut d, 0x7E, &2u16.to_le_bytes());
        put(&mut d, 0x80, &0x3333_4444_BBBB_0002u64.to_le_bytes()); // another, with a colour of another type
        put(&mut d, 0x90, &v(0x100));
        put(&mut d, 0x98, &0x10u32.to_le_bytes());
        put(&mut d, 0x9E, &2u16.to_le_bytes());
        for (m, name, off, ty) in [(0xE0, VEHICLE, 4u32, 74u8), (0xF0, COLOUR, 8, 21), (0x100, VEHICLE, 4, 74), (0x110, COLOUR, 8, 74)] {
            put(&mut d, m, &name.to_le_bytes());
            put(&mut d, m + 4, &off.to_le_bytes());
            d[m + 8] = ty;
        }
        let car = hash::joaat("car");
        for (r, kind, at, objects) in [(0xA0, 0xBBBB_0002u32, 0x120, vec![(car, 0xFF00_00FF)]), (0xB0, 0xAAAA_0001, 0x140, vec![(7, 0xFF11_2233), (car, 0xFF44_5566), (car, UNSET)]), (0xC0, 0xAAAA_0001, 0x180, vec![(car, 0xFF77_8899), (9, UNSET), (9, 0xFF00_00AA)])] {
            put(&mut d, r, &kind.to_le_bytes());
            put(&mut d, r + 4, &(0x10 * objects.len() as u32).to_le_bytes());
            put(&mut d, r + 8, &v(at));
            for (i, (veh, col)) in objects.iter().enumerate() {
                put(&mut d, at + 0x10 * i + 4, &veh.to_le_bytes());
                put(&mut d, at + 0x10 * i + 8, &col.to_le_bytes());
            }
        }
        assert_eq!(colour(&d, car).unwrap(), Some([0x66, 0x55, 0x44, 0xFF]));
        assert_eq!(colour(&d, 7).unwrap(), Some([0x33, 0x22, 0x11, 0xFF]));
        assert_eq!(colour(&d, 8).unwrap(), None);
        assert_eq!(colour(&d, 9).unwrap(), None); // a magenta first recipe: not painted
        put(&mut d, 0x38, &v(0x1000)); // a pointer out of the resource
        assert!(colour(&d, car).is_err());
        assert!(colour(&d[..0x10], car).is_err());
    }

    /// The paint goes on the materials whose shader names no texture, and the glTF binary stays whole.
    #[test]
    fn paint_colours_the_materials_without_a_texture() {
        let geometry = |shader| crate::model::Geometry { positions: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], uvs: None, normals: Vec::new(), indices: vec![0, 1, 2], shader, joints: Vec::new(), weights: Vec::new() };
        let ds = [Drawable { geometries: vec![geometry(0), geometry(1), geometry(2)], diffuse: vec![Some(NO_TEXTURE), Some(5), None], bones: Vec::new(), name: String::new() }];
        let glb = crate::model::glb("car", &ds, &mut |_| None).unwrap();
        let out = paint(&glb, &ds, [51, 102, 0, 255]).unwrap();
        assert_eq!(u32::from_le_bytes(out[8..12].try_into().unwrap()) as usize, out.len());
        let n = u32::from_le_bytes(out[12..16].try_into().unwrap()) as usize;
        assert_eq!(n % 4, 0);
        let doc: Value = serde_json::from_slice(&out[20..20 + n]).unwrap();
        let factors: Vec<&Value> = doc["materials"].as_array().unwrap().iter().map(|m| &m["pbrMetallicRoughness"]["baseColorFactor"]).collect();
        assert_eq!(factors, [&serde_json::json!([0.2, 0.4, 0.0, 1.0]), &Value::Null, &Value::Null]);
        let old = u32::from_le_bytes(glb[12..16].try_into().unwrap()) as usize;
        assert_eq!(&out[20 + n..], &glb[20 + old..]); // the binary chunk as it was
        let text = String::from_utf8(out[20..20 + n].to_vec()).unwrap().replace("\"baseColorFactor\":[0.2,0.4,0.0,1.0],", "");
        assert_eq!(text.trim_end(), String::from_utf8(glb[20..20 + old].to_vec()).unwrap().trim_end()); // and nothing else changed
        assert!(paint(&glb, &[Drawable { geometries: Vec::new(), diffuse: vec![None, None, None, Some(NO_TEXTURE)], bones: Vec::new(), name: String::new() }], [0; 4]).is_err());
    }

    #[test]
    fn a_fragment_names_its_vehicle() {
        assert_eq!(vehicle_of(&XBOX_SERIES, "picador_hi.zft"), Some("picador"));
        assert_eq!(vehicle_of(&XBOX_SERIES, "a/b/picador.zft"), Some("picador"));
        assert_eq!(vehicle_of(&XBOX_SERIES, "picador_mid.zft"), Some("picador"));
        assert_eq!(vehicle_of(&XBOX_SERIES, "picador_hi.zdr"), None);
    }
}
