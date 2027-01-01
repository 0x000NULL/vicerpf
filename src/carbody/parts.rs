//! Tuning parts of a GTA V car as parts of the new one, for `vicerpf gta5 addon`: the bumpers.
//!
//! In both games such a part is a model of its own, and it hides the bone it takes the place of. The mod's carcols.meta
//! says which. The model here is a small stock part with one geometry for the paint and one for the trim, both on its
//! first bone: it gets the meshes, a new name, and the looks of the car whose paint and trim it has.

use super::*;
use roxmltree::{Document, Node};

/// The stock part the new ones are made from. Its box for collisions stays its own.
static SKIRT: Donor = Donor {
    name: "feroci_skirts_l_01",
    archive: "vehicles_cars_sedan",
    folds: false,
    kind: Kind::Car,
    wheelbase: 0.0,
    tinted: &[],
    slots: [
        slot(0, 0, carkinds::NEAR),
        slot(1, 0, carkinds::NEAR),
        slot(1, 1, carkinds::LOW),
        slot(2, 0, carkinds::LOW),
    ],
};

const fn slot(file: usize, level: usize, shaders: [u32; 4]) -> Slot {
    Slot { file, level, jobs: [&[(0, 1)], &[(0, 0)], &[], &[]], covers: &[], keep: &[], shaders }
}

/// The car whose paint and trim it has, and its slot with the same materials for each of the part's. Its far file has all
/// in one geometry, so the part's takes the looks of the level before that.
const LIKE: (&str, [usize; 4]) = ("feroci", [0, 1, 2, 2]);
/// The most vertices the paint and the trim get each. The last two levels are for a car that is further away.
const ROOM: [usize; 4] = [MOST_VERTICES, MOST_VERTICES, 3_000, 800];
/// How often the stock part has its name: as a hash and as text.
const NAMED: [usize; 2] = [5, 4];
/// The most parts a car gets. Its longest name leaves two digits.
const MOST: usize = 99;
/// The longest name that is shown in the shop.
const LONGEST: usize = 60;

/// The types of part that come over: GTA V's word, the slot here, and a name for one that has none.
const TYPES: [(&str, &str, &str); 2] = [("VMT_BUMPER_F", "bumper_f", "Front bumper"), ("VMT_BUMPER_R", "bumper_r", "Rear bumper")];

/// What was left out, with why.
type Left = Vec<(String, String)>;

/// A part the mod has for the car.
#[derive(Debug, PartialEq)]
pub struct Wanted {
    /// its model's name in the mod
    pub model: String,
    pub file: PathBuf,
    /// the slot of the shop it goes in
    pub slot: &'static str,
    /// its name in the shop
    pub shown: String,
    /// the car's bones that are not drawn with it on
    pub hides: Vec<String>,
}

/// A part of the new car.
#[derive(Clone, Debug, Default)]
pub struct Part {
    /// counts from 1
    pub number: usize,
    pub slot: &'static str,
    pub shown: String,
    /// the bones of the new car that are not drawn with it on
    pub hides: Vec<String>,
    /// the lowest and the highest corner of the box its model is in
    pub room: [[f64; 3]; 2],
    /// its three files: what each has after the part's name, and the file
    pub files: Vec<(String, Vec<u8>)>,
}

/// Where the car's body is on the donor, for the parts that go on it.
pub struct Seat {
    fit: Fit,
    /// the car has liveries, so its paint has a place in them
    signed: bool,
    /// the donor's bone for each bone of the car, and whether something of the car is on it
    homes: HashMap<String, (String, bool)>,
}

/// The name of the model of part `n`, always as long as the stock one's, as the file also says how long it is.
pub fn model_name(new: &str, n: usize) -> String {
    format!("{new}_{n:0>width$}", width = SKIRT.name.len().saturating_sub(new.len() + 1))
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn text<'a>(n: Node<'a, '_>, name: &str) -> &'a str {
    child(n, name).and_then(|c| c.text()).unwrap_or("").trim()
}

fn list<'a, 'i>(n: Node<'a, 'i>, name: &str) -> impl Iterator<Item = Node<'a, 'i>> {
    child(n, name).into_iter().flat_map(|c| c.children()).filter(|c| c.has_tag_name("Item"))
}

/// The name of a part in the shop. Most mods write it out. One that only has the key of a text gets `plain` and its number.
fn shown(label: &str, plain: &str, n: usize) -> String {
    let label: String = label.chars().filter(|c| !c.is_control()).take(LONGEST).collect();
    let words = label.contains(' ') || label.chars().any(char::is_lowercase) && !label.contains('_');
    if words { label.trim().to_string() } else { format!("{plain} {n}") }
}

/// The parts the .meta files `metas` have for the car `model`, with their models among `yfts`.
pub fn wanted(metas: &[(PathBuf, String)], model: &str, yfts: &[PathBuf]) -> (Vec<Wanted>, Left) {
    let docs: Vec<Document> = metas.iter().filter_map(|m| Document::parse(&m.1).ok()).collect();
    let all = |tag: &'static str| docs.iter().flat_map(move |d| d.descendants().filter(move |n| n.has_tag_name(tag)));
    let (mut out, mut left) = (Vec::<Wanted>::new(), Left::new());
    let mut names: BTreeSet<&str> = BTreeSet::new();
    for car in all("variationData").flat_map(|v| v.children()).filter(|c| text(*c, "modelName").eq_ignore_ascii_case(model)) {
        names.extend(list(car, "kits").filter_map(|k| k.text()).map(str::trim));
    }
    let mut kits: Vec<Node> = Vec::new();
    for kit in all("Kits").flat_map(|k| k.children()).filter(|k| k.has_tag_name("Item")) {
        // a folder can have the same file twice
        if names.iter().any(|n| n.eq_ignore_ascii_case(text(kit, "kitName"))) && !kits.iter().any(|k| text(*k, "kitName").eq_ignore_ascii_case(text(kit, "kitName"))) {
            kits.push(kit);
        }
    }
    let mut others = 0;
    for part in kits.iter().flat_map(|k| list(*k, "visibleMods")) {
        let Some((_, slot, plain)) = TYPES.iter().find(|t| t.0 == text(part, "type")) else {
            others += 1;
            continue;
        };
        let name = text(part, "modelName");
        let n = out.iter().filter(|w| w.slot == *slot).count() + 1;
        let shown = shown(text(part, "modShopLabel"), plain, n);
        let mut no = |why: String| left.push((format!("tuning part {shown}"), why));
        if name.is_empty() || name.eq_ignore_ascii_case("null") {
            no("it has no model, it only takes a part of the car off".into());
            continue;
        }
        let mut files = yfts.iter().filter(|p| p.file_stem().is_some_and(|s| s.eq_ignore_ascii_case(name)));
        let file = match (files.next(), files.next()) {
            (Some(f), None) => f.clone(),
            (None, _) => {
                no(format!("{name}.yft is not in the folder"));
                continue;
            }
            (Some(a), Some(b)) => {
                no(format!("{} and {} have the same name", a.display(), b.display()));
                continue;
            }
        };
        if out.len() == MOST {
            no(format!("a car gets {MOST} parts at most"));
            continue;
        }
        if list(part, "linkedModels").next().is_some() {
            no("it comes without the other models that go with it".into());
        }
        let hides = list(part, "turnOffBones").filter_map(|b| b.text()).map(|b| b.trim().to_ascii_lowercase()).collect();
        out.push(Wanted { model: name.to_string(), file, slot, shown, hides });
    }
    if others > 0 {
        left.push(("the other tuning parts".into(), format!("only bumpers come over yet, and {others} are something else")));
    }
    (out, left)
}

impl Seat {
    pub(super) fn new(car: &yft::Body, done: Done, signed: bool) -> Result<Seat> {
        let (virt, d) = modpack::sized(&done.files[0]).context("it is not a sized resource")?;
        let donor = bones(&R { d, virt: virt as usize })?;
        let names = numbers(&donor);
        let used: BTreeSet<&str> = done.levels.iter().flat_map(|l| &l.puts).flat_map(|p| &p.mesh.vertices).filter_map(|v| v.bone.as_deref()).collect();
        let homes = (0..car.bones.len()).rev().map(|i| {
            let on = home(&car.bones, i, &names);
            let drawn = used.contains(on.as_str());
            (car.bones[i].name.to_ascii_lowercase(), (on, drawn))
        });
        Ok(Seat { homes: homes.collect(), signed, fit: done.fit })
    }

    /// The bones of the new car to hide for those of the old one. One with nothing on it needs no hiding. What has no bone
    /// of its own on the donor is a part of the body there, and can't go without the rest.
    fn hides(&self, bones: &[String]) -> Result<Vec<String>> {
        let mut out = Vec::new();
        for b in bones {
            let Some((on, drawn)) = self.homes.get(b) else { continue };
            let own = [b.as_str(), renamed(b)].iter().any(|n| on == n || on.strip_suffix("_mesh") == Some(n));
            ensure!(own, "the car's own {b} can't be taken off, so both would be there: this donor has no bone for it");
            if *drawn && !out.contains(on) {
                out.push(on.clone());
            }
        }
        Ok(out)
    }
}

/// Puts the name `new` in a file of the stock part.
fn rename(d: &mut [u8], new: &str) -> Result<()> {
    let old = SKIRT.name.as_bytes();
    ensure!(new.len() == old.len(), "the name {new} is not as long as that of the stock part");
    let (from, to) = (joaat(SKIRT.name).to_le_bytes(), joaat(new).to_le_bytes());
    let mut n = [0; 2];
    for w in d.chunks_exact_mut(4).filter(|w| **w == from) {
        w.copy_from_slice(&to);
        n[0] += 1;
    }
    let at: Vec<usize> = d.windows(old.len()).enumerate().filter(|(_, w)| *w == old).map(|(i, _)| i).collect();
    for &i in &at {
        d[i..i + old.len()].copy_from_slice(new.as_bytes());
    }
    n[1] = at.len();
    ensure!(n == NAMED, "{} has its name {} and {} times, not {} and {}: this game has another version of it", SKIRT.name, n[0], n[1], NAMED[0], NAMED[1]);
    Ok(())
}

/// Puts all of `more` in `soup`. Everything of a part follows one bone.
fn join(soup: &mut Soup, more: Soup) {
    let first = soup.positions.len() as u32;
    soup.bones.extend(vec![0; more.positions.len()]);
    soup.positions.extend(more.positions);
    soup.normals.extend(more.normals);
    soup.uvs.extend(more.uvs);
    soup.triangles.extend(more.triangles.iter().map(|t| t.map(|v| first + v)));
    if soup.names.is_empty() {
        soup.names = more.names;
    }
}

/// What the mesh has no value for yet, from the closest vertex of the geometry it gets its looks of. The stock part's own
/// vertices are on the side of another car.
fn lend(r: &R, g: usize, mesh: &mut Mesh) -> Result<()> {
    let own = model::geometry(r, g, 0)?;
    let at: Vec<_> = own.positions.iter().map(|p| p.map(f64::from)).collect();
    let near = Nearest::new(&at);
    let sets: [Option<&Vec<[f32; 2]>>; 4] = std::array::from_fn(|k| if k == 0 { own.uvs.as_ref() } else { own.more_uvs.get(k - 1)?.as_ref() });
    let colours = [24, 25].map(|s| colours(r, g, s));
    for v in &mut mesh.vertices {
        let i = near.find(v.position);
        for (to, set) in v.uv.iter_mut().zip(sets) {
            *to = to.or_else(|| set?.get(i).map(|u| u.map(f64::from)).filter(|u| u.iter().all(|c| c.is_finite())));
        }
        for (to, set) in v.colours.iter_mut().zip(&colours) {
            *to = to.or_else(|| set.as_ref()?.get(i).copied());
        }
    }
    Ok(())
}

/// The paint and the trim of a level of the part. What is seen through or gives light on it has no place here: it goes with
/// the trim, as it would be a hole.
fn surfaces(car: &yft::Body, level: &[yft::BodyPart], fit: &Fit) -> ([Soup; 2], Sorted) {
    let mut sorted = sort(car, level, fit, &HashMap::new(), &BTreeSet::new(), false, true);
    let [paint, mut trim, glass, lamps] = std::mem::take(&mut sorted.jobs);
    for (j, soup) in [(GLASS, glass), (LAMPS, lamps)] {
        sorted.clear += soup.triangles.len();
        if !soup.triangles.is_empty() {
            sorted.extras[j].insert(JOBS[j].to_string());
            join(&mut trim, soup);
        }
    }
    ([paint, trim], sorted)
}

/// All of a job in one geometry with at most `room` vertices.
fn one_mesh(soup: &Soup, room: usize) -> Option<Cut> {
    let any = |_: &str| true;
    let whole = cut(soup, &any, 1);
    if whole.rest == 0 && whole.vertices() <= room {
        return Some(whole);
    }
    lighter(soup, &any, 1, [MOST_TRIANGLES, room]).or_else(|| coarser(soup, &any, room))
}

/// The lowest and the highest corner of the box all of `levels` is in.
fn around(levels: &[Level]) -> [[f64; 3]; 2] {
    let all = levels.iter().flat_map(|l| &l.puts).flat_map(|p| &p.mesh.vertices).map(|v| v.position);
    all.fold([[f64::MAX; 3], [f64::MIN; 3]], |[low, high], p| [std::array::from_fn(|k| low[k].min(p[k])), std::array::from_fn(|k| high[k].max(p[k]))])
}

/// What `build` gives: the files, what will look wrong, and the box of the model.
type Built = (Vec<Vec<u8>>, BTreeSet<String>, [[f64; 3]; 2]);

/// The three files of the part `car` under the name `new`, in the order of `ENDS`, what will look wrong on it, and its box.
/// `template` are the files of the stock part, and `like` those of the car it has its looks of.
fn build(template: &[(Vec<u8>, usize)], like: &[(Vec<u8>, usize)], seat: &Seat, car: &mut yft::Body, new: &str) -> Result<Built> {
    // it shows no livery, and then its paint is where the car's is that shows none
    car.signs.iter_mut().for_each(|s| *s = None);
    car.shift = seat.signed.then_some([0.0; 2]);
    let looks = named(LIKE.0)?;
    let mut files = template.to_vec();
    for (d, _) in &mut files {
        rename(d, new)?;
    }
    let (mut levels, mut wrong) = (Vec::new(), BTreeSet::new());
    for (s, slot) in SKIRT.slots.iter().enumerate() {
        let (blocks, virt) = (&mut files[slot.file].0, template[slot.file].1);
        let found = SOURCES[s].iter().filter(|&&k| k < car.levels.len()).find_map(|&k| {
            let (soups, sorted) = surfaces(car, &car.levels[k], &seat.fit);
            soups.iter().any(|j| !j.triangles.is_empty()).then_some((k, soups, sorted))
        });
        let (k, soups, sorted) = found.context("none of its triangles have a shader that comes over")?;
        for (j, what) in [(GLASS, "glass"), (LAMPS, "lamps")] {
            if !sorted.extras[j].is_empty() {
                wrong.insert(format!("its {what} can't be seen through and give no light"));
            }
        }
        wrong.extend(sorted.others.keys().map(|s| format!("what has the shader {s} is missing")));
        let mut level = Level { from: Some(k), ..Level::default() };
        let from = &looks.slots[LIKE.1[s]];
        let r = R { d: &like[from.file].0, virt: like[from.file].1 };
        let on = |j: usize| geometry(&r, from.level, from.jobs[j][0]);
        let paint = colours(&r, on(PAINT)?, 24).unwrap_or_default();
        for (j, soup) in soups.iter().enumerate().filter(|(_, soup)| !soup.triangles.is_empty()) {
            let cut = one_mesh(soup, ROOM[s]).with_context(|| format!("its {} can't be made light enough for level {}{}", JOBS[j], ENDS[slot.file], slot.level))?;
            let mesh = cut.meshes.first().with_context(|| format!("its {} has no triangles left", JOBS[j]))?;
            let mut mesh = colour(&r, on(j)?, j, mesh);
            if j == TRIM {
                one_panel(&r, on(j)?, looks.tinted, &paint, &mut mesh);
                mesh.vertices.iter_mut().filter(|_| seat.signed).for_each(|v| v.uv[2] = Some(SPOT));
            }
            lend(&r, on(j)?, &mut mesh)?;
            mesh.vertices.iter_mut().for_each(|v| v.bone = None);
            let at = slot.jobs[j][0];
            *blocks = carwrite::write(blocks, virt, Place { level: slot.level, model: at.0, geometry: at.1 }, &mesh, false).with_context(|| format!("its {}", JOBS[j]))?;
            level.written[j] = mesh.triangles.len();
            level.puts.push(Put { job: j, at, mesh });
        }
        let put: Vec<At> = level.puts.iter().map(|p| p.at).collect();
        empty(blocks, virt, slot.level, &put)?;
        fold(blocks, virt, slot.level, &put)?;
        levels.push(level);
    }
    let files: Vec<Vec<u8>> = files.iter().map(|(d, virt)| carwrite::to_sized(d, *virt)).collect();
    for (f, file) in files.iter().enumerate() {
        let slots: Vec<_> = SKIRT.slots.iter().zip(&levels).filter(|(s, _)| s.file == f).collect();
        read_back(file, &slots).with_context(|| format!("{new}{} does not read back", ENDS[f]))?;
    }
    Ok((files, wrong, around(&levels)))
}

/// The parts `wanted` for the car `new` whose body is at `seat`: each with its three files in the order of `ENDS`, what will
/// look wrong, and what was left out.
#[allow(clippy::type_complexity)]
pub fn make(exe: &Exe, game: &Path, seat: &Seat, new: &str, wanted: &[Wanted]) -> Result<(Vec<(Part, Vec<(&'static str, Vec<u8>)>)>, Vec<String>, Left)> {
    let (template, like) = (stock(exe, game, &SKIRT)?, stock(exe, game, named(LIKE.0)?)?);
    let one = |w: &Wanted, n: usize| -> Result<_> {
        let hides = seat.hides(&w.hides)?;
        let (files, wrong, room) = build(&template, &like, seat, &mut load(&w.file)?, &model_name(new, n))?;
        Ok((Part { number: n, slot: w.slot, shown: w.shown.clone(), hides, room, files: Vec::new() }, files, wrong))
    };
    let all: Vec<_> = wanted.par_iter().enumerate().map(|(i, w)| one(w, i + 1)).collect();
    let (mut out, mut looks, mut left) = (Vec::new(), Vec::new(), Left::new());
    for (w, made) in wanted.iter().zip(all) {
        match made {
            Ok((part, files, wrong)) => {
                looks.extend(wrong.iter().map(|l| format!("the part {}: {l}", w.shown)));
                out.push((part, ENDS.into_iter().zip(files).collect()));
            }
            Err(e) => left.push((format!("tuning part {}", w.shown), format!("{e:#}"))),
        }
    }
    Ok((out, looks, left))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KITS: &str = "<CVehicleModelInfoVarGlobal><Kits>
        <Item><kitName>1_other_modkit</kitName><visibleMods><Item><modelName>other_bumper</modelName><type>VMT_BUMPER_F</type></Item></visibleMods></Item>
        <Item><kitName>2_vrcar_modkit</kitName><visibleMods>
            <Item><modelName>VRCAR_bump_a</modelName><modShopLabel>Black Trim Bumper</modShopLabel><linkedModels /><turnOffBones><Item>Bumper_F</Item><Item>misc_a</Item></turnOffBones><type>VMT_BUMPER_F</type></Item>
            <Item><modelName>vrcar_bump_b</modelName><modShopLabel>VRCAR_BUMF2</modShopLabel><linkedModels><Item>vrcar_light</Item></linkedModels><type>VMT_BUMPER_F</type></Item>
            <Item><modelName>null</modelName><modShopLabel>No Bumper</modShopLabel><type>VMT_BUMPER_R</type></Item>
            <Item><modelName>vrcar_gone</modelName><modShopLabel /><type>VMT_BUMPER_R</type></Item>
            <Item><modelName>vrcar_twice</modelName><modShopLabel>Twice</modShopLabel><type>VMT_BUMPER_R</type></Item>
            <Item><modelName>vrcar_rear</modelName><modShopLabel>Rear_two</modShopLabel><type>VMT_BUMPER_R</type></Item>
            <Item><modelName>vrcar_wing</modelName><type>VMT_SPOILER</type></Item>
            <Item><modelName>vrcar_skirt</modelName><type>VMT_SKIRT</type></Item>
        </visibleMods></Item></Kits></CVehicleModelInfoVarGlobal>";

    fn of_car(kit: &str) -> String {
        format!("<CVehicleModelInfoVariation><variationData><Item><modelName>VrCar</modelName><kits><Item>{kit}</Item></kits></Item><Item><modelName>other</modelName><kits><Item>1_other_modkit</Item></kits></Item></variationData></CVehicleModelInfoVariation>")
    }

    fn named_files(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(|n| Path::new("stream").join(format!("{n}.yft"))).collect()
    }

    /// The bumpers of the car's own kit come over, and every other part says why not.
    #[test]
    fn the_bumpers_of_a_kit_are_found() {
        let metas = |kit: &str| [("carvariations.meta", of_car(kit)), ("carcols.meta", KITS.to_string()), ("again/carcols.meta", KITS.to_string())].map(|(p, t)| (PathBuf::from(p), t));
        let files = named_files(&["vrcar", "vrcar_bump_a", "VRCAR_BUMP_B", "vrcar_rear", "vrcar_twice", "b/vrcar_twice", "other_bumper", "vrcar_wing"]);
        let (found, left) = wanted(&metas("2_VRCAR_modkit"), "vrcar", &files);
        let got: Vec<_> = found.iter().map(|w| (w.slot, &*w.shown, w.file.file_name().unwrap().to_str().unwrap(), w.hides.join(" "))).collect();
        assert_eq!(got, [("bumper_f", "Black Trim Bumper", "vrcar_bump_a.yft", "bumper_f misc_a".to_string()), ("bumper_f", "Front bumper 2", "VRCAR_BUMP_B.yft", String::new()), ("bumper_r", "Rear bumper 1", "vrcar_rear.yft", String::new())]);
        let why = |n: &str| left.iter().find(|l| l.0 == n).unwrap_or_else(|| panic!("{n}: {left:?}")).1.clone();
        assert!(why("tuning part Front bumper 2").contains("without the other models"));
        assert!(why("tuning part No Bumper").contains("no model"));
        assert!(why("tuning part Rear bumper 1").contains("vrcar_gone.yft is not in the folder"));
        assert!(why("tuning part Twice").contains("have the same name"));
        assert!(why("the other tuning parts").contains("2 are something else"));
        assert_eq!(left.len(), 5);
        // a car without a kit has no parts, and neither has one whose kit isn't there
        for m in [&metas("0_default_modkit")[..], &metas("x")[1..], &[]] {
            assert_eq!(wanted(m, "vrcar", &files), (Vec::new(), Vec::new()));
        }
    }

    #[test]
    fn a_part_has_a_name_as_long_as_the_stock_ones() {
        assert_eq!(model_name("r", 7), "r_0000000000000007");
        assert_eq!(model_name("fifteen_letters", MOST), "fifteen_letters_99");
        assert!(["r", "fifteen_letters"].iter().all(|n| model_name(n, 1).len() == SKIRT.name.len()));
        let old = joaat(SKIRT.name).to_le_bytes();
        let file = |hashes: usize, texts: usize| [vec![old; hashes].concat(), vec![[SKIRT.name.as_bytes(), b"_hi\0..."].concat(); texts].concat()].concat();
        let mut d = file(5, 4);
        rename(&mut d, "fifteen_letters_99").unwrap();
        assert!(d[..20].chunks(4).all(|w| w == joaat("fifteen_letters_99").to_le_bytes()));
        assert_eq!(d[20..].chunks(25).filter(|t| t == b"fifteen_letters_99_hi\0...").count(), 4);
        assert!(rename(&mut file(5, 4), "short").is_err());
        for (h, t) in [(4, 4), (6, 4), (5, 3), (0, 0)] {
            assert!(format!("{:#}", rename(&mut file(h, t), "fifteen_letters_99").unwrap_err()).contains("another version"), "{h} {t}");
        }
    }

    /// A part hides the bones the new car has for the ones the mod names, once each. What is drawn with the whole body can't go.
    #[test]
    fn a_part_hides_the_new_cars_bones() {
        let homes = [("bumper_f", "bumper_f", true), ("bonnet", "bonnet_mesh", true), ("misc_a", "bodyshell", true), ("misc_b", "bumper_f", true), ("boot", "boot", false)];
        let fit = || Fit { scale: 1.0, shift: [0.0; 3], wheels: Vec::new(), rotors: Vec::new() };
        let seat = Seat { fit: fit(), signed: false, homes: homes.map(|(b, on, drawn)| (b.to_string(), (on.to_string(), drawn))).into() };
        let hides = |b: &[&str]| seat.hides(&b.iter().map(|b| b.to_string()).collect::<Vec<_>>());
        assert_eq!(hides(&["bumper_f", "bumper_f", "bonnet"]).unwrap(), ["bumper_f", "bonnet_mesh"]);
        // one the car doesn't have, and one with nothing on it
        assert!(hides(&["misc_z", "boot"]).unwrap().is_empty());
        for b in ["misc_a", "misc_b"] {
            assert!(format!("{:#}", hides(&["bumper_f", b]).unwrap_err()).contains(&format!("the car's own {b} can't be taken off")));
        }
    }

    #[test]
    fn a_part_without_room_gets_lighter() {
        // a sheet of 40 by 40 squares
        let at = |x: u32, y: u32| y * 41 + x;
        let positions: Vec<_> = (0..41 * 41).map(|i| [(i % 41) as f64 / 40.0, (i / 41) as f64 / 40.0, 0.0]).collect();
        let soup = |from: f64| Soup {
            bones: vec![0; positions.len()],
            names: vec!["bodyshell".into()],
            normals: vec![[0.0, 0.0, 1.0]; positions.len()],
            uvs: vec![[0.5; 2]; positions.len()],
            positions: positions.iter().map(|p| [p[0] + from, p[1], p[2]]).collect(),
            triangles: (0..1600).flat_map(|i| [(i % 40, i / 40)]).flat_map(|(x, y)| [[at(x, y), at(x + 1, y), at(x + 1, y + 1)], [at(x, y), at(x + 1, y + 1), at(x, y + 1)]]).collect(),
            ..Soup::default()
        };
        let (whole, less) = (one_mesh(&soup(0.0), MOST_VERTICES).unwrap(), one_mesh(&soup(0.0), 500).unwrap());
        assert_eq!((whole.meshes.len(), whole.meshes[0].triangles.len()), (1, 3200));
        assert!(less.meshes.len() == 1 && less.vertices() <= 500 && !less.meshes[0].triangles.is_empty(), "{}", less.vertices());
        let mut both = soup(0.0);
        join(&mut both, soup(5.0));
        assert_eq!((both.positions.len(), both.bones.len(), both.triangles.len()), (3362, 3362, 6400));
        assert_eq!(both.positions[both.triangles[3200][0] as usize], [5.0, 0.0, 0.0]);
    }
}
