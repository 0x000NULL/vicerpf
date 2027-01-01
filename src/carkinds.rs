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
    Helicopter,
    Plane,
    Boat,
    Quad,
    Truck,
    Trailer,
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
        lent: "the body's collision, textures, tuning parts and colours",
        none: "liveries, wraps and sound settings",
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
        lent: "collision, textures, tuning parts without a model and colours",
        none: "liveries, wraps, sound settings and tuning parts with a model",
        stays: Some("how it leans, wheelies and stoppies (SubHandlingData)"),
    },
    Row {
        kind: Kind::Helicopter,
        word: "helicopter",
        one: "a helicopter",
        many: "helicopters",
        gta5: "VEHICLE_TYPE_HELI",
        gta6: "5",
        bones: &["rotor_main", "rotor_rear"],
        // one whose rotors tilt
        never: &["prop_1", "elevator_l"],
        only: &["maverick"],
        to: "maverick",
        bare: true,
        lent: "collision, textures, seats, lights and colours",
        none: "liveries, wraps, sound settings and tuning parts with a model",
        stays: Some("how it flies (SubHandlingData)"),
    },
    Row {
        kind: Kind::Plane,
        word: "plane",
        one: "a plane",
        many: "planes",
        gta5: "VEHICLE_TYPE_PLANE",
        gta6: "1",
        bones: &["elevator_l", "rudder"],
        never: &["rotor_main"],
        only: &["shamal", "duster"],
        to: "shamal, or duster for one with a tail wheel",
        bare: true,
        lent: "collision, textures, lights and colours",
        none: "liveries, wraps, sound settings and tuning parts with a model",
        stays: Some("how it flies (SubHandlingData)"),
    },
    Row {
        kind: Kind::Boat,
        word: "boat",
        one: "a boat",
        many: "boats",
        gta5: "VEHICLE_TYPE_BOAT",
        gta6: "9",
        bones: &["static_prop"],
        // a car that can swim, and what flies
        never: &["wheel_", "rotor_main", "prop_1", "elevator_l"],
        only: &["squalo", "seashark"],
        to: "squalo, or seashark for a jet ski",
        bare: true,
        lent: "collision, textures, lights, colours and wake",
        none: "liveries, wraps, sound settings and tuning parts with a model",
        stays: Some("how it lies in the water (SubHandlingData)"),
    },
    Row {
        kind: Kind::Quad,
        word: "quad",
        one: "a quad",
        many: "quads",
        gta5: "VEHICLE_TYPE_QUADBIKE",
        gta6: "2",
        bones: &QUAD,
        never: &["wheel_lm", "wheel_rm", "rotor_main", "prop_1", "elevator_l"],
        only: &["blazer4"],
        to: "blazer4",
        bare: true,
        lent: "collision, textures, tuning parts without a model and colours",
        none: "liveries, wraps, sound settings and tuning parts with a model",
        stays: None,
    },
    // one that pulls a trailer. Those with two axles are cars
    Row {
        kind: Kind::Truck,
        word: "truck",
        one: "a semi truck",
        many: "semi trucks",
        gta5: "VEHICLE_TYPE_CAR",
        gta6: "0",
        bones: &["wheel_lf", "wheel_rf", "wheel_lm1", "wheel_rm1", "wheel_lr", "wheel_rr", "attach_female"],
        never: &["wheel_lm2", "wheel_rm2", "handlebars", "rotor_main", "prop_1", "elevator_l"],
        only: &["hauler"],
        to: "hauler",
        bare: true,
        lent: "collision, textures, tuning parts without a model and colours",
        none: "liveries, wraps, sound settings and tuning parts with a model",
        stays: None,
    },
    // one or two axles at the rear, and none at the front
    Row {
        kind: Kind::Trailer,
        word: "trailer",
        one: "a trailer",
        many: "trailers",
        gta5: "VEHICLE_TYPE_TRAILER",
        gta6: "0",
        bones: &["attach_male", "wheel_lr", "wheel_rr"],
        never: &["wheel_lf", "wheel_rf", "wheel_lm2", "wheel_rm2", "handlebars", "rotor_main", "prop_1", "elevator_l"],
        only: &["trailers", "trailerboats2"],
        to: "trailers or trailerboats2",
        bare: true,
        lent: "collision, textures, tuning parts without a model and colours",
        none: "liveries, wraps, sound settings and tuning parts with a model",
        stays: None,
    },
];

/// How the bones start that no car has. A boat comes before a plane, as both have a rudder.
const SIGNS: [(Kind, &[&str]); 3] = [(Kind::Helicopter, &["rotor_main", "rotor_rear"]), (Kind::Boat, &["static_prop", "moving_prop"]), (Kind::Plane, &["prop_1", "elevator_l", "rudder"])];

impl Row {
    /// Whether a donor of it takes a body in this version.
    pub(crate) fn open(&self) -> bool {
        self.only.is_empty() || !self.left().is_empty()
    }

    /// Those of `only` that take a body in this version.
    pub(crate) fn left(&self) -> Vec<&'static str> {
        self.only.iter().copied().filter(|d| !shut(d)).collect()
    }

    /// `to`, without the donors that are closed.
    pub(crate) fn give(&self) -> String {
        let left = self.left();
        if left.len() == self.only.len() { self.to.to_string() } else { left.join(" or ") }
    }
}

impl Kind {
    pub(crate) fn row(self) -> &'static Row {
        // a test looks that each kind has one
        ROWS.iter().find(|r| r.kind == self).unwrap()
    }

    /// Whether it is fitted by its axles. The others keep their own size, and their lights and collision are the donor's.
    pub(crate) fn rolls(self) -> bool {
        matches!(self, Kind::Car | Kind::Bike | Kind::Quad | Kind::Truck | Kind::Trailer)
    }

    /// Whether the donor's wheels go to the places of the original's.
    pub(crate) fn wheeled(self) -> bool {
        self.rolls() || self == Kind::Plane
    }

    /// The kind with these bones, None when it is none of them.
    pub(crate) fn of_bones<'a>(bones: impl Iterator<Item = &'a str> + Clone) -> Option<Kind> {
        let has = |b: &str| bones.clone().any(|n| n == b);
        let starts = |s: &str| bones.clone().any(|n| n.starts_with(s));
        ROWS.iter().find(|r| r.bones.iter().all(|b| has(b)) && !r.never.iter().any(|s| starts(s))).map(|r| r.kind)
    }

    /// Why one that is none of the kinds, but has a part that only something that flies or floats has, can't be converted. None
    /// for one of the kinds, and for one without such a part.
    pub(crate) fn almost<'a>(bones: impl Iterator<Item = &'a str> + Clone) -> Option<String> {
        let first = |s: &str| bones.clone().filter(|n| n.starts_with(s)).min();
        if Kind::of_bones(bones.clone()).is_some() {
            return None;
        }
        // a truck that can swim has a screw too
        let wheels = first("wheel_").is_some();
        // so does a quad or a truck, and a rudder behind it. That alone makes no plane of them
        let swims = ["static_prop", "moving_prop", "handlebars", "wheel_lm"].iter().any(|s| first(s).is_some());
        let sign = |s: &str| first(s).is_some() && !(s == "rudder" && swims);
        let (kind, _) = SIGNS.iter().find(|(k, signs)| !(*k == Kind::Boat && wheels) && signs.iter().any(|s| sign(s)))?;
        let r = kind.row();
        let why = match r.bones.iter().find(|b| !bones.clone().any(|n| n == **b)) {
            Some(lacks) => format!("no bone {lacks}"),
            None => format!("a bone {} too", r.never.iter().find_map(|s| first(s))?),
        };
        Some(format!("it looks like {}, and it has {why}. Such {} can't be converted yet", r.one, r.many))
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
    ROWS.iter().filter(|r| r.kind != Kind::Car && r.open())
}

/// `f` of each kind's row, as a list for a sentence.
pub(crate) fn listed(f: impl Fn(&Row) -> String) -> String {
    and(&ROWS.iter().filter(|r| r.open()).map(f).collect::<Vec<_>>())
}

/// "a, b and c".
pub(crate) fn and<S: AsRef<str>>(all: &[S]) -> String {
    let all: Vec<&str> = all.iter().map(AsRef::as_ref).collect();
    match all.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => all.concat(),
    }
}

/// The donors that take no body in this version.
const SHUT: &[&str] = &["shamal", "duster", "seashark", "blazer4", "mule", "trailers"];

/// Whether `donor` is one of them. The tests go on with all donors.
pub(crate) fn shut(donor: &str) -> bool {
    !cfg!(test) && SHUT.iter().any(|s| s.eq_ignore_ascii_case(donor))
}

/// Every donor there is.
pub(crate) fn donors() -> impl Iterator<Item = &'static Donor> {
    CARS.iter().chain(&FLYERS).chain(&BOATS).chain(&crate::bigcars::BIG)
}

/// The left one of each axle, and the right one after it.
pub(crate) const WHEELS: [&str; 4] = ["wheel_lf", "wheel_rf", "wheel_lr", "wheel_rr"];
/// A bike's wheels are on the left ones' bones, in both games.
pub(crate) const TWO_WHEELS: [&str; 2] = ["wheel_lf", "wheel_lr"];
/// The wheels of a plane with one under its nose, and of one with one at its tail.
const QUAD: [&str; 5] = ["wheel_lf", "wheel_rf", "wheel_lr", "wheel_rr", "handlebars"];
pub(crate) const NOSE: [&str; 3] = ["wheel_lf", "wheel_lr", "wheel_rr"];
pub(crate) const TAIL: [&str; 3] = ["wheel_lf", "wheel_rf", "wheel_lr"];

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
    /// The geometries that stay as the donor has them: the blur of a rotor that turns fast, or the shape that keeps the water
    /// out of a boat.
    pub(crate) keep: &'static [At],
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
/// The shader of the blur of a rotor.
pub(crate) const BLUR: u32 = 0x4DC0_AC6A;
/// The shader of the shape inside a boat where no water is drawn.
pub(crate) const DRY: u32 = 0xFC34_F08B;
pub(crate) const NEAR: [u32; 4] = [0x4AA3_8282, 0x4AA3_8282, 0xFA9C_C069, 0x03B2_7476];
pub(crate) const LOW: [u32; 4] = [0x476A_C73A, 0x476A_C73A, 0xFA9C_C069, 0x476A_C73A];
pub(crate) const FAR: [u32; 4] = [0x476A_C73A, 0x476A_C73A, 0xFA9C_C069, COVERS];

/// The far file has its paint, trim and wheels in one geometry.
pub(crate) const fn far(glass: &'static [At], lamps: &'static [At]) -> Slot {
    Slot { file: 2, level: 0, jobs: [&[(0, 0)], &[], glass, lamps], covers: &[], keep: &[], shaders: FAR }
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
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(0, 1), (1, 1), (2, 0), (0, 2)], &[(0, 13)], &[(0, 5)]], covers: &[(0, 11), (0, 10), (0, 12)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 0), (0, 2)], &[(0, 13)], &[(0, 5)]], covers: &[(0, 11), (0, 10), (0, 12)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 0), (0, 2)], &[(0, 12)], &[(0, 5)]], covers: &[(0, 10), (0, 9), (0, 11)], keep: &[], shaders: LOW },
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
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(0, 1), (2, 1), (2, 4), (0, 3), (2, 6)], &[(0, 13)], &[(0, 2)]], covers: &[(0, 10), (0, 11), (0, 12)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(0, 1), (2, 4), (0, 2), (2, 6)], &[(0, 11)], &[(0, 3)]], covers: &[(0, 8), (0, 9), (0, 10)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 3), (0, 2)], &[(0, 10)], &[(0, 3)]], covers: &[(0, 7), (0, 8), (0, 9)], keep: &[], shaders: LOW },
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
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 1)], &[(0, 12)], &[(0, 2)]], covers: &[(0, 10), (0, 11)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 1)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 7), (0, 8)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 0)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 7), (0, 8)], keep: &[], shaders: LOW },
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
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 1), (0, 0)], &[(0, 10)], &[(0, 2)]], covers: &[(0, 8), (0, 7), (0, 9), (0, 6)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 1), (0, 0)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 7), (0, 6), (0, 8), (0, 5)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (2, 1), (0, 0)], &[(0, 8)], &[(0, 2)]], covers: &[(0, 7), (0, 6), (0, 5)], keep: &[], shaders: LOW },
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
            Slot { file: 0, level: 0, jobs: [&[(0, 0)], &[(0, 1), (2, 1), (1, 1)], &[(0, 12)], &[(0, 3)]], covers: &[(0, 10), (0, 11)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(0, 0)], &[(0, 1), (2, 1), (1, 1)], &[(0, 11)], &[(0, 2)]], covers: &[(0, 9), (0, 10)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(0, 0)], &[(0, 1), (1, 1)], &[(0, 11)], &[(0, 2)]], covers: &[(0, 9), (0, 10)], keep: &[], shaders: LOW },
            far(&[(0, 6)], &[(0, 4)]),
        ],
    },
    // these files are the whole bike: its mudguards, exhausts and other parts for the shop are in files of their own.
    // (0, 4) of the first and (0, 3) of the second have bone weights and no bone table. They get no trim, that was not tried
    Donor {
        name: "double",
        archive: "vehicles_motorbikes",
        folds: false,
        kind: Kind::Bike,
        wheelbase: 1.399,
        tinted: DOUBLE_TINTED,
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(0, 0)], &[(0, 1), (0, 2), (0, 3), (0, 6)], &[(0, 14)], &[(0, 5)]], covers: &[(0, 12), (0, 13)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(0, 0)], &[(0, 1), (0, 2), (0, 5)], &[(0, 12)], &[(0, 4)]], covers: &[(0, 10), (0, 11)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(0, 0)], &[(0, 1), (0, 2), (0, 5)], &[(0, 12)], &[(0, 4)]], covers: &[(0, 10), (0, 11)], keep: &[], shaders: LOW },
            Slot { file: 2, level: 0, jobs: [&[(0, 0)], &[], &[(0, 2)], &[(0, 1)]], covers: &[], keep: &[], shaders: FAR },
        ],
    },
];

pub(crate) static FLYERS: [Donor; 3] = [
    // its lamps in the far file are in one geometry with the covers' shader, like those of a car
    Donor {
        name: "maverick",
        archive: "vehicles_flyers",
        folds: false,
        kind: Kind::Helicopter,
        // it has skids
        wheelbase: 0.0,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (0, 3), (2, 3), (2, 1)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 7), (0, 8), (0, 6)], keep: &[(1, 4)], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (0, 3), (2, 3), (2, 1)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 7), (0, 8), (0, 6)], keep: &[(1, 4)], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (0, 1), (0, 3), (2, 1), (2, 2)], &[(0, 8)], &[(0, 2)]], covers: &[(0, 6), (0, 7), (0, 5)], keep: &[(1, 4)], shaders: LOW },
            Slot { file: 2, level: 0, jobs: [&[(0, 0)], &[], &[(0, 6)], &[(0, 4)]], covers: &[], keep: &[(0, 3), (0, 5)], shaders: FAR },
        ],
    },
    Donor {
        name: "shamal",
        archive: "vehicles_flyers",
        folds: false,
        kind: Kind::Plane,
        wheelbase: 8.57,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(1, 1), (2, 0), (2, 1), (0, 1), (0, 0)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 8), (0, 6), (0, 7), (0, 5)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(1, 1), (2, 0), (2, 1), (0, 1), (0, 0)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 8), (0, 6), (0, 7), (0, 5)], keep: &[], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (2, 0), (2, 1), (0, 0), (0, 1)], &[(0, 9)], &[(0, 2)]], covers: &[(0, 8), (0, 6), (0, 7), (0, 5)], keep: &[], shaders: LOW },
            far(&[(0, 7)], &[(0, 6)]),
        ],
    },
    // it has one propeller, and its third wheel is at the tail
    Donor {
        name: "duster",
        archive: "vehicles_flyers",
        folds: false,
        kind: Kind::Plane,
        wheelbase: 5.89,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(1, 1), (2, 1), (2, 0), (2, 2), (0, 1)], &[(0, 5)], &[(0, 3)]], covers: &[(0, 4)], keep: &[(1, 3)], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(1, 1), (2, 1), (2, 2), (2, 0), (0, 0)], &[(0, 5)], &[(0, 3)]], covers: &[(0, 4)], keep: &[(1, 3)], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (2, 1), (2, 2), (2, 0), (0, 0)], &[(0, 5)], &[(0, 3)]], covers: &[(0, 4)], keep: &[(1, 3)], shaders: LOW },
            Slot { file: 2, level: 0, jobs: [&[(0, 0)], &[], &[(0, 5), (0, 6)], &[(0, 4)]], covers: &[], keep: &[(0, 3)], shaders: FAR },
        ],
    },
];

pub(crate) static BOATS: [Donor; 2] = [
    Donor {
        name: "squalo",
        archive: "vehicles_boats_speed",
        folds: false,
        kind: Kind::Boat,
        wheelbase: 0.0,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(1, 0)], &[(1, 1), (2, 1), (1, 2), (2, 3), (2, 0)], &[(0, 10)], &[(0, 4)]], covers: &[(0, 9), (0, 8), (0, 7)], keep: &[(1, 6), (1, 7)], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(1, 0)], &[(1, 1), (2, 1), (1, 2), (2, 3), (2, 0)], &[(0, 9)], &[(0, 4)]], covers: &[(0, 8), (0, 7)], keep: &[(1, 6), (1, 7)], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(1, 0)], &[(1, 1), (2, 1), (1, 2), (2, 3), (2, 0)], &[(0, 8)], &[(0, 4)]], covers: &[(0, 7), (0, 6)], keep: &[(1, 6), (1, 7)], shaders: LOW },
            Slot { file: 2, level: 0, jobs: [&[(0, 0)], &[], &[(0, 7)], &[(0, 5)]], covers: &[], keep: &[(0, 3), (0, 4)], shaders: FAR },
        ],
    },
    // a jet ski. It has no glass
    Donor {
        name: "seashark",
        archive: "vehicles_boats_sports",
        folds: false,
        kind: Kind::Boat,
        wheelbase: 0.0,
        tinted: &[],
        slots: [
            Slot { file: 0, level: 0, jobs: [&[(0, 0)], &[(0, 2), (0, 3)], &[], &[(0, 4)]], covers: &[(0, 12)], keep: &[(0, 10), (0, 11)], shaders: NEAR },
            Slot { file: 1, level: 0, jobs: [&[(0, 0)], &[(0, 2), (0, 3)], &[], &[(0, 4)]], covers: &[(0, 10)], keep: &[(0, 8), (0, 9)], shaders: NEAR },
            Slot { file: 1, level: 1, jobs: [&[(0, 0)], &[(0, 2), (0, 3)], &[], &[(0, 4)]], covers: &[(0, 9)], keep: &[(0, 7), (0, 8)], shaders: LOW },
            far(&[], &[]),
        ],
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_has_a_row_and_a_donor() {
        for k in [Kind::Car, Kind::Bike, Kind::Helicopter, Kind::Plane, Kind::Boat, Kind::Quad, Kind::Truck, Kind::Trailer] {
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
        // a plane on floats is one too, and only its fit says that it can't be converted
        assert_eq!(Kind::of_bones(["elevator_l", "rudder", "prop_1"].into_iter()), Some(Kind::Plane));
        assert_eq!(Kind::of_bones(["static_prop", "rudder", "handlebars"].into_iter()), Some(Kind::Boat));
        // a quad and a truck that can swim are no planes, and with a part that flies they still are
        for one in ["handlebars", "wheel_lm1", "static_prop", "moving_prop"] {
            assert_eq!(Kind::almost(["wheel_lf", "rudder", one].into_iter()), None, "{one}");
            assert!(Kind::almost(["wheel_lf", "rudder", "prop_1", one].into_iter()).is_some_and(|w| w.starts_with("it looks like a plane")), "{one}");
        }
        assert!(Kind::almost(["wheel_lf", "rudder"].into_iter()).is_some_and(|w| w.contains("no bone elevator_l")));
        assert_eq!((Kind::one_of("7"), Kind::one_of("12")), (Some("a motorbike"), None));
        assert_eq!(listed(|r| r.many.into()), "cars, motorbikes, helicopters, planes, boats, quads, semi trucks and trailers");
        assert_eq!([and(&["a"]), and(&["a", "b", "c"]), and::<&str>(&[])], ["a", "a, b and c", ""]);
    }

    #[test]
    fn a_boat_and_its_trailer_are_two_kinds() {
        // a trailer that carries a boat, also when a bone of the boat came along
        let trailer = ["chassis", "attach_male", "wheel_lr", "wheel_rr", "static_prop"];
        for bones in [&trailer[..4], &trailer] {
            assert_eq!((Kind::of_bones(bones.iter().copied()), Kind::almost(bones.iter().copied())), (Some(Kind::Trailer), None), "{bones:?}");
        }
        // a boat that can be put on one has no wheels
        assert_eq!(Kind::of_bones(["chassis", "static_prop", "rudder", "attach_male"].into_iter()), Some(Kind::Boat));
        assert_ne!(Kind::of_bones(["chassis", "static_prop", "rudder", "wheel_lr", "wheel_rr"].into_iter()), Some(Kind::Boat));
    }
}
