//! The kinds of vehicles of GTA V that can become one of GTA VI, and the stock ones their bodies go on, the donors.
//!
//! `addon.rs`, `carbody.rs` and the texts take what differs between the kinds from `ROWS`. A new kind is a new one of
//! `Kind`, its row, and donors of its own. Those of another file go into `donors`.

/// What a vehicle is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Kind {
    #[default]
    Car,
    Bike,
}

/// What is known of one kind.
pub(crate) struct Row {
    pub(crate) kind: Kind,
    /// One word for it, one of it with its article, and many of it. The last two name it more exactly.
    pub(crate) word: &'static str,
    pub(crate) one: &'static str,
    pub(crate) many: &'static str,
    /// Its `type` in a vehicles.meta, and in GTA VI's records.
    pub(crate) gta5: &'static str,
    pub(crate) gta6: &'static str,
    /// The bones it has to have, and how no bone of it starts.
    pub(crate) bones: &'static [&'static str],
    pub(crate) never: &'static [&'static str],
    /// The stock vehicles that a new one can be a copy of. Empty when all of its kind can.
    pub(crate) only: &'static [&'static str],
    /// What to give as `--to`.
    pub(crate) to: &'static str,
    /// The donor's shop parts are made for its own frame, so the new one gets none that has a model.
    pub(crate) bare: bool,
    /// What the new one has from its donor, what it has none of, and what else of a handling stays the donor's.
    pub(crate) lent: &'static str,
    pub(crate) none: &'static str,
    pub(crate) stays: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        kind: Kind::Car,
        word: "car",
        one: "a car",
        many: "cars",
        gta5: "VEHICLE_TYPE_CAR",
        gta6: "0",
        bones: &WHEELS,
        // a truck, a quad, and what flies
        never: &["wheel_lm", "wheel_rm", "handlebars", "rotor_main", "prop_1", "elevator_l"],
        only: &[],
        to: "a car",
        bare: false,
        lent: "the body's collision, textures, tuning parts, colours and sound",
        none: "liveries and wraps",
        stays: None,
    },
    Row {
        kind: Kind::Bike,
        word: "bike",
        one: "a motorbike",
        many: "motorbikes",
        gta5: "VEHICLE_TYPE_BIKE",
        gta6: "7",
        bones: &TWO_WHEELS,
        // a car that has lost a wheel, and a bicycle
        never: &["wheel_rf", "wheel_rr", "wheel_lm", "wheel_rm", "pedal_", "rotor_main", "prop_1", "elevator_l"],
        // the places and parts of the game's other motorbikes don't fit a new body yet
        only: &["double"],
        to: "double",
        bare: true,
        lent: "collision, textures, tuning parts without a model, colours and sound",
        none: "liveries, wraps and tuning parts with a model",
        stays: Some("how it leans, wheelies and stoppies (SubHandlingData)"),
    },
];

impl Kind {
    pub(crate) fn row(self) -> &'static Row {
        // a test looks that each kind has one
        ROWS.iter().find(|r| r.kind == self).unwrap()
    }

    /// The kind with these bones, None when it is none of them.
    pub(crate) fn of_bones<'a>(bones: impl Iterator<Item = &'a str> + Clone) -> Option<Kind> {
        let has = |b: &str| bones.clone().any(|n| n == b);
        let starts = |s: &str| bones.clone().any(|n| n.starts_with(s));
        ROWS.iter().find(|r| r.bones.iter().all(|b| has(b)) && !r.never.iter().any(|s| starts(s))).map(|r| r.kind)
    }

    /// The kind of a vehicles.meta's `type`. More than one can have the same, and then its bones say which one it is.
    pub(crate) fn of_type(gta5: &str, bones: Option<Kind>) -> Option<Kind> {
        let mut all = ROWS.iter().filter(|r| r.gta5 == gta5).map(|r| r.kind);
        bones.filter(|b| all.clone().any(|k| k == *b)).or_else(|| all.next())
    }

    /// One of the type `gta6` in GTA VI's records, with its article. None when no kind here has it.
    pub(crate) fn one_of(gta6: &str) -> Option<&'static str> {
        ROWS.iter().find(|r| r.gta6 == gta6).map(|r| r.one)
    }
}

/// The kinds that are no car.
pub(crate) fn others() -> impl Iterator<Item = &'static Row> {
    ROWS.iter().filter(|r| r.kind != Kind::Car)
}

/// `f` of each kind's row, as a list for a sentence.
pub(crate) fn listed(f: impl Fn(&Row) -> String) -> String {
    and(&ROWS.iter().map(f).collect::<Vec<_>>())
}

/// "a, b and c".
pub(crate) fn and<S: AsRef<str>>(all: &[S]) -> String {
    let all: Vec<&str> = all.iter().map(AsRef::as_ref).collect();
    match all.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => all.concat(),
    }
}

/// Every donor there is.
pub(crate) fn donors() -> impl Iterator<Item = &'static Donor> {
    CARS.iter()
}

/// The left one of each axle, and the right one after it.
pub(crate) const WHEELS: [&str; 4] = ["wheel_lf", "wheel_rf", "wheel_lr", "wheel_rr"];
/// A bike's wheels are on the left ones' bones, in both games.
pub(crate) const TWO_WHEELS: [&str; 2] = ["wheel_lf", "wheel_lr"];

/// A geometry of one level: its model, and its number in the model.
pub(crate) type At = (usize, usize);

/// One level of one of the donor's files.
pub(crate) struct Slot {
    /// 0 `_hi`, 1 `_mid`, 2 the far one
    pub(crate) file: usize,
    pub(crate) level: usize,
    /// The geometries that can take each job, the best one first.
    pub(crate) jobs: [&'static [At]; 4],
    /// The covers over the lamps, only in the near files. In the far one they are the lamps.
    pub(crate) covers: &'static [At],
    /// The shader each job's geometries have.
    pub(crate) shaders: [u32; 4],
}

/// A stock vehicle whose files can take a body. We looked at the geometries of these by hand.
pub(crate) struct Donor {
    pub(crate) name: &'static str,
    pub(crate) archive: &'static str,
    /// Its roof folds, so a new car can't be made from its record.
    pub(crate) folds: bool,
    /// It takes only what is of the same kind.
    pub(crate) kind: Kind,
    /// What is between its axles, in metres.
    pub(crate) wheelbase: f64,
    /// Panel numbers of its trim that the game can give the colour of the body.
    pub(crate) tinted: &'static [u8],
    pub(crate) slots: [Slot; 4],
}

/// The panel numbers for which the double's vehicleinfostr has the colour 0xE5194973. The engine of a bike had 87 and
/// 88, and it came up in the colour of the body in the game. The others weren't seen on a part of any size.
const DOUBLE_TINTED: &[u8] = &[7, 13, 18, 38, 42, 65, 87, 88, 91, 94, 95, 105, 106, 143, 163, 164, 165, 166, 249, 250];

/// The shader of the clear covers over the lamps. The far files have no other one for lamps.
pub(crate) const COVERS: u32 = 0x3892_06D1;
pub(crate) const NEAR: [u32; 4] = [0x4AA3_8282, 0x4AA3_8282, 0xFA9C_C069, 0x03B2_7476];
pub(crate) const LOW: [u32; 4] = [0x476A_C73A, 0x476A_C73A, 0xFA9C_C069, 0x476A_C73A];
pub(crate) const FAR: [u32; 4] = [0x476A_C73A, 0x476A_C73A, 0xFA9C_C069, COVERS];

/// The far file has its paint, trim and wheels in one geometry.
const fn far(glass: &'static [At], lamps: &'static [At]) -> Slot {
    Slot { file: 2, level: 0, jobs: [&[(0, 0)], &[], glass, lamps], covers: &[], shaders: FAR }
}

pub(crate) static CARS: [Donor; 6] = [
    Donor {
        name: "banshee",
        archive: "vehicles_cars_sport",
        folds: false,
        kind: Kind::Car,
        wheelbase: 2.633,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(0, 1), (1, 1), (2, 0), (0, 2)], &[(0, 13)], &[(0, 5)]], covers: &[(0, 11), (0, 10), (0, 12)], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 0), (0, 2)], &[(0, 13)], &[(0, 5)]], covers: &[(0, 11), (0, 10), (0, 12)], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 0), (0, 2)], &[(0, 12)], &[(0, 5)]], covers: &[(0, 10), (0, 9), (0, 11)], shaders: LOW },
            far(&[(0, 3)], &[(0, 2)]),
        ],
    },
    Donor {
        name: "zion2",
        archive: "vehicles_cars_convertible",
        folds: true,
        kind: Kind::Car,
        wheelbase: 2.768,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(0, 1), (2, 1), (2, 4), (0, 3), (2, 6)], &[(0, 13)], &[(0, 2)]], covers: &[(0, 10), (0, 11), (0, 12)], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(0, 1), (2, 4), (0, 2), (2, 6)], &[(0, 11)], &[(0, 3)]], covers: &[(0, 8), (0, 9), (0, 10)], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 3), (0, 2)], &[(0, 10)], &[(0, 3)]], covers: &[(0, 7), (0, 8), (0, 9)], shaders: LOW },
            far(&[(0, 3)], &[(0, 2)]),
        ],
    },
    Donor {
        name: "feroci",
        archive: "vehicles_cars_sedan",
        folds: false,
        kind: Kind::Car,
        wheelbase: 2.819,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 1)], &[(0, 12)], &[(0, 2)]], covers: &[(0, 10), (0, 11)], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 1)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 7), (0, 8)], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 0)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 7), (0, 8)], shaders: LOW },
            far(&[(0, 3)], &[(0, 2)]),
        ],
    },
    Donor {
        name: "stanier",
        archive: "vehicles_cars_sedan",
        folds: false,
        kind: Kind::Car,
        wheelbase: 2.880,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 1), (0, 0)], &[(0, 10)], &[(0, 2)]], covers: &[(0, 8), (0, 7), (0, 9), (0, 6)], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 1), (0, 0)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 7), (0, 6), (0, 8), (0, 5)], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 1), (0, 0)], &[(0, 8)], &[(0, 2)]], covers: &[(0, 7), (0, 6), (0, 5)], shaders: LOW },
            far(&[(0, 3)], &[(0, 2)]),
        ],
    },
    Donor {
        name: "boxville",
        archive: "vehicles_vans",
        folds: false,
        kind: Kind::Car,
        wheelbase: 3.571,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(0, 0)], &[(0, 1), (2, 1), (1, 1)], &[(0, 12)], &[(0, 3)]], covers: &[(0, 10), (0, 11)], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(0, 0)], &[(0, 1), (2, 1), (1, 1)], &[(0, 11)], &[(0, 2)]], covers: &[(0, 9), (0, 10)], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(0, 0)], &[(0, 1), (1, 1)], &[(0, 11)], &[(0, 2)]], covers: &[(0, 9), (0, 10)], shaders: LOW },
            far(&[(0, 6)], &[(0, 4)]),
        ],
    },
    // these files are the whole bike: its mudguards, exhausts and other parts for the shop are in files of their own.
    // (0, 4) of the first and (0, 3) of the second have bone weights in a form carwrite doesn't write, so they get no trim
    Donor {
        name: "double",
        archive: "vehicles_motorbikes",
        folds: false,
        kind: Kind::Bike,
        wheelbase: 1.399,
        tinted: DOUBLE_TINTED,
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(0, 0)], &[(0, 1), (0, 2), (0, 3), (0, 6)], &[(0, 14)], &[(0, 5)]], covers: &[(0, 12), (0, 13)], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(0, 0)], &[(0, 1), (0, 2), (0, 5)], &[(0, 12)], &[(0, 4)]], covers: &[(0, 10), (0, 11)], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(0, 0)], &[(0, 1), (0, 2), (0, 5)], &[(0, 12)], &[(0, 4)]], covers: &[(0, 10), (0, 11)], shaders: LOW },
            Slot { file: 2, level: 0, jobs: [&[(0, 0)], &[], &[(0, 2)], &[(0, 1)]], covers: &[], shaders: FAR },
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_has_a_row_and_a_donor() {
        for k in [Kind::Car, Kind::Bike] {
            let r = k.row();
            assert_eq!(ROWS.iter().filter(|r| r.kind == k).count(), 1, "{k:?}");
            assert_eq!(Kind::of_bones(r.bones.iter().copied()), Some(k));
            assert!(donors().any(|d| d.kind == k && (r.only.is_empty() || r.only.contains(&d.name))), "{k:?}");
            // and nothing it must not have makes it another kind that it would be converted as
            for more in r.never {
                assert_ne!(Kind::of_bones(r.bones.iter().copied().chain([*more])), Some(k), "{k:?} {more}");
            }
        }
        let mut names: Vec<_> = donors().map(|d| d.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), donors().count(), "two donors have the same name");
    }

    #[test]
    fn the_type_and_the_bones_say_the_kind() {
        assert_eq!(Kind::of_type("VEHICLE_TYPE_CAR", None), Some(Kind::Car));
        // the vehicles.meta comes first
        assert_eq!(Kind::of_type("VEHICLE_TYPE_CAR", Some(Kind::Bike)), Some(Kind::Car));
        assert_eq!(Kind::of_type("VEHICLE_TYPE_BIKE", Some(Kind::Bike)), Some(Kind::Bike));
        assert_eq!(Kind::of_type("VEHICLE_TYPE_TRAIN", Some(Kind::Car)), None);
        assert_eq!((Kind::one_of("7"), Kind::one_of("9")), (Some("a motorbike"), None));
        assert_eq!(listed(|r| r.many.into()), "cars and motorbikes");
        assert_eq!([and(&["a"]), and(&["a", "b", "c"]), and::<&str>(&[])], ["a", "a, b and c", ""]);
    }
}
