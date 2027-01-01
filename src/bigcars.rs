//! The stock quad, trucks and trailers of GTA VI that can take a body, and what one has to have for each of them.

use std::collections::HashMap;

use anyhow::{bail, ensure, Context, Result};

use crate::carkinds::{far, shut, Donor, Kind, Slot, LOW, NEAR};
use crate::yft;

pub(crate) static BIG: [Donor; 5] = [
    // its clear plastic is on its lamps only, so a body's glass has no place
    Donor {
        name: "blazer4",
        archive: "vehicles_quads",
        folds: false,
        kind: Kind::Quad,
        wheelbase: 1.388,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(0, 2)], &[(0, 4), (0, 5)], &[], &[(0, 6)]], covers: &[(0, 11)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(0, 2)], &[(0, 4), (0, 5)], &[], &[(0, 6)]], covers: &[(0, 9)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(0, 2)], &[(0, 4)], &[], &[(0, 6)]], covers: &[(0, 9)], keep: &[], shaders: LOW },
            far(&[], &[(0, 1)]),
        ],
    },
    Donor {
        name: "mule",
        archive: "vehicles_trucks",
        folds: false,
        kind: Kind::Car,
        wheelbase: 3.850,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(1, 2), (0, 1)], &[(0, 0), (2, 2), (0, 4), (2, 3), (0, 3), (1, 3), (2, 1)], &[(0, 10)], &[(0, 2)]], covers: &[(0, 7), (0, 8), (0, 9)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 2), (0, 1)], &[(0, 0), (2, 2), (0, 4), (2, 3), (0, 3)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 6), (0, 7), (0, 8)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 2), (0, 1)], &[(0, 0), (2, 1), (0, 4), (2, 2), (0, 3)], &[(0, 8)], &[(0, 2)]], covers: &[(0, 6), (0, 7)], keep: &[], shaders: LOW },
            far(&[(0, 3)], &[(0, 2)]),
        ],
    },
    Donor {
        name: "hauler",
        archive: "vehicles_trucks",
        folds: false,
        kind: Kind::Truck,
        wheelbase: 4.937,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(1, 2), (0, 2)], &[(2, 5), (2, 6), (0, 4), (2, 1), (1, 1), (0, 5), (0, 6), (2, 2)], &[(0, 11)], &[(0, 3)]], covers: &[(0, 7), (0, 9), (0, 10)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 2), (0, 2)], &[(2, 4), (2, 5), (0, 4), (1, 1), (0, 5), (0, 6), (2, 2)], &[(0, 11)], &[(0, 3)]], covers: &[(0, 7), (0, 9), (0, 10)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 2), (0, 2)], &[(2, 4), (2, 5), (0, 4), (1, 1), (0, 5), (0, 6), (2, 2)], &[(0, 10)], &[(0, 3)]], covers: &[(0, 8), (0, 9)], keep: &[], shaders: LOW },
            far(&[(0, 3)], &[(0, 2)]),
        ],
    },
    // what is between the axles of a trailer is from its hitch to the rear one
    Donor {
        name: "trailers",
        archive: "vehicles_trailers",
        folds: false,
        kind: Kind::Trailer,
        wheelbase: 9.522,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(0, 0)], &[(0, 1), (0, 5), (0, 2), (0, 3)], &[], &[(0, 4)]], covers: &[(0, 6)], keep: &[], shaders: NEAR },
            // the paint goes on the largest part of the middle file, the next plain one is for when that can't be written
            Slot { file: 1, level: 0, jobs: [&[(0, 0), (0, 2)], &[(0, 1), (0, 5), (0, 3)], &[], &[(0, 4)]], covers: &[(0, 6)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(0, 0), (0, 1)], &[(0, 2), (0, 5)], &[], &[(0, 4)]], covers: &[(0, 6)], keep: &[], shaders: LOW },
            far(&[], &[(0, 1)]),
        ],
    },
    Donor {
        name: "trailerboats2",
        archive: "vehicles_trailers",
        folds: false,
        kind: Kind::Trailer,
        wheelbase: 6.004,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(0, 0)], &[(0, 1), (0, 3)], &[], &[(0, 2)]], covers: &[(0, 4), (0, 5)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(0, 0)], &[(0, 1), (0, 3)], &[], &[(0, 2)]], covers: &[(0, 4), (0, 5)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(0, 0)], &[(0, 1), (0, 3)], &[], &[(0, 2)]], covers: &[(0, 4), (0, 5)], keep: &[], shaders: LOW },
            far(&[], &[(0, 1)]),
        ],
    },
];

/// The least and the most that a body can be made smaller or bigger to sit on one of these.
const SCALES: [f64; 2] = [0.75, 1.35];

fn axles_of(donor: &Donor) -> usize {
    match donor.name {
        "hauler" => 3,
        "trailerboats2" => 1,
        _ => 2,
    }
}

fn axles_in(at: &HashMap<&str, [f64; 3]>) -> usize {
    // a wheel with a right one only is no axle of its own
    at.keys().filter(|n| **n == "wheel_lf" || **n == "wheel_lr" || n.starts_with("wheel_lm")).count()
}

/// Whether `donor` has as many axles as a body with the bones `at`.
pub(crate) fn same_axles(donor: &Donor, at: &HashMap<&str, [f64; 3]>) -> bool {
    axles_of(donor) == axles_in(at)
}

/// Stops when a body with the bones `at` can't go on `donor`: another count of axles, a hitch where the donor has none, or
/// a size too far from the donor's. `base` is what is between its axles.
pub(crate) fn fits(donor: &Donor, at: &HashMap<&str, [f64; 3]>, base: f64) -> Result<()> {
    let count = |n: usize| if n == 1 { "one axle".to_string() } else { format!("{n} axles") };
    ensure!(donor.kind == Kind::Trailer || !["attach_male", "wheel_lf"].iter().all(|b| at.contains_key(b)), "it has front wheels and the hitch of a trailer (attach_male), and no donor has both");
    let (has, takes) = (axles_in(at), axles_of(donor));
    if has != takes {
        let other = BIG.iter().find(|d| d.kind == donor.kind && d.kind != Kind::Car && axles_of(d) == has && !shut(d.name));
        let more = match other {
            Some(d) => format!("{} can take it", d.name),
            None if shut("trailers") => "a truck can have three when it pulls a trailer (attach_female), a trailer one, and all others two".to_string(),
            None => "a truck can have three when it pulls a trailer (attach_female), a trailer one or two, and all others two".to_string(),
        };
        bail!("this has {} and the {} has {}: {more}", count(has), donor.name, count(takes));
    }
    let scale = donor.wheelbase / base;
    let ours = BIG.iter().any(|d| d.name == donor.name);
    ensure!(!ours || (SCALES[0]..=SCALES[1]).contains(&scale), "it would be {:.0}% of its own size on the {}, and only {:.0}% to {:.0}% looks right", scale * 100.0, donor.name, SCALES[0] * 100.0, SCALES[1] * 100.0);
    Ok(())
}

/// The shader that a trailer's body is drawn with when none of them is paint, as on a box trailer: of the plain ones the one
/// that covers the most. It goes where the donor's paint is.
pub(crate) fn plain(body: &yft::Body) -> Option<usize> {
    let trailer = body.bones.iter().any(|b| b.name == "attach_male");
    if !trailer || body.shaders.iter().any(|s| s.starts_with("vehicle_paint")) {
        return None;
    }
    let mut areas = vec![0.0; body.shaders.len()];
    for g in body.levels.iter().find(|l| !l.is_empty())?.iter().map(|p| &p.geometry) {
        if body.shaders.get(g.shader).is_some_and(|s| s == "vehicle_mesh") {
            areas[g.shader] += g.indices.chunks_exact(3).map(|t| area([t[0], t[1], t[2]].map(|v| g.positions[v as usize]))).sum::<f32>();
        }
    }
    let most = (0..areas.len()).max_by(|&a, &b| areas[a].total_cmp(&areas[b]))?;
    (areas[most] > 0.0).then_some(most)
}

fn area([a, b, c]: [[f32; 3]; 3]) -> f32 {
    let (u, v): ([f32; 3], [f32; 3]) = (std::array::from_fn(|i| b[i] - a[i]), std::array::from_fn(|i| c[i] - a[i]));
    (0..3).map(|i| u[(i + 1) % 3] * v[(i + 2) % 3] - u[(i + 2) % 3] * v[(i + 1) % 3]).map(|n| n * n).sum::<f32>().sqrt()
}

/// The nearest of `all` that a body with the bones `at` fits on. When none fits, why the nearest
/// with as many axles doesn't.
pub(crate) fn nearest(mut all: Vec<&'static Donor>, at: &HashMap<&str, [f64; 3]>, base: f64) -> Result<&'static Donor> {
    all.sort_by(|a, b| (a.wheelbase - base).abs().total_cmp(&(b.wheelbase - base).abs()));
    if let Some(d) = all.iter().find(|d| fits(d, at, base).is_ok()) {
        return Ok(d);
    }
    let d = all.iter().find(|d| axles_of(d) == axles_in(at)).or(all.first()).context("nothing can take it")?;
    fits(d, at, base).map(|()| *d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carkinds::{donors, At, COVERS};
    use crate::{carbody, yft};

    type Bones<'a> = Vec<(&'a str, [f32; 3])>;

    /// What a made-up `.yft` with these bones is, and where they are.
    fn read(of: &Bones) -> Option<Kind> {
        let of: Vec<_> = [("chassis", -1, [0.0; 3])].into_iter().chain(of.iter().map(|(n, at)| (*n, 0, *at))).collect();
        let bones = yft::bones(&yft::tests::only_bones(&of)).unwrap();
        Kind::of_bones(bones.iter().map(|b| b.name.as_str()))
    }

    fn places<'a>(of: &Bones<'a>) -> HashMap<&'a str, [f64; 3]> {
        of.iter().map(|(n, at)| (*n, at.map(f64::from))).collect()
    }

    fn donor(name: &str) -> &'static Donor {
        donors().chain(&BIG).find(|d| d.name == name).unwrap_or_else(|| panic!("no {name}"))
    }

    /// Four wheels, `base` m between the axles.
    fn rolling(base: f32) -> Bones<'static> {
        vec![("wheel_lf", [-1.0, base, 0.0]), ("wheel_rf", [1.0, base, 0.0]), ("wheel_lr", [-1.0, 0.0, 0.0]), ("wheel_rr", [1.0, 0.0, 0.0])]
    }

    fn with(mut bones: Bones<'static>, more: &[&'static str]) -> Bones<'static> {
        bones.extend(more.iter().map(|n| (*n, [0.0, 1.0, 0.0])));
        bones
    }

    fn refused(d: &str, bones: &Bones, base: f64) -> String {
        let e = format!("{:#}", fits(donor(d), &places(bones), base).unwrap_err());
        assert!(!e.contains('\n'), "{e}");
        e
    }

    #[test]
    fn a_quad_goes_on_the_blazer4() {
        let quad = with(rolling(1.3), &["handlebars"]);
        assert_eq!(read(&quad), Some(Kind::Quad));
        assert_eq!(Kind::of_type("VEHICLE_TYPE_QUADBIKE", read(&quad)), Some(Kind::Quad));
        assert_eq!(Kind::one_of("2"), Some("a quad"));
        let all: Vec<_> = donors().filter(|d| d.kind == Kind::Quad).collect();
        assert_eq!(nearest(all, &places(&quad), 1.3).unwrap().name, "blazer4");
        assert!(carbody::check_donor("blazer4").is_ok());
        // one without handlebars is a car, and one with six wheels is nothing that can be converted
        assert_eq!(read(&rolling(1.3)), Some(Kind::Car));
        let six = with(quad.clone(), &["wheel_lm1", "wheel_rm1"]);
        assert_eq!(read(&six), None);
        let e = refused("blazer4", &six, 1.3);
        assert!(e.starts_with("this has 3 axles and the blazer4 has 2 axles"), "{e}");
        // one that would have to be half or double its size
        let e = refused("blazer4", &quad, 2.8);
        assert!(e.starts_with("it would be 50% of its own size on the blazer4"), "{e}");
        assert!(nearest(vec![donor("blazer4")], &places(&quad), 0.7).is_err());
    }

    #[test]
    fn a_wrong_count_of_axles_is_refused_on_a_car_too() {
        assert!(fits(donor("banshee"), &places(&rolling(2.6)), 2.6).is_ok());
        let six = with(rolling(2.6), &["wheel_lm1", "wheel_rm1"]);
        assert!(refused("banshee", &six, 2.6).starts_with("this has 3 axles and the banshee has 2 axles"));
        assert!(refused("banshee", &with(rolling(2.6), &["attach_male"]), 2.6).contains("attach_male"));
        // how much a car changes in size is not looked at here
        assert!(fits(donor("feroci"), &places(&rolling(4.5)), 4.5).is_ok());
    }

    #[test]
    fn a_truck_with_two_axles_goes_on_the_mule() {
        let mule = donor("mule");
        assert_eq!((mule.kind, read(&rolling(4.4))), (Kind::Car, Some(Kind::Car)));
        assert!(fits(mule, &places(&rolling(4.4)), 4.4).is_ok());
        let six = with(rolling(4.4), &["wheel_lm1", "wheel_rm1"]);
        assert!(refused("mule", &six, 4.4).starts_with("this has 3 axles and the mule has 2 axles"));
        assert!(refused("mule", &rolling(2.4), 2.4).starts_with("it would be 160% of its own size on the mule"));
        assert!(refused("mule", &rolling(6.0), 6.0).starts_with("it would be 64% of its own size on the mule"));
    }

    #[test]
    fn a_semi_truck_goes_on_the_hauler() {
        let truck = with(rolling(4.9), &["wheel_lm1", "wheel_rm1", "attach_female"]);
        assert_eq!(read(&truck), Some(Kind::Truck));
        assert_eq!(Kind::of_type("VEHICLE_TYPE_CAR", read(&truck)), Some(Kind::Truck));
        let all: Vec<_> = donors().filter(|d| d.kind == Kind::Truck).collect();
        assert_eq!(nearest(all, &places(&truck), 4.9).unwrap().name, "hauler");
        assert!(carbody::check_donor("hauler").is_ok());
        // without a hitch it is none, and with two axles it is a car
        assert_eq!(read(&with(rolling(4.9), &["wheel_lm1", "wheel_rm1"])), None);
        assert_eq!(read(&with(rolling(4.9), &["attach_female"])), Some(Kind::Car));
        assert!(refused("hauler", &rolling(4.9), 4.9).starts_with("this has 2 axles and the hauler has 3 axles"));
        let four = with(truck, &["wheel_lm2", "wheel_rm2"]);
        assert_eq!(read(&four), None);
        assert!(refused("hauler", &four, 4.9).starts_with("this has 4 axles and the hauler has 3 axles"));
    }

    #[test]
    fn a_trailer_goes_on_the_one_with_as_many_axles() {
        let one: Bones = vec![("attach_male", [0.0, 6.0, 0.0]), ("wheel_lr", [-1.0, 0.0, 0.0]), ("wheel_rr", [1.0, 0.0, 0.0])];
        let two = with(one.clone(), &["wheel_lm1", "wheel_rm1"]);
        for bones in [&one, &two] {
            assert_eq!(read(bones), Some(Kind::Trailer));
            assert_eq!(Kind::of_type("VEHICLE_TYPE_TRAILER", read(bones)), Some(Kind::Trailer));
        }
        let all = || donors().filter(|d| d.kind == Kind::Trailer).collect::<Vec<_>>();
        assert_eq!(nearest(all(), &places(&one), 6.0).unwrap().name, "trailerboats2");
        // the count of axles comes before the length
        assert_eq!(nearest(all(), &places(&two), 7.5).unwrap().name, "trailers");
        assert!(["trailers", "trailerboats2"].iter().all(|d| carbody::check_donor(d).is_ok()));
        assert_eq!(refused("trailers", &one, 9.5), "this has one axle and the trailers has 2 axles: trailerboats2 can take it");
        assert_eq!(refused("trailerboats2", &two, 6.0), "this has 2 axles and the trailerboats2 has one axle: trailers can take it");
        // when none fits, the one that is named is not one that refuses it too
        let e = |bones, base| format!("{:#}", nearest(all(), &places(bones), base).err().unwrap());
        assert!(e(&two, 6.5).starts_with("it would be 146% of its own size on the trailers"), "{}", e(&two, 6.5));
        assert!(e(&one, 9.0).starts_with("it would be 67% of its own size on the trailerboats2"), "{}", e(&one, 9.0));
        // no hitch, three axles, and wheels at the front
        assert_eq!(read(&one[1..].to_vec()), None);
        let three = with(two.clone(), &["wheel_lm2", "wheel_rm2"]);
        assert_eq!(read(&three), None);
        assert!(refused("trailers", &three, 9.5).starts_with("this has 3 axles"));
        assert!(refused("mule", &with(rolling(4.0), &["attach_male"]), 4.0).starts_with("it has front wheels and the hitch"));
    }

    #[test]
    fn a_trailer_without_paint_has_its_largest_plain_part_painted() {
        use crate::model::{Bone, Geometry};
        let bone = |name: &str| Bone { name: name.to_string(), hash: 0, parent: None, on: 0, translation: [0.0; 3], rotation: [0.0, 0.0, 0.0, 1.0], scale: [1.0; 3], inverse_bind: [0.0; 16] };
        // one triangle of each shader
        let part = |(shader, size): (usize, f32)| {
            let geometry = Geometry { positions: vec![[0.0; 3], [size, 0.0, 0.0], [0.0, 0.0, size]], normals: Vec::new(), uvs: None, more_uvs: Vec::new(), indices: vec![0, 1, 2], shader, joints: Vec::new(), weights: Vec::new() };
            yft::BodyPart { geometry, second: None, lamps: None }
        };
        let body = |hitch: &str, first: &str| yft::Body {
            bones: vec![bone("chassis"), bone(hitch)],
            shaders: [first, "vehicle_mesh", "vehicle_mesh", "vehicle_tire"].map(str::to_string).to_vec(),
            painted: Vec::new(),
            signs: Vec::new(),
            shift: None,
            levels: [[(1, 2.0), (2, 3.0), (3, 9.0)].map(part).into(), Vec::new(), Vec::new(), Vec::new()],
            wheels: Vec::new(),
        };
        assert_eq!(plain(&body("attach_male", "vehicle_badges")), Some(2));
        assert_eq!(plain(&body("attach_male", "vehicle_paint1")), None);
        assert_eq!(plain(&body("attach_female", "vehicle_badges")), None);
    }

    /// Every geometry of `BIG` in the game has the shader the table says, and all paint has two colour streams. Needs
    /// GTA6_DIR.
    #[test]
    #[ignore]
    fn the_big_donors_are_in_the_game() {
        use crate::model::R;
        use vicerpf_core::{exe::Exe, hash::name64, rpf::Archive};
        let game = std::path::PathBuf::from(std::env::var("GTA6_DIR").unwrap());
        let exe = &Exe::load(&Exe::find(&game).unwrap()).unwrap();
        let levels = Archive::open(exe, &game.join("levels.rpf")).unwrap();
        for d in &BIG {
            let name = name64(&format!("levels/americas/vehicles/{}", d.archive));
            let e = levels.entries.iter().find(|e| e.name == name && levels.is_archive(e)).unwrap();
            let cars = levels.nested(exe, e, &format!("{}.rpf", d.archive)).unwrap();
            for slot in &d.slots {
                let stem = format!("{}{}", d.name, ["_hi", "_mid", ""][slot.file]);
                let looks = |r: &R, at: At| -> Option<(u32, bool)> {
                    let g = carbody::geometry(r, slot.level, at).ok()?;
                    let map = r.v(carbody::models(r, slot.level).ok()?[at.0] + 0x20)?;
                    let group = r.v(r.v(0x18)? + 0x10)?;
                    let shader = r.u32(r.v(r.v(group + 0x10)? + 8 * r.u16(map + 2 * at.1).ok()? as usize)?).ok()?;
                    let decl = r.v(r.v(g + 8)? + 0x40)?;
                    Some((shader, [24, 25].iter().all(|s| (r.d[decl + 0xD0 + s], r.d[decl + 0x104 + s]) == (4, 0x1C))))
                };
                // a file of another kind can have the same name
                let right = cars.entries.iter().filter(|e| e.name == name64(&stem)).any(|e| {
                    let file = cars.read(exe, e).unwrap();
                    let r = R { d: &file, virt: e.virt as usize };
                    let jobs = slot.jobs.into_iter().zip(slot.shaders).enumerate();
                    let good = |job: usize, at: At, shader: u32| looks(&r, at).is_some_and(|(is, colours)| is == shader && (job > 0 || colours));
                    jobs.into_iter().all(|(job, (list, shader))| list.iter().all(|&at| good(job, at, shader))) && slot.covers.iter().all(|&at| good(1, at, COVERS))
                });
                assert!(right, "{stem} level {}", slot.level);
            }
        }
    }
}
