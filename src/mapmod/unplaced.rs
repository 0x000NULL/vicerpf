//! A GTA V mod that only changes a prop or a building: it has the model, and no map that says where that stands. Each such
//! model becomes a new one in a row at the spot, and no model of GTA VI changes.

use super::{Archetype, Box3, FURTHEST, Mod, Piece, SEEN, Stand, faces, first, plus, put, some};
use crate::{bound, carbody, gta5, pedmod, place, ydr, yft, zbn};
use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;
use vicerpf_core::hash::joaat;

/// The most models of a mod that go in, the first by name.
const MOST: usize = 20;
/// The longest a row may be, in metres, and the room between two models.
const LONGEST: f32 = 200.0;
const ROOM: f32 = 2.0;
/// A model is seen from this many times its own size, up to so many metres.
const TIMES: f32 = 10.0;
const FAR_ENOUGH: f32 = 500.0;
/// How far the middle of a collision file may be outside the model it is for, in metres.
const BESIDE: f32 = 1.0;
/// How far in front of the first model the place to go to is, in metres.
const BEFORE: f32 = 3.5;

/// The names of the models that no map of a mod places.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct InARow {
    /// those in the row, in the order they stand in
    pub stand: Vec<String>,
    /// those that the row has no room for
    pub no_room: Vec<String>,
    /// those that do not read, show nothing or are parts of a car
    pub left_out: Vec<String>,
}

impl InARow {
    /// Adds the names to what `--json` gives. Its `left_out` is how much was left out of the models, by reason.
    pub(super) fn tell(&self, made: &mut serde_json::Value) {
        for (key, names) in [("in_a_row", &self.stand), ("no_room", &self.no_room), ("models_left_out", &self.left_out)] {
            made[key] = serde_json::json!(names);
        }
    }
}

/// What of the mod goes in the row.
pub(super) struct Row {
    pub stands: Vec<Stand>,
    pub names: InARow,
    pub notes: Vec<String>,
    /// whether collision of the mod has no place
    pub lost: bool,
}

/// Whether the `.yft` of these bytes is an object that can break: it reads, and it is no vehicle, no part of one and no ped.
pub(crate) fn an_object(d: &[u8], stem: &str) -> bool {
    let skeleton = || yft::bones(d).is_ok_and(|b| b.iter().any(|b| b.name.to_ascii_uppercase().starts_with("SKEL_")));
    matches!(carbody::by_wheels(d), Ok(None)) && !skeleton()
        && ydr::read_prop(d, stem).is_ok_and(|m| !m.shaders.iter().flatten().any(|s| yft::of_a_car(s.name)))
}

/// Whether this is the name of a model for far away: `x_lod`, `x_slod`, `x_slod2`.
pub(crate) fn far(stem: &str) -> bool {
    let plain = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    plain.ends_with("_lod") || plain.ends_with("_slod")
}

/// Stops at a mod of a car, a ped or a gun: its models are no props. `folder` is the mod's.
fn no_other_kind(m: &Mod, folder: &Path) -> Result<()> {
    let is = |path: &Path, ext: &str| path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext));
    let mut models: Vec<_> = m.models.values().collect();
    models.sort();
    if let Some((stem, _)) = models.iter().find(|(s, p)| s.starts_with("w_") && is(p, "ydr")) {
        bail!("{stem}.ydr is a gun: vicerpf gta5 weapon puts one in the game");
    }
    const PED: &str = "is a ped: vicerpf gta5 addon-ped adds one to the game";
    for (stem, path) in models.iter().filter(|x| is(&x.1, "yft")) {
        let d = std::fs::read(path)?;
        let about = || format!("{stem}.yft can't be looked at, so it is not clear whether it is a car, a ped or an object");
        if carbody::by_wheels(&d).with_context(about)?.is_some() {
            bail!("{stem}.yft is a vehicle: vicerpf gta5 addon adds one to the game");
        }
        if yft::bones(&d).with_context(about)?.iter().any(|b| b.name.to_ascii_uppercase().starts_with("SKEL_")) {
            bail!("{stem}.yft {PED}");
        }
    }
    if !m.others.is_empty() {
        let name = folder.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        // a .ydd alone can be models of a building too: a ped has pieces or a skeleton
        let ped = |p: &pedmod::Found| p.body && (p.pieces || p.yft.is_some() || p.ymt.is_some());
        if let Some(p) = pedmod::peds(&gta5::walk(folder)?.0, &name).into_iter().find(ped) {
            bail!("{} {PED}", p.name);
        }
    }
    Ok(())
}

/// The box around what `model` shows.
fn size(model: &ydr::Model) -> Option<Box3> {
    let corners = model.drawable.geometries.iter().flat_map(faces).flatten();
    let b = corners.fold(place::NOTHING, |b, p| place::join(b, (p, p)));
    (0..3).all(|k| b.0[k] <= b.1[k] && b.0[k].abs() < 1e6 && b.1[k].abs() < 1e6).then_some(b)
}

/// The archetype of the mod that shows `model`: the one of its name, else the first by number.
fn archetype(m: &Mod, model: u32) -> Option<&Archetype> {
    m.types.values().filter(|a| a.interior.is_none() && m.shows(a.name) == model).min_by_key(|a| (a.name != model, a.name))
}

/// Where to go to see the first model of a row, made of `pieces`: in front of it, whichever way the row is turned.
pub(super) fn in_front(pieces: &[Piece], first: &Stand, spot: &place::Spot) -> [f32; 3] {
    let b = pieces.iter().fold(place::NOTHING, |b, p| place::join(b, (plus(p.bounds.0, p.offset), plus(p.bounds.1, p.offset))));
    let to = put(first, spot, [(b.0[0] + b.1[0]) / 2.0, b.0[1] - BEFORE, b.0[2]]);
    // 0.0 is added so that no -0 is written
    [to[0].round() + 0.0, to[1].round() + 0.0, spot.at[2].ceil() + 0.0]
}

/// Gives each collision file of the mod to the model that it is for and lies in, and takes the others out of `m`. Gives the
/// names of those that are for a model which is left out, then of those that nothing places: such a file is often for a
/// whole block of GTA V, and nothing says where that is from the model.
fn collision(m: &mut Mod, boxes: &BTreeMap<u32, Box3>) -> [Vec<String>; 2] {
    let physics = |models: &mut dyn Iterator<Item = u32>| -> HashSet<u32> { models.filter_map(|h| archetype(m, h)).map(|a| a.physics).filter(|&h| h != 0).collect() };
    let mut named = physics(&mut boxes.keys().copied());
    let mut gone = physics(&mut m.models.keys().copied().filter(|h| !boxes.contains_key(h)));
    named.extend(m.physics.values());
    gone.extend(m.models.keys().filter(|h| !boxes.contains_key(h)));
    let (mut without, mut lost) = (Vec::new(), Vec::new());
    for (stem, path) in std::mem::take(&mut m.collision) {
        let hash = joaat(&stem);
        let only = if boxes.len() == 1 { boxes.keys().next() } else { None };
        let model = boxes.get_key_value(&hash).map(|x| x.0).or(only).filter(|h| !m.physics.contains_key(*h));
        let fits = |b: &Box3| {
            let g = std::fs::read(&path).map_err(anyhow::Error::from).and_then(|d| zbn::reaches(&d, &bound::IDENTITY));
            g.is_ok_and(|g| (0..3).all(|k| (b.0[k] - BESIDE..=b.1[k] + BESIDE).contains(&((g.0[k] + g.1[k]) / 2.0))))
        };
        if named.contains(&hash) {
            m.collision.insert(stem, path);
        } else if gone.contains(&hash) {
            without.push(format!("{stem}.ybn"));
        } else if let Some(model) = model.filter(|h| fits(&boxes[*h])) {
            m.physics.insert(*model, hash);
            m.collision.insert(stem, path);
        } else {
            lost.push(format!("{stem}.ybn"));
        }
    }
    [without, lost]
}

/// The models `idle`, which no map of the mod places, in a row along the x axis. The middle of the first is at the zero point,
/// and the lowest of each is at height 0. Those of `empty` show nothing, each with why.
pub(super) fn row(m: &mut Mod, folder: &Path, idle: &[String], empty: &[(String, String)]) -> Result<Row> {
    no_other_kind(m, folder)?;
    if let Some(a) = m.types.values().find(|a| a.interior.is_some()) {
        let name = m.names.get(&a.name).cloned().unwrap_or_else(|| format!("0x{:08X}", a.name));
        bail!("it has the interior {name}, and no .ymap or .ymap.xml file that says where that stands");
    }
    let (mut l, mut notes, mut parts) = (Vec::new(), Vec::new(), Vec::new());
    let mut idle = idle.to_vec();
    idle.sort();
    let (distant, near): (Vec<String>, Vec<String>) = idle.into_iter().partition(|s| far(s));
    ensure!(!near.is_empty(), "it only has models for far away, and not the ones for close by: {}", some(&distant));
    let (mut more, mut long, mut left_out) = (Vec::new(), 0.0, Vec::new());
    for stem in near {
        if let Some((_, why)) = empty.iter().find(|x| x.0 == stem) {
            notes.push(format!("{stem} is left out, because nothing of it can be shown: {why}"));
            left_out.push(stem);
            continue;
        }
        if l.len() == MOST {
            more.push(stem);
            continue;
        }
        let (hash, path) = (joaat(&stem), m.models[&joaat(&stem)].1.clone());
        let model = match std::fs::read(&path).map_err(anyhow::Error::from).and_then(|d| ydr::read_prop(&d, &stem)) {
            Ok(x) => x,
            Err(e) => {
                notes.push(format!("{stem} does not read, so it is left out: {e:#}"));
                left_out.push(stem);
                continue;
            }
        };
        let breaks = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("yft"));
        match size(&model) {
            Some(b) if !breaks || !model.shaders.iter().flatten().any(|s| yft::of_a_car(s.name)) => {
                let wide = b.1[0] - b.0[0];
                let to = if l.is_empty() { wide } else { long + ROOM + wide };
                if l.is_empty() || to <= LONGEST {
                    long = to;
                    l.push((stem, hash, b));
                } else {
                    more.push(stem);
                }
            }
            Some(_) => parts.push(stem),
            None => {
                notes.push(format!("{stem} shows nothing, so it is left out"));
                left_out.push(stem);
            }
        }
    }
    if !parts.is_empty() {
        notes.push(format!("these look like parts of a car, so they are left out: {}", some(&parts)));
        left_out.extend(parts);
    }
    ensure!(!l.is_empty(), "no model of it can stand on its own. {}", notes.join(". "));

    let mut stands = Vec::new();
    let mut end: Option<f32> = None;
    for (_, hash, b) in &l {
        let middle: [f32; 3] = std::array::from_fn(|k| (b.0[k] + b.1[k]) / 2.0);
        let half = plus(b.1, middle.map(|c| 0.0 - c));
        let x = end.map_or(0.0, |e| e + ROOM + half[0]);
        end = Some(x + half[0]);
        let a = archetype(m, *hash);
        let seen = (TIMES * half.iter().map(|c| c * c).sum::<f32>().sqrt()).min(FAR_ENOUGH);
        stands.push(Stand {
            model: *hash,
            archetype: a.map_or(*hash, |a| a.name),
            position: [x - middle[0], 0.0 - middle[1], 0.0 - b.0[2]],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 2],
            lod: [seen, SEEN, a.map_or(0.0, |a| a.lod)].into_iter().fold(0.0, f32::max).min(FURTHEST),
        });
    }
    let names: Vec<String> = l.iter().map(|x| x.0.clone()).collect();
    notes.insert(0, match &names[..] {
        [one] => format!("no map of the mod says where {one} stands, so it is a new model at your spot. GTA VI's own models stay as they are"),
        _ => format!("no map of the mod says where these stand, so each is a new model at your spot, next to each other: {}. GTA VI's own models stay as they are", first(&names, MOST)),
    });
    if names.len() > 1 {
        notes.push(format!("only {} is sure to stand on the ground. The others are at the same height, so on a slope they can be above the ground or in it", names[0]));
    }
    if !more.is_empty() {
        notes.push(format!("a row has {MOST} models and {LONGEST:.0} m at most, so there is no room for these: {}. Leave some of the others out with --skip <file> to get them", first(&more, super::MOST_NAMED)));
    }
    if !distant.is_empty() {
        notes.push(format!("these are for far away, so they are left out: {}", some(&distant)));
    }
    if !m.others.is_empty() {
        let l: BTreeSet<String> = m.others.values().cloned().collect();
        notes.push(format!("a .ydd has more than one model in it and can't be converted yet, so these are left out: {}", some(&l.into_iter().collect::<Vec<_>>())));
    }
    notes.push("a game has room for one map made with vicerpf, and this counts as one. Uninstall an earlier one first".into());
    let [without, lost] = collision(m, &l.iter().map(|x| (x.1, x.2)).collect());
    if !without.is_empty() {
        notes.push(format!("this collision is left out with the models that it is for: {}", some(&without)));
    }
    if !lost.is_empty() {
        notes.push(format!("this collision is left out, because nothing says which model it is for, so you may walk or fall through one: {}", some(&lost)));
    }
    Ok(Row { stands, names: InARow { stand: names, no_room: more, left_out }, notes, lost: !lost.is_empty() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mapmod::{Ask, addon, idle};
    use crate::{ytd, ydr::tests::a_ydr, yft::tests::{only_bones, see_through_in_part}, zbn::tests::box_at};
    use std::path::PathBuf;

    /// A new folder of these files.
    fn folder(name: &str, files: &[(&str, Vec<u8>)]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("vicerpf-unplaced-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&d);
        for (f, b) in files {
            let p = d.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b).unwrap();
        }
        d
    }

    /// What `row` makes of a mod of these files, the mod after it, and the folder's removal.
    fn of(name: &str, files: &[(&str, Vec<u8>)]) -> (Result<Row>, Mod) {
        let d = folder(name, files);
        let mut m = Mod::read(&d, &[]).unwrap();
        let l: Vec<String> = idle(&m).into_iter().map(String::from).collect();
        let r = row(&mut m, &d, &l, &[]);
        std::fs::remove_dir_all(&d).unwrap();
        (r, m)
    }

    fn why(name: &str, files: &[(&str, Vec<u8>)]) -> String {
        format!("{:#}", of(name, files).0.err().unwrap())
    }

    /// `d` with each run of the bytes `a` changed to `b`, which are as many.
    fn changed(d: &[u8], version: u32, of: &[(&[u8], &[u8])]) -> Vec<u8> {
        let (mut v, p) = ytd::blocks(d).unwrap();
        for (a, b) in of {
            let at: Vec<usize> = (0..=v.len() - a.len()).filter(|&i| v[i..].starts_with(a)).collect();
            assert!(!at.is_empty() && a.len() == b.len());
            at.iter().for_each(|&i| v[i..i + b.len()].copy_from_slice(b));
        }
        ytd::resource(version, v, p)
    }

    /// The model of `a_ydr`, which is 2 m wide, as wide as `x`.
    fn wide(x: f32) -> Vec<u8> {
        let corner = |x: f32| [x, 3.0, 32.0].map(f32::to_le_bytes).concat();
        changed(&a_ydr(), ydr::YDR, &[(&corner(2.0), &corner(x))])
    }

    /// The model of `a_ydr`, all of glass: both of its shaders say that they are see-through.
    fn glass() -> Vec<u8> {
        let shader = |bucket: u8| [&[0x50, 0, 0, 0, 0][..], &[0; 8], &[3, bucket]].concat();
        changed(&a_ydr(), ydr::YDR, &[(&shader(0), &shader(2))])
    }

    /// A `.yft` that is no vehicle: no wheels, and the shader `shader`.
    fn breaks(shader: &str) -> Vec<u8> {
        changed(&see_through_in_part(), yft::YFT, &[(b"wheel_", b"board_"), (&joaat("vehicle_paint1").to_le_bytes(), &joaat(shader).to_le_bytes())])
    }

    fn close(a: [f32; 3], b: [f32; 3]) {
        assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-3), "{a:?} is not {b:?}");
    }

    #[test]
    fn a_car_a_ped_and_a_gun_are_no_props() {
        let bones = |l: &[&str]| only_bones(&l.iter().map(|n| (*n, -1, [0.0; 3])).collect::<Vec<_>>());
        let car = bones(&["chassis", "wheel_lf", "wheel_rf", "wheel_lr", "wheel_rr"]);
        let e = why("car", &[("sultan.yft", car.clone()), ("sultan_hi.yft", car.clone())]);
        assert!(e.contains("sultan.yft is a vehicle") && e.contains("vicerpf gta5 addon adds"), "{e}");
        // also with a prop beside it
        let e = why("both", &[("bench.ydr", a_ydr()), ("sultan.yft", car)]);
        assert!(e.contains("is a vehicle"), "{e}");
        let e = why("ped", &[("a_m_y_skater_01.yft", bones(&["SKEL_ROOT", "SKEL_Pelvis"]))]);
        assert!(e.contains("a_m_y_skater_01.yft is a ped") && e.contains("vicerpf gta5 addon-ped"), "{e}");
        let e = why("pieces", &[("bench.ydr", a_ydr()), ("player_one/uppr_000_u.ydd", vec![1])]);
        assert!(e.contains("player_one is a ped"), "{e}");
        let e = why("gun", &[("w_pi_pistol.ydr", a_ydr()), ("w_pi_pistol_mag1.ydr", a_ydr())]);
        assert!(e.contains("is a gun") && e.contains("vicerpf gta5 weapon"), "{e}");
        let e = why("odd", &[("bench.ydr", a_ydr()), ("gate.yft", b"RSC7".to_vec())]);
        assert!(e.contains("gate.yft can't be looked at"), "{e}");
    }

    #[test]
    fn a_ydd_of_a_building_is_no_ped() {
        let (r, _) = of("ydd", &[("bench.ydr", a_ydr()), ("town_children.ydd", vec![1])]);
        let r = r.unwrap();
        assert_eq!(r.names.stand, ["bench"]);
        assert!(r.notes.iter().any(|n| n.contains(".ydd") && n.ends_with("town_children.ydd")), "{:?}", r.notes);
    }

    #[test]
    fn the_versions_of_one_model_are_one() {
        let (r, _) = of("one", &["bench", "bench_hi", "bench_lod", "bench_slod2"].map(|n| (format!("{n}.ydr"), a_ydr())).each_ref().map(|x| (x.0.as_str(), x.1.clone())));
        let r = r.unwrap();
        assert_eq!((r.names.stand, r.stands.len(), r.lost), (vec!["bench".to_string()], 1, false));
        // the model is from 0, 0, 16 to 2, 3, 32
        close(r.stands[0].position, [-1.0, -1.5, -16.0]);
        assert!((r.stands[0].lod - 10.0 * (1.0f32 + 2.25 + 64.0).sqrt()).abs() < 0.1, "{}", r.stands[0].lod);
        assert!(r.notes[0].contains("new model") && !r.notes.iter().any(|n| n.contains("replace") || n.contains("is sure to")), "{:?}", r.notes);
        assert!(r.notes.iter().any(|n| n.contains("far away") && n.contains("bench_lod, bench_slod2")), "{:?}", r.notes);
        assert!(r.notes.iter().any(|n| n.contains("Uninstall an earlier one")), "{:?}", r.notes);
        let e = why("lods", &[("bench_lod.ydr", a_ydr())]);
        assert!(e.contains("only has models for far away") && e.contains("bench_lod"), "{e}");
        assert!(["a_lod", "a_slod", "a_slod3", "a_lod1"].iter().all(|n| far(n)) && ["explode", "a_lodge", "lod", "a_2"].iter().all(|n| !far(n)));
    }

    #[test]
    fn a_row_has_room_and_an_end() {
        let (r, _) = of("row", &[("b.ydr", wide(10.0)), ("a.ydr", a_ydr()), ("c.ydr", a_ydr())]);
        let r = r.unwrap();
        assert_eq!(r.names.stand, ["a", "b", "c"]);
        // 2, 10 and 2 m wide with 2 m between: the middles are at 0, 8 and 16
        for (s, x) in r.stands.iter().zip([-1.0, 3.0, 15.0]) {
            close(s.position, [x, -1.5, -16.0]);
        }
        assert!(r.notes.iter().any(|n| n.starts_with("only a is sure to stand on the ground")), "{:?}", r.notes);
        // 99 + 2 + 99 m goes, 2 m more does not, and a model alone can be longer
        let names = |name: &str, files: &[(&str, Vec<u8>)]| {
            let r = of(name, files).0.unwrap();
            assert_eq!(r.stands.len(), r.names.stand.len());
            (r.names.stand.join(" "), r.names.no_room.join(" "))
        };
        assert_eq!(names("fits", &[("a.ydr", wide(99.0)), ("b.ydr", wide(99.0))]), ("a b".into(), String::new()));
        // one that is too wide leaves its room to a smaller one after it
        assert_eq!(names("long", &[("a.ydr", wide(101.0)), ("b.ydr", wide(99.0)), ("c.ydr", a_ydr())]), ("a c".into(), "b".into()));
        assert_eq!(names("alone", &[("a.ydr", wide(300.0)), ("b.ydr", a_ydr())]), ("a".into(), "b".into()));
        // the first 20 by name
        let l: Vec<(String, Vec<u8>)> = (0..22).map(|i| (format!("m{i:02}.ydr"), a_ydr())).collect();
        let r = of("many", &l.iter().map(|x| (x.0.as_str(), x.1.clone())).collect::<Vec<_>>()).0.unwrap();
        assert_eq!((r.names.stand.len(), r.names.stand[19].as_str()), (MOST, "m19"));
        assert_eq!(r.names.no_room, ["m20", "m21"]);
        assert!(r.notes.iter().any(|n| n.contains("no room for these: m20, m21. Leave some")), "{:?}", r.notes);
    }

    #[test]
    fn a_model_that_can_break_goes_in_and_a_part_of_a_car_does_not() {
        let r = of("gate", &[("gate.yft", breaks("default"))]).0.unwrap();
        assert_eq!(r.names.stand, ["gate"]);
        let r = of("part", &[("bench.ydr", a_ydr()), ("spoiler.yft", breaks("vehicle_paint3"))]).0.unwrap();
        assert_eq!((r.names.stand, r.names.left_out), (vec!["bench".to_string()], vec!["spoiler".to_string()]));
        assert!(r.notes.iter().any(|n| n.contains("parts of a car") && n.ends_with("spoiler")), "{:?}", r.notes);
        let e = why("parts", &[("spoiler.yft", breaks("vehicle_paint3"))]);
        assert!(e.contains("can stand on its own") && e.contains("spoiler"), "{e}");
        // one that does not read says so, and the others go in
        let r = of("bad", &[("a.ydr", b"nothing".to_vec()), ("bench.ydr", a_ydr())]).0.unwrap();
        assert!(r.names.stand == ["bench"] && r.names.left_out == ["a"] && r.notes.iter().any(|n| n.starts_with("a does not read")), "{:?}", r.notes);
    }

    #[test]
    fn the_names_stand_beside_what_the_json_has() {
        let mut made = serde_json::json!({ "left_out": { "see-through triangles": 12 } });
        InARow { stand: vec!["bench".into()], no_room: vec!["wall".into()], left_out: vec!["pane".into()] }.tell(&mut made);
        assert_eq!(made, serde_json::json!({ "left_out": { "see-through triangles": 12 }, "in_a_row": ["bench"], "no_room": ["wall"], "models_left_out": ["pane"] }));
    }

    #[test]
    fn collision_goes_to_the_model_it_lies_in() {
        // the model is from 0, 0, 16 to 2, 3, 32
        let (inside, away) = (box_at([1.0, 1.5, 24.0], [1.0, 1.5, 8.0]), box_at([500.0, 900.0, 24.0], [1.0, 1.5, 8.0]));
        let kept = |m: &Mod| (m.collision.keys().cloned().collect::<Vec<_>>(), m.physics.get(&joaat("bench")).copied());
        let (r, m) = of("named", &[("bench.ydr", a_ydr()), ("wall.ydr", a_ydr()), ("bench.ybn", inside.clone())]);
        assert_eq!((r.unwrap().lost, kept(&m)), (false, (vec!["bench".to_string()], Some(joaat("bench")))));
        let (r, m) = of("only", &[("bench.ydr", a_ydr()), ("town_12.ybn", inside.clone())]);
        assert_eq!((r.unwrap().lost, kept(&m)), (false, (vec!["town_12".to_string()], Some(joaat("town_12")))));
        // one for a whole block of GTA V, and one that could be for either
        for (name, files) in [("block", vec![("bench.ydr", a_ydr()), ("bench.ybn", away)]), ("either", vec![("bench.ydr", a_ydr()), ("wall.ydr", a_ydr()), ("town_12.ybn", inside)])] {
            let (r, m) = of(name, &files);
            let r = r.unwrap();
            assert_eq!((r.lost, kept(&m)), (true, (vec![], None)), "{name}");
            assert!(r.notes.last().unwrap().contains("fall through") && r.notes.last().unwrap().ends_with(".ybn"), "{:?}", r.notes);
        }
    }

    #[test]
    fn collision_of_a_model_that_is_left_out_goes_with_it() {
        let inside = || box_at([1.0, 1.5, 24.0], [1.0, 1.5, 8.0]);
        // b has no room, and its collision is not for a
        let d = folder("goes", &[("a.ydr", wide(150.0)), ("b.ydr", wide(150.0)), ("b.ybn", inside())]);
        let mut m = Mod::read(&d, &[]).unwrap();
        let r = row(&mut m, &d, &["a".into(), "b".into()], &[]).unwrap();
        assert_eq!((r.names.no_room, r.lost, m.collision.len()), (vec!["b".to_string()], false, 0));
        assert!(r.notes.iter().any(|n| n.ends_with("the models that it is for: b.ybn")) && !r.notes.iter().any(|n| n.contains("fall through")), "{:?}", r.notes);
        // and one that shows nothing leaves its place to the next
        let mut m = Mod::read(&d, &[]).unwrap();
        let r = row(&mut m, &d, &["a".into(), "b".into()], &[("a".into(), "12 triangles of glass".into())]).unwrap();
        assert_eq!((r.names, r.lost), (InARow { stand: vec!["b".into()], no_room: vec![], left_out: vec!["a".into()] }, false));
        close(r.stands[0].position, [-75.0, -1.5, -16.0]);
        assert!(r.notes.iter().any(|n| n == "a is left out, because nothing of it can be shown: 12 triangles of glass"), "{:?}", r.notes);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn you_go_to_the_front_of_the_first_model() {
        let piece = Piece { name: "x".into(), picture: String::new(), blocks: vec![], virt: 0, offset: [1.0, 0.0, 0.0], bounds: ([-1.0, -2.0, 0.0], [1.0, 4.0, 3.0]), centre: [0.0; 3], radius: 1.0, solid: None, faces: vec![] };
        // the middle of the model is at the spot
        let s = Stand { model: 0, archetype: 0, position: [-1.0, -1.0, 0.0], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 2], lod: 60.0 };
        for (turn, to) in [(0.0, [100.0, 193.0]), (90.0, [107.0, 200.0]), (180.0, [100.0, 207.0]), (270.0, [93.0, 200.0])] {
            let spot = place::Spot { from: [0.0; 3], at: [100.0, 200.0, 30.2], turn };
            let g = in_front(std::slice::from_ref(&piece), &s, &spot);
            assert!((g[0] - to[0]).abs() <= 1.0 && (g[1] - to[1]).abs() <= 1.0 && g[2] == 31.0, "{turn}: {g:?}");
        }
    }

    /// With VICERPF_GAME_DIR: a model without a map goes in as a new one. A map that only places GTA V's models keeps what it
    /// gave with --gta5, and without that folder the mod's own model stands alone. A map with the model is made as before.
    #[test]
    #[ignore = "reads the game's files"]
    fn a_model_without_a_map_becomes_a_pack() {
        let Some((game, ctx)) = crate::tests::game() else { return };
        let map = |name: &str| format!(r#"<CMapData><entities><Item type="CEntityDef"><archetypeName>{name}</archetypeName><position x="1" y="2" z="3" /><rotation x="0" y="0" z="0" w="1" /></Item></entities></CMapData>"#).into_bytes();
        let stock = folder("stock", &[("a_wall.ydr", a_ydr())]);
        let go = |name: &str, files: &[(&str, Vec<u8>)], gta5: Option<&Path>, from: Option<[f32; 3]>| {
            let (d, out) = (folder(name, files), folder(&format!("{name}-out"), &[]));
            let ask = Ask { folder: &d, game: &game, gta5, name: "hall", at: [-176.0, 1722.0, 28.0], from, turn: 0.0, skip: &[], lamps: &[], no_lamps: true, whole_ground: false, out: &out };
            let r = addon(&ctx, &ask).map(|a| (a, std::fs::read(out.join("own").join(crate::mapmod::IN_MODS)).unwrap()));
            _ = std::fs::remove_dir_all(&d);
            _ = std::fs::remove_dir_all(&out);
            r
        };
        let bench = || ("bench.ydr", a_ydr());
        let (a, alone) = go("alone", &[bench()], None, None).unwrap();
        assert_eq!((a.row.stand, a.refuse.len()), (vec!["bench".to_string()], 0));
        // in front of the model, which is 3 m deep
        let g = a.go.unwrap();
        assert!((g[0] + 176.0).abs() < 1.5 && (1715.0..1721.0).contains(&g[1]), "{g:?}");
        assert!(go("from", &[bench()], None, Some([1.0; 3])).is_err());
        // all glass: it is no part of the row, and the next is the first
        let pane = || ("a_glass.ydr", glass());
        let (a, row) = go("glass", &[pane(), bench()], None, None).unwrap();
        assert_eq!((a.row.stand, a.row.left_out, a.go), (vec!["bench".to_string()], vec!["a_glass".to_string()], Some(g)));
        assert!(row == alone, "no gap");
        let e = format!("{:#}", go("only_glass", &[pane()], None, None).err().unwrap());
        assert!(e.contains("a_glass is left out") && e.contains("see-through"), "{e}");
        let (a, stands) = go("stands", &[bench(), ("hall.ymap.xml", map("bench"))], None, None).unwrap();
        assert!(a.row == InARow::default());
        // the map only places a wall of GTA V
        let mixed = [bench(), ("hall.ymap.xml", map("a_wall"))];
        let (a, without) = go("without", &mixed, None, None).unwrap();
        assert!(a.row.stand == ["bench"] && without == alone);
        let (a, with) = go("with", &mixed, Some(&stock), None).unwrap();
        assert!(a.row == InARow::default() && with != alone);
        // pictures of GTA V's folder count for a model without a map too
        assert_eq!(go("folder", &[bench()], Some(&stock), None).unwrap().0.row.stand, ["bench"]);
        println!("{} alone, {} with its map, {} bytes are not the same", alone.len(), stands.len(), alone.iter().zip(&stands).filter(|(a, b)| a != b).count());
        std::fs::remove_dir_all(&stock).unwrap();
    }
}
