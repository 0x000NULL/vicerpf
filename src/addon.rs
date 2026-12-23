//! A GTA V add-on car as a mod that adds a car to GTA VI (`vicerpf gta5 addon`): the values of its vehicles.meta and
//! handling.meta and a converted body, on a copy of one of the game's cars, which lends everything else.

use crate::newcar::{self, Donor, Own};
use crate::modpack::resource_file;
use crate::{gta5, mods, Ctx};
use anyhow::{bail, ensure, Context, Result};
use roxmltree::{Document, Node};
use serde_json::json;
use std::path::{Path, PathBuf};
use vicerpf_core::hash::joaat;
use vicerpf_core::write;

/// Numbers of a vehicles.meta that a GTA VI car record has too, with the same meaning.
const NUMBERS: &[(&str, &str)] = &[
    ("dirtLevelMin", "_0x7FA22D66"),
    ("dirtLevelMax", "_0x0BA84E74"),
    ("envEffScaleMin", "_0x1881E6B9"),
    ("envEffScaleMax", "_0xB5BA05F3"),
    ("envEffScaleMin2", "_0xA52C7E0B"),
    ("envEffScaleMax2", "_0xD3AA6454"),
    ("damageMapScale", "_0x4AD90E70"),
    ("damageOffsetScale", "_0xF99BB277"),
    ("steerWheelMult", "_0xDF187C80"),
    ("minSeatHeight", "_0x16CF59FE"),
    ("identicalModelSpawnDistance", "_0xE7E08469"),
    ("maxNumOfSameColor", "_0xEAC06498"),
    ("defaultBodyHealth", "_0xAEA543E8"),
    ("pretendOccupantsScale", "_0x6508A8A9"),
    ("visibleSpawnDistScale", "_0xA062A87D"),
    ("weaponForceMult", "_0xE335A353"),
    ("frequency", "_0x31FF1BC8"),
    ("buoyancySphereSizeScale", "_0xE1B419E9"),
];
const SWITCHES: &[(&str, &str)] = &[
    ("AllowJoyriding", "_0x5B49FF24"),
    ("AllowSundayDriving", "_0xC73779D1"),
    ("AllowBodyColorMapping", "_0x8C134B98"),
    ("bumpersNeedToCollideWithMap", "_0x5950E9F1"),
    ("needsRopeTexture", "_0x8F8C80A7"),
];
const BUOYANCY: &str = "_0x1319DA04";
/// Fields that name one of a list: GTA V's field, its names' start, GTA VI's field and the number of each name.
type Kind = (&'static str, &'static str, &'static str, &'static [&'static str]);
const KINDS: &[Kind] = &[
    ("vehicleClass", "VC_", "_0x886C418D", &[
        "COMPACT", "SEDAN", "SUV", "COUPE", "MUSCLE", "SPORT_CLASSIC", "SPORT", "SUPER", "MOTORCYCLE", "OFF_ROAD", "INDUSTRIAL", "UTILITY", "VAN", "CYCLE", "BOAT", "HELICOPTER", "PLANE", "SERVICE", "EMERGENCY",
        "MILITARY", "COMMERCIAL", "RAIL",
    ]),
    ("plateType", "VPT_", "_0x35108DD1", &["FRONT_AND_BACK_PLATES", "FRONT_PLATES", "BACK_PLATES", "NONE"]),
    ("wheelType", "VWT_", "_0xA2E90C68", &["SPORT", "MUSCLE", "LOWRIDER", "SUV", "OFFROAD", "TUNER", "BIKE", "HIEND"]),
    ("swankness", "SWANKNESS_", "_0x8D95C69D", &["0", "1", "2", "3", "4", "5"]),
];
const MAKE: &str = "_0x3DB8DF3E";
/// A folding roof's animation, the name "NULL" on a car without one.
const ROOF_ANIMATION: [&str; 2] = ["_0x73611F13", "_0x71050BD3"];
/// Fields the new car gets its own names in, or that are read on their own.
const NAMES: &[&str] = &["modelName", "txdName", "handlingId", "gameName", "type", "flags", "vehicleMakeName", "maxNum"];

/// The bits of a car's flags that have a known name, by what follows `FLAG_`.
const FLAGS: &[(u8, &str)] = &[
    (0, "SMALL_WORKER"), (1, "BIG"), (2, "ONLY_DURING_OFFICE_HOURS"), (3, "AVOID_TURNS"), (4, "HAS_LIVERY"),
    (5, "LIVERY_MATCH_EXTRA"), (6, "SPORTS"), (7, "DELIVERY"), (8, "TALL_SHIP"), (9, "SPAWN_ON_TRAILER"),
    (10, "SPAWN_BOAT_ON_TRAILER"), (11, "EXTRAS_GANG"), (12, "EXTRAS_CONVERTIBLE"), (13, "EXTRAS_TAXI"),
    (14, "EXTRAS_RARE"), (15, "EXTRAS_REQUIRE"), (16, "EXTRAS_STRONG"), (17, "EXTRAS_ONLY_BREAK_WHEN_DESTROYED"),
    (18, "EXTRAS_SCRIPT"), (19, "EXTRAS_ALL"), (20, "EXTRAS_MATCH_LIVERY"), (21, "DONT_ROTATE_TAIL_ROTOR"),
    (22, "PARKING_SENSORS"), (23, "PEDS_CAN_STAND_ON_TOP"), (25, "GEN_NAVMESH"), (26, "LAW_ENFORCEMENT"),
    (27, "EMERGENCY_SERVICE"), (28, "DRIVER_NO_DRIVE_BY"), (29, "NO_RESPRAY"), (30, "IGNORE_ON_SIDE_CHECK"),
    (31, "RICH_CAR"), (32, "AVERAGE_CAR"), (33, "POOR_CAR"), (34, "ALLOWS_RAPPEL"), (35, "DONT_CLOSE_DOOR_UPON_EXIT"),
    (36, "DISABLE_THROUGH_WINDSCREEN"), (37, "IS_ELECTRIC"), (38, "NO_BROKEN_DOWN_SCENARIO"), (39, "IS_JETSKI"),
    (41, "DONT_SPAWN_IN_CARGEN"), (42, "IS_OFFROAD_VEHICLE"), (43, "INCREASE_PED_COMMENTS"),
    (46, "HEADLIGHTS_USE_ACTUAL_BONE_POS"), (47, "FAKE_EXTRALIGHTS"), (48, "CANNOT_BE_MODDED"),
    (49, "DONT_SPAWN_AS_AMBIENT"), (50, "IS_BULKY"), (51, "BLOCK_FROM_ATTRACTOR_SCENARIO"), (52, "IS_BUS"),
    (53, "USE_STEERING_PARAM_FOR_LEAN"), (54, "CANNOT_BE_DRIVEN_BY_PLAYER"), (56, "ATTACH_TRAILER_ON_HIGHWAY"),
    (57, "ATTACH_TRAILER_IN_CITY"), (58, "HAS_NO_ROOF"), (60, "ALLOW_TARGETING_OF_OCCUPANTS"),
    (61, "RECESSED_HEADLIGHT_CORONAS"), (62, "RECESSED_TAILLIGHT_CORONAS"), (63, "HEADLIGHTS_ON_LANDINGGEAR"),
    (65, "GIVE_SCUBA_GEAR_ON_EXIT"), (66, "IS_TANK"), (70, "CAN_BE_DRIVEN_ON"), (71, "HAS_BULLETPROOF_GLASS"),
    (72, "CANNOT_TAKE_COVER_WHEN_STOOD_ON"), (73, "INTERIOR_BLOCKED_BY_BOOT"), (74, "DONT_TIMESLICE_WHEELS"),
    (75, "FLEE_FROM_COMBAT"), (76, "DRIVER_SHOULD_BE_FEMALE"), (77, "DRIVER_SHOULD_BE_MALE"),
    (78, "BIKE_CLAMP_PICKUP_LEAN_RATE"), (79, "PLANE_WEAR_ALTERNATIVE_HELMET"),
    (80, "USE_STRICTER_EXIT_COLLISION_TESTS"), (81, "TWO_DOORS_ONE_SEAT"), (82, "USE_LIGHTING_INTERIOR_OVERRIDE"),
    (83, "USE_RESTRICTED_DRIVEBY_HEIGHT"), (84, "CAN_HONK_WHEN_FLEEING"), (85, "PEDS_INSIDE_CAN_BE_SET_ON_FIRE_MP"),
    (87, "REPORT_CRIME_IF_STANDING_ON"), (88, "HELI_USES_FIXUPS_ON_OPEN_DOOR"), (89, "FORCE_ENABLE_CHASSIS_COLLISION"),
    (90, "CANNOT_BE_PICKUP_BY_CARGOBOB"), (91, "CAN_HAVE_NEONS"), (92, "HAS_INTERIOR_EXTRAS"),
    (93, "ALLOW_OBJECT_LOW_LOD_COLLISION"), (94, "DISABLE_AUTO_VAULT_ON_VEHICLE"),
    (95, "USE_FULL_ANIMS_FOR_MP_WARP_ENTRY_POINTS"), (96, "HAS_DIRECTIONAL_SHUFFLES"),
    (97, "DISABLE_WEAPON_WHEEL_IN_FIRST_PERSON"), (98, "USE_PILOT_HELMET"), (99, "USE_WEAPON_WHEEL_WITHOUT_HELMET"),
    (100, "USE_SMALLER_OPEN_DOOR_RATIO_TOLERANCE"), (101, "DONT_STOP_WHEN_GOING_TO_CLIMB_UP_POINT"),
    (102, "DISABLE_BUSTING"), (104, "HAS_GULL_WING_DOORS"), (105, "CARGOBOB_HOOK_UP_CHASSIS"),
    (108, "HAS_REAR_SEAT_ACTIVITIES"), (109, "IS_TRACKED_FOR_TRAILS"), (172, "BOOT_IN_FRONT"),
];

/// The donor's bits a new car keeps: they go with the parts, the engine's place or the game, not with the body's values.
fn stays(bit: u8) -> bool {
    matches!(bit, 11..=20 | 109 | 172) || !FLAGS.iter().any(|f| f.0 == bit)
}

/// The car flags of a vehicles.meta on the donor's, as GTA VI stores them (hex), and the ones without a GTA VI bit.
fn flags(donor: &str, names: &str) -> Result<(String, Vec<String>)> {
    let hex = donor.as_bytes();
    let byte = |c: &[u8]| std::str::from_utf8(c).ok().and_then(|c| u8::from_str_radix(c, 16).ok());
    let mut b: Vec<u8> = hex.chunks(2).map(byte).collect::<Option<_>>().filter(|b: &Vec<u8>| b.len() == 28).context("the donor's flags are not 28 bytes")?;
    for (bit, _) in FLAGS.iter().filter(|f| !stays(f.0)) {
        b[*bit as usize / 8] &= !(1 << (bit % 8));
    }
    let mut left = Vec::new();
    for name in names.split(|c: char| c.is_whitespace() || c == ',').filter(|n| !n.is_empty()) {
        match FLAGS.iter().find(|f| name.strip_prefix("FLAG_") == Some(f.1)) {
            Some((bit, _)) if !stays(*bit) => b[*bit as usize / 8] |= 1 << (bit % 8),
            _ => left.push(name.to_string()),
        }
    }
    Ok((b.iter().map(|b| format!("{b:02x}")).collect(), left))
}

/// One car of a vehicles.meta.
struct Vehicle<'a, 'i>(Node<'a, 'i>);

impl<'a, 'i> Vehicle<'a, 'i> {
    fn field(&self, name: &str) -> Option<Node<'a, 'i>> {
        self.0.children().find(|c| c.has_tag_name(name))
    }

    /// The field's text or its value, empty when it isn't there.
    fn text(&self, name: &str) -> &'a str {
        self.field(name).and_then(|f| f.attribute("value").or(f.text())).unwrap_or("").trim()
    }
}

/// The cars of a vehicles.meta, None when `doc` is something else.
fn vehicles<'a, 'i>(doc: &'a Document<'i>) -> Option<Vec<Vehicle<'a, 'i>>> {
    let list = doc.root_element().children().find(|c| c.has_tag_name("InitDatas")).filter(|_| doc.root_element().has_tag_name("CVehicleModelInfo__InitDataList"))?;
    Some(list.children().filter(|c| c.has_tag_name("Item")).map(Vehicle).collect())
}

fn number(field: &str, t: &str) -> Result<f32> {
    t.trim().parse::<f32>().ok().filter(|v| v.is_finite()).with_context(|| format!("{field}: {t:?} is not a number"))
}

/// What a vehicles.meta gives a new car.
#[derive(Debug, Default)]
struct Values {
    /// GTA VI's fields and their new text
    record: Vec<(String, String)>,
    /// GTA V's names of the fields that were carried over, with their value
    done: Vec<(String, String)>,
    left: Vec<(String, String)>,
}

/// `car`'s values for a copy of `donor`, whose car file is `info`.
fn values(car: &Vehicle, info: &[u8], donor: &str) -> Result<Values> {
    let (ty, flag) = (format!("_0x{:08X}", joaat("type")), format!("_0x{:08X}", joaat("flags")));
    let own = newcar::record(info, donor, &[&ty, &flag, MAKE, ROOF_ANIMATION[0], ROOF_ANIMATION[1]])?;
    let kind = car.text("type");
    ensure!(kind == "VEHICLE_TYPE_CAR", "it is a {kind}: only cars (VEHICLE_TYPE_CAR) can be converted yet");
    ensure!(own[0] == "0", "{donor} is not a car but another kind of vehicle: give --to a car");
    ensure!(own[3..].iter().all(|r| *r == format!("0x{:08X}", joaat("NULL"))), "{donor} has a folding roof: give --to a car without one");
    let mut v = Values::default();
    let set = |v: &mut Values, field: &str, to: &str, value: String| {
        v.done.push((field.into(), value.clone()));
        v.record.push((to.into(), value));
    };
    for (field, to) in NUMBERS {
        if car.field(field).is_some() {
            set(&mut v, field, to, number(field, car.text(field))?.to_string());
        }
    }
    for (field, to) in SWITCHES {
        match car.text(field) {
            "" => {}
            t @ ("true" | "false") => set(&mut v, field, to, t.into()),
            t => bail!("{field}: {t:?} is neither true nor false"),
        }
    }
    if let Some(f) = car.field("buoyancySphereOffset") {
        let of = |a: &str| number("buoyancySphereOffset", f.attribute(a).unwrap_or("0"));
        set(&mut v, "buoyancySphereOffset", BUOYANCY, format!("{}, {}, {}, 0", of("x")?, of("y")?, of("z")?));
    }
    for (field, start, to, names) in KINDS {
        let t = car.text(field);
        match t.strip_prefix(start).and_then(|t| names.iter().position(|n| *n == t)) {
            Some(n) => set(&mut v, field, to, n.to_string()),
            None if t.is_empty() => {}
            None => v.left.push((field.to_string(), format!("GTA VI has no known {t}, so it stays {donor}'s"))),
        }
    }
    let make = car.text("vehicleMakeName");
    if u32::from_str_radix(own[2].trim_start_matches("0x"), 16).ok() != Some(joaat(make)) {
        v.record.push((MAKE.into(), "0x00000000".into()));
        if !make.is_empty() {
            v.left.push(("vehicleMakeName".into(), format!("{make} is not {donor}'s make, so the car has none")));
        }
    }
    let (hex, unknown) = flags(&own[1], car.text("flags"))?;
    v.record.push((flag, hex));
    v.left.extend(unknown.into_iter().map(|f| (f, format!("not carried over, that flag stays as {donor} has it"))));
    let known = |n: &str| NAMES.contains(&n) || n == "buoyancySphereOffset" || NUMBERS.iter().chain(SWITCHES).any(|f| f.0 == n) || KINDS.iter().any(|k| k.0 == n);
    for f in car.0.children().filter(Node::is_element) {
        let n = f.tag_name().name();
        let empty = f.attributes().len() == 0 && f.text().unwrap_or("").trim().is_empty() && !f.children().any(|c| c.is_element());
        if !known(n) && !empty {
            v.left.push((n.into(), format!("stays {donor}'s")));
        }
    }
    Ok(v)
}

/// Every `.meta` file under `dir`, links left alone.
fn metas(dir: &Path) -> Result<Vec<(PathBuf, String)>> {
    let (mut todo, mut out) = (vec![dir.to_path_buf()], Vec::new());
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).with_context(|| d.display().to_string())? {
            let (p, t) = { let e = e?; (e.path(), e.file_type()?) };
            if t.is_dir() {
                todo.push(p);
            } else if t.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("meta")) {
                let d = std::fs::read(&p).with_context(|| p.display().to_string())?;
                out.push((p, String::from_utf8_lossy(&d).trim_start_matches('\u{feff}').to_string()));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// What a folder with a GTA V add-on car says about one car.
struct Source {
    /// its model name
    model: String,
    /// the text of the vehicles.meta it is in, and that file
    vehicles: (PathBuf, String),
    handling: Option<(PathBuf, String)>,
    handling_id: String,
}

fn source(dir: &Path, car: Option<&str>) -> Result<Source> {
    let files = metas(dir)?;
    let mut unread = Vec::new();
    // each car as (file, model name, handling name, its own text)
    let (mut cars, mut handlings) = (Vec::new(), Vec::new());
    for (k, (p, text)) in files.iter().enumerate() {
        let doc = match Document::parse(text) {
            Ok(d) => d,
            Err(e) => {
                unread.push(format!("{}: {e}", p.display()));
                continue;
            }
        };
        for v in vehicles(&doc).into_iter().flatten() {
            cars.push((k, v.text("modelName").to_string(), v.text("handlingId").to_string(), text[v.0.range()].to_string()));
        }
        for i in doc.descendants().filter(|n| n.has_tag_name("Item") && n.attribute("type") == Some("CHandlingData")) {
            handlings.push((k, Vehicle(i).text("handlingName").to_string(), text[i.range()].to_string()));
        }
    }
    let unread = if unread.is_empty() { String::new() } else { format!(" (not readable: {})", unread.join("; ")) };
    ensure!(!cars.is_empty(), "{}: no vehicles.meta in it{unread}. If the car is a dlc.rpf, take its files out with OpenIV first and give that folder", dir.display());
    let mut names: Vec<_> = cars.iter().map(|c| c.1.to_ascii_lowercase()).collect();
    names.sort();
    names.dedup();
    let model = match car {
        Some(c) => names.iter().find(|n| n.eq_ignore_ascii_case(c)).with_context(|| format!("no car {c} in {}; it has {}", dir.display(), names.join(", ")))?,
        None if names.len() == 1 => &names[0],
        None => bail!("{} has {} cars: name one with --car ({})", dir.display(), names.len(), names.join(", ")),
    };
    // the same car can be there more than once (a folder for FiveM and one for single player), but not with other values
    let one = |what: &str, found: Vec<(usize, &str)>| -> Result<Option<(PathBuf, String)>> {
        let Some(first) = found.first() else { return Ok(None) };
        if let Some(other) = found.iter().find(|f| f.1 != first.1) {
            bail!("{} and {} have different {what} for {model}: give the folder of one of them", files[first.0].0.display(), files[other.0].0.display());
        }
        Ok(Some(files[first.0].clone()))
    };
    let mine: Vec<_> = cars.iter().filter(|c| c.1.eq_ignore_ascii_case(model)).collect();
    let vehicles = one("values", mine.iter().map(|c| (c.0, c.3.as_str())).collect())?.unwrap();
    let handling_id = mine[0].2.clone();
    let handling = one("handling", handlings.iter().filter(|h| h.1.eq_ignore_ascii_case(&handling_id)).map(|h| (h.0, h.2.as_str())).collect())?;
    Ok(Source { model: model.clone(), vehicles, handling, handling_id })
}

/// The converted models in `dir` for each of the donor's models (`.zft`, `_mid.zft`, `_hi.zft`): named after one of `stems`, with that
/// extension or `.vres`, each a loose resource.
fn body(dir: &Path, stems: &[&str], models: &[(String, Vec<u8>)]) -> Result<Vec<(String, Vec<u8>)>> {
    models
        .iter()
        .map(|(rest, was)| {
            let level = rest.split('.').next().unwrap_or("");
            let mut wrong = None;
            for f in stems.iter().flat_map(|s| [format!("{s}{rest}"), format!("{s}{level}.vres")]) {
                let p = dir.join(&f);
                if !p.is_file() {
                    continue;
                }
                let d = std::fs::read(&p).with_context(|| p.display().to_string())?;
                if let (Some(virt), d) = resource_file(d) {
                    return Ok((rest.clone(), write::loose_resource(&was[8..16], &d, Some(virt))?));
                }
                wrong = Some(p);
            }
            match wrong {
                Some(p) => bail!("{} is not a loose GTA VI model (RSC8 or VRES), or its sizes do not fit its length", p.display()),
                None => bail!("{} has no {}{rest}: the car needs its model at all three levels", dir.display(), stems[0]),
            }
        })
        .collect()
}

/// `RRGGBB` as the ARGB number a layout has.
pub fn colour(s: &str) -> Result<u32, String> {
    let hex = s.trim_start_matches('#');
    let fits = hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    fits.then(|| u32::from_str_radix(hex, 16).unwrap() | 0xFF00_0000).ok_or_else(|| format!("{s:?} is not a colour: give six hex digits, red, green, blue (C81E1E)"))
}

/// What `gta5 addon` is asked for.
pub struct Ask<'a> {
    pub dir: &'a Path,
    pub to: &'a str,
    pub body: &'a Path,
    pub car: Option<&'a str>,
    pub name: Option<&'a str>,
    pub shown: Option<&'a str>,
    pub colour: Option<u32>,
    pub installed: Option<&'a Path>,
    pub out: &'a Path,
}

/// The car's record and handling for `new`, a copy of `donor`.
fn own(s: &Source, donor: &Donor, new: &str, colour: Option<u32>) -> Result<(Own, Values, Option<gta5::Handling>)> {
    let (file, text) = &s.vehicles;
    let doc = Document::parse(text).with_context(|| file.display().to_string())?;
    let car = vehicles(&doc).into_iter().flatten().find(|v| v.text("modelName").eq_ignore_ascii_case(&s.model)).context("the car is gone")?;
    let v = values(&car, &donor.info, &donor.name).with_context(|| format!("{} in {}", s.model, file.display()))?;
    let h = s.handling.as_ref().map(|(p, t)| gta5::handling(t, Some(&s.handling_id), new).with_context(|| p.display().to_string())).transpose()?;
    let ops = h.iter().flat_map(|h| h.patch["patches"].as_array().cloned().unwrap_or_default()).collect();
    // a body has its roof on it: the donor's would sit on top
    Ok((Own { record: v.record.clone(), colour, without: vec![joaat("roof")], handling: ops }, v, h))
}

pub fn run(ctx: &Ctx, root: &Path, ask: &Ask) -> Result<()> {
    let s = source(ask.dir, ask.car)?;
    let new = ask.name.unwrap_or(&s.model);
    if ask.name.is_none() {
        newcar::check_name(new).context("the car's own name does not fit: give another with --name")?;
    }
    let game = newcar::start(ctx, root, new, ask.installed, ask.out)?;
    let mut donor = game.donor(ask.to)?;
    donor.models = body(ask.body, &[new, &s.model, &donor.name], &donor.models)?;
    game.check_new(new)?;
    let (own, v, h) = own(&s, &donor, new, ask.colour)?;
    let p = newcar::package(&donor, new, ask.shown.unwrap_or(new), Some(&own))?;
    p.write(ask.out, &mods::game_build(root)?)?;
    let handled = h.as_ref().map_or(&[][..], |h| &h.done);
    let left = || v.left.iter().map(|(f, w)| (f.as_str(), w.as_str())).chain(h.iter().flat_map(|h| h.left.iter().map(|(f, w)| (f.as_str(), *w))));
    if ctx.json {
        let set = |l: &[(String, String)]| l.iter().map(|(f, v)| json!({ "field": f, "value": v })).collect::<Vec<_>>();
        let mut j = p.json(ask.out, &donor.name);
        j["gta5"] = json!({ "car": s.model, "set": set(&v.done), "handling": set(handled), "left_out": left().map(|(f, w)| json!({ "field": f, "why": w })).collect::<Vec<_>>() });
        println!("{j}");
        return Ok(());
    }
    println!("{}: {new}, from {} on {}, shown as {}, {} files", ask.out.display(), s.model, donor.name, p.shown, p.files.len());
    println!("carried over: {} values of {}", v.done.len(), s.vehicles.0.display());
    match &s.handling {
        Some((p, _)) => println!("carried over: {} values of {}", handled.len(), p.display()),
        None => println!("no handling of {} in a .meta file: it drives like {}", s.handling_id, donor.name),
    }
    println!("left out:");
    for (f, w) in left() {
        println!("  {f}: {w}");
    }
    println!("  tuning parts, colours, liveries and sound: {}'s are used", donor.name);
    p.next(root, ask.out);
    Ok(())
}
