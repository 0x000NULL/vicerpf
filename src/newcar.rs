//! A new car made from one the game has: the mod folder with its record, kit, layout, class items, handling, shown name
//! and models under a name of its own. The functions on bytes take one file each, so another source of cars can use them.

use crate::carbody::parts::{model_name, Part};
use crate::livery::Livery;
use crate::modpack::resource_file;
use crate::{catalog, lang, mods, pso, Ctx};
use anyhow::{bail, ensure, Context, Result};
use rayon::prelude::*;
use roxmltree::{Document, Node};
use serde_json::{json, Value};
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::ops::Range;
use std::path::Path;
use vicerpf_core::hash::{joaat, name64};
use vicerpf_core::rpf::{Archive, Entry};
use vicerpf_core::write;

/// The archive with every car's records.
pub const METADATA: &str = "packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf";
const HANDLING: &str = "data.rpf/data/vehiclehandling.zmt";
const TEXTS: &str = "data.rpf/data/lang/american_final.rpf";
const CLASSES: &str = "levels.rpf/levels/americas/vehicles/";

// item types
const CAR: &str = "_0xE59AA857";
const KIT: &str = "_0x78814510";
const LAYOUT: &str = "_0x51019114";
const PART: &str = "_0x0CAEF606";
const ELEMENT: &str = "_0x77F2B89E";
/// A wrap: its `data` names its picture, an item of the car's vehicleinfostr.
const WRAP: &str = "_0x44CC9D8C";
const CLASS_ITEMS: [&str; 2] = ["_0x35113883", "_0x06B510A2"];
// lists
const ITEMS: &str = "_0xB411FA7E";
const HANDLINGS: &str = "_0xD7D2768D";
const STOCK_CARS: &str = "_0x8FAF0800";
/// The files with car records the game reads, in vehiclecontent.
const CAR_FILES: &str = "_0xBDA5F9F5";
const CLASS_FILES: &str = "_0x7DF6A53C";
/// Two more lists of car names in vehiclecontent, by their paths under the root: the light files, and a priority list.
const NAMED_IN: [&str; 2] = ["_0x413E2BC6/Item/_0x478ACA9A", "_0x38C23167/Item/_0x2FD9EC14"];
/// Fields that name data the stock car shares, such as another car's or a sound: the new car keeps the stock car's name
/// in them, because nothing with its own name is there.
const KEPT: [&str; 3] = ["_0x907E59CD", "_0x1D2A64A8", "_0x30EEAC0E"];
/// The other files a car can have in its folder. Its record holds the hash of the path of each but the last.
const OTHER_FILES: [&str; 4] = ["vehicleinfostr", "hullinfo", "handlinginfo", "lights"];
// fields
const MODEL_NAME: &str = "_0x0B939623";
const TEXTURE_NAME: &str = "_0xC07308CA";
const CAR_HANDLING: &str = "_0xEC41BD9C";
const GAME_NAME: &str = "_0x120E5836";
const CLASS: &str = "_0x886C418D";
const KIT_CAR: &str = "_0x9629979A";
const LABEL: &str = "_0x73B59518";
const LAYOUT_KIT: &str = "_0x7204A391";
const HANDLING_NAME: &str = "_0x93DB5464";
const HANDLING_PARENT: &str = "_0x49A01A86";
const HANDLING_RECORDS: &str = "_0x41C8DEC7";
const LAYOUT_PARTS: &str = "_0xE89B8540";
const LAYOUT_COLOUR: &str = "_0x5BDC13E3";
const KIT_PARTS: &str = "_0x381BAF1B";
/// A kit also names choices: items with a list of parts to pick one from.
const KIT_CHOICES: &str = "_0xAB8E6E7D";
const CHOICE: &str = "_0x63368D27";
const CHOICE_PARTS: &str = "_0xBF340AAB";
const ELEMENT_MODEL: &str = "_0x8605BF0E";
/// The bone an element is on, and the bones of the car that are not drawn with it.
const ELEMENT_BONE: &str = "_0x079BABA7";
const ELEMENT_HIDES: &str = "_0x2B490AB7";
/// The wraps a shop part puts on the car.
const PART_WRAPS: &str = "_0x61E1E572";
/// The two slots the game's own wraps are in, the better one first, and what a wrap in it has in its field `_0xB5317599`.
const WRAP_SLOTS: [(&str, &str); 2] = [("0x46268FEE", "1"), ("0x805D8F10", "0")];
/// What a wrap's `data` names, in the car's own `vehicleinfostr`.
const PICTURE: &str = "_0xB07176AB";
/// The textures of a picture: a pattern, the mask and the colours.
const TEXTURES: [&str; 3] = ["_0x4363C5D0", "_0x8AA8268C", "_0x5985B36D"];
/// The colours and the finish of a wrap's slots, by the field of the colour: three lists of 32, one slot each.
const SLOTS: [&str; 3] = ["_0xD6E7BE1F", "_0x984CB76A", "_0x877C2010"];
/// A slot as the game's own wraps with a mask and colours have it: all but the three that the mask's red picks.
const SLOT: [(&str, &str); 4] = [(SLOT_COLOUR, "0x9872324C"), ("_0xDD222AEF", "0xBBE2B9FD"), (SLOT_FINISH, "0xE4DF46D5"), ("_0xDB0F3F7C", "0x494B44AB")];
/// Three names in a wrap's picture, as the sentinelclassic2's with a mask and colours has them. What they name is not known.
const PICTURE_LOOK: [(&str, &str); 3] = [("_0x8366A224", NO_NAME), ("_0xD23ABE1A", "0x9E3B7264"), ("_0xAF45AAEB", "0x4EF6BC16")];
const SLOT_COLOUR: &str = "_0x328F860C";
const SLOT_FINISH: &str = "_0xA609A79A";
/// What those three have else, in the first list.
const SLOTS_WORN: [(usize, &str, &str); 6] = [(16, SLOT_COLOUR, "0xFECA9F48"), (16, SLOT_FINISH, GLOSS), (17, SLOT_COLOUR, "0xB1AA3045"), (17, SLOT_FINISH, GLOSS), (18, SLOT_COLOUR, "0x685DE4EF"), (18, SLOT_FINISH, GLOSS)];
/// The hash of gloss.
const GLOSS: &str = "0xB66AF745";
/// The pattern most of the wraps all cars share have. New cars wear such a wrap in the game and show no pattern.
const PLAIN_PATTERN: &str = "d98c994fe77a0e79";
/// The two stores a car's textures are in, by the lowest bit of their names' hash.
const TEXTURE_STORES: &str = "data/ttdb/vehicles/ttdb_vehicles_loose_";

/// What puts loose things on a car, like crates, bags or dirt. A part names it in the same list as its wraps.
const LOAD: &str = "_0x8F58F964";
/// The one a layout names without a part.
const LAYOUT_LOAD: &str = "_0x618C23A5";
/// The files all cars share with parts that have a load, a model or a wrap with a pattern. The wheels, the brakes and the plates are not here: a new
/// car takes those from the game.
const SHARED: [&str; 33] = [
    "aerials", "animscript_boat_radars", "animscript_boat_winds", "bonnets", "bumper_r", "curbfeelers", "flags",
    "intakes", "interiors", "lights_bonnet", "lights_front", "lights_roof", "lights_truckbed", "liverys",
    "mudflaps", "plaques", "police_platereaders", "policescanners", "propsets_cargo", "propsets_exterior",
    "propsets_interior", "searchlights", "seats", "shifters", "sirens_exts", "sirens_interior", "sirens_roofs",
    "snorkels", "spoilers", "steerings", "tow_secmotion", "towbars", "truckbeds",
];
/// The game's number plates and their frames are parts in a file all cars share. A layout of a car names one of each, or
/// `NO_PLATE`, or none.
const PLATES: &str = "_common/plates";
const PLATE_SLOTS: [&str; 2] = ["0xA239AC32", "0xE6190438"];
const NO_PLATE: &str = "0x6ACCED78";

/// The hash of an item without a name, and of a field that names nothing.
const NO_NAME: &str = "0x00000000";

/// A field by its plain name, as the XML shows it without a name list.
fn tag(name: &str) -> String {
    format!("_0x{:08X}", joaat(name))
}

/// A name's hash as a field of text or a number shows it.
fn hash(name: &str) -> String {
    format!("0x{:08X}", joaat(name))
}

/// A model's name64 as its field shows it: the eight bytes as they are stored.
fn model_hex(name: &str) -> String {
    name64(name).to_le_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

fn kit_name(new: &str) -> String {
    format!("{new}_kit")
}

fn layout_name(new: &str) -> String {
    format!("{new}_layout")
}

/// The part that holds the car's body, and the element in it that names the model.
fn chassis_name(new: &str) -> String {
    format!("{new}_chassis")
}

fn body_name(new: &str) -> String {
    format!("{new}_body")
}

/// The new car's own name for an item the donor has as `old`, a hash as the XML shows it. None for an item without a name.
fn own_name(new: &str, old: &str) -> Option<u32> {
    let old = u32::from_str_radix(old.strip_prefix("0x")?, 16).ok().filter(|h| *h != 0)?;
    Some(joaat(&format!("{new}_{old:08x}")))
}

/// The text label of the new car's shown name, in its kit.
pub fn label(new: &str) -> String {
    format!("{new}_name")
}

/// Every text label the new car names: its kit's, and its own name, which its record's game name is.
fn labels(new: &str) -> [String; 2] {
    [new.to_string(), label(new)]
}

pub fn check_name(new: &str) -> Result<()> {
    let fits = (1..=15).contains(&new.len()) && new.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
    ensure!(fits, "{new:?} can't be a car's name: use 1 to 15 of a-z, 0-9 and _");
    ensure!(crate::safe(new) == new, "{new:?} can't be a car's name: Windows keeps it for a device");
    let hash = new.strip_prefix("0x").is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()));
    ensure!(!hash, "{new:?} can't be a car's name: it reads as a number, not a name");
    Ok(())
}

/// A data file as XML with every name and hash as a number, so the same file reads the same with any name list.
/// `d` is an ordinary file, or a resource as a loose file (RSC8), as `Game::load` gives it.
fn xml(d: &[u8]) -> Result<String> {
    let (virt, body) = resource_file(d.to_vec());
    pso::to_xml(&body, virt.unwrap_or(0), &crate::psin::Dict(&|_: u32| None))?.context("not a data file vicerpf reads")
}

/// `d` with the edited `x` put in: a resource comes back as a loose one (RSC8), any other file as it is.
fn put(d: &[u8], x: &str) -> Result<Vec<u8>> {
    let (virt, body) = resource_file(d.to_vec());
    let Some(virt) = virt else { return pso::apply(d, 0, x) };
    ensure!(d.starts_with(b"RSC8"), "a sized resource file (VRES): give a loose one, as `cat --loose` writes it");
    let new = pso::apply(&body, virt, x)?;
    // the physical block keeps its length
    let virt = (virt + new.len() as u64).checked_sub(body.len() as u64).context("the changed resource is too short")?;
    write::loose_resource(&d[8..16], &new, Some(virt))
}

fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(name))
}

fn text<'a>(n: Node<'a, '_>, name: &str) -> &'a str {
    child(n, name).and_then(|c| c.text()).unwrap_or("").trim()
}

/// The typed items of the root's list `list`.
fn items<'a, 'i>(doc: &'a Document<'i>, list: &str) -> Result<Vec<Node<'a, 'i>>> {
    let l = child(doc.root_element(), list).with_context(|| format!("it has no list {list}"))?;
    Ok(l.children().filter(Node::is_element).collect())
}

fn is(n: &Node, ty: &str) -> bool {
    n.attribute("type") == Some(ty)
}

/// Changes to parts of an XML text that don't overlap.
#[derive(Default)]
struct Edits(Vec<(Range<usize>, String)>);

impl Edits {
    /// Gives the field `name` of `item` a new text.
    fn set(&mut self, item: Node, name: &str, value: &str) -> Result<()> {
        let f = child(item, name).with_context(|| format!("the item has no field {name}"))?;
        let attrs: String = f.attributes().map(|a| format!(" {}=\"{}\"", a.name(), a.value())).collect();
        self.0.push((f.range(), format!("<{name}{attrs}>{value}</{name}>")));
        Ok(())
    }

    /// Gives each text in `item` that is a name in `names` the new one, but for those in a field of `KEPT`.
    fn names(&mut self, item: Node, names: &HashMap<&str, String>) {
        for t in item.descendants().filter(Node::is_text) {
            if let Some(new) = names.get(t.text().unwrap_or("").trim()) {
                if !t.ancestors().any(|a| KEPT.contains(&a.tag_name().name())) {
                    self.0.push((t.range(), new.clone()));
                }
            }
        }
    }

    /// Gives an `<Item>` of a plain list a new text.
    fn put(&mut self, item: Node, value: &str) {
        self.0.push((item.range(), format!("<Item>{value}</Item>")));
    }

    fn delete(&mut self, item: Node) {
        let at = item.range().start + 1 + item.tag_name().name().len();
        self.0.push((at..at, " delete=\"1\"".into()));
    }

    fn apply(mut self, text: &str) -> String {
        self.0.sort_by_key(|e| std::cmp::Reverse(e.0.start));
        let mut s = text.to_string();
        for (r, new) in self.0 {
            s.replace_range(r, &new);
        }
        s
    }
}

/// Puts `new` where the bytes of `old` are in `d`, at every fourth byte. Returns how often.
fn swap<const N: usize>(d: &mut [u8], old: [u8; N], new: [u8; N]) -> usize {
    let at: Vec<usize> = (0..d.len()).step_by(4).filter(|o| d[*o..].starts_with(&old)).collect();
    for o in &at {
        d[*o..*o + N].copy_from_slice(&new);
    }
    at.len()
}

/// Gives a file the new car's name wherever it has the donor's as a model or as a hash.
fn rename(d: &mut [u8], donor: &str, new: &str) -> usize {
    swap(d, name64(donor).to_le_bytes(), name64(new).to_le_bytes()) + swap(d, joaat(donor).to_le_bytes(), joaat(new).to_le_bytes())
}

/// A car's own file with its record, a kit and a layout, cut and renamed.
#[derive(Debug)]
pub struct Info {
    pub bytes: Vec<u8>,
    /// the class number the game sorts the car under
    pub class: u32,
    /// the pictures its wraps name, still under the donor's names
    pictures: HashSet<String>,
}

/// The car record of `donor` in its file.
fn car_record<'a, 'i>(list: &[Node<'a, 'i>], donor: &str) -> Option<Node<'a, 'i>> {
    list.iter().copied().find(|i| is(i, CAR) && text(*i, MODEL_NAME).eq_ignore_ascii_case(donor))
}

/// The texts of `fields` in the car record of `donor`, empty where it has none.
pub fn record(d: &[u8], donor: &str, fields: &[&str]) -> Result<Vec<String>> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let car = car_record(&items(&doc, ITEMS)?, donor).with_context(|| format!("it has no car record of {donor}"))?;
    Ok(fields.iter().map(|f| text(car, f).to_string()).collect())
}

/// What a car with a body of its own has different from its donor.
#[derive(Default)]
pub struct Own {
    /// fields of the car record, with their new text
    pub record: Vec<(String, String)>,
    /// the body colour, ARGB
    pub colour: Option<u32>,
    /// the slots whose part the new body already has in it, as their hash: the layout loses it
    pub without: Vec<u32>,
    /// the shop loses every part that has a model, but for the chassis: they are made for the donor's body
    pub bare: bool,
    /// the body has another shape than the donor's. The loads and the parts with a model that only fit the donor's go
    pub other_shape: bool,
    /// the car keeps the donor's wraps, under names of its own. They are made for the donor's body, so only a car with
    /// that body can have them
    pub wraps: bool,
    /// the types of record the changes in `handling` need: one the donor's handling lacks comes from its nearest parent
    pub records: Vec<&'static str>,
    /// changes to the new handling record
    pub handling: Vec<Value>,
    /// liveries, as wraps of its own. It has the first of them on
    pub liveries: Vec<Livery>,
    /// tuning parts with a model of their own, for the shop. They take the place of the donor's in the same slot
    pub parts: Vec<Part>,
}

/// The name of the shop part for tuning part `n`, by which a script puts it on the car.
pub fn part_name(new: &str, n: usize) -> String {
    format!("{new}_part_{n}")
}

/// The text label of tuning part `n`.
fn part_label(new: &str, n: usize) -> String {
    format!("{new}_part_{n}_name")
}

/// The name of the shop part of livery `n`, by which a script puts it on the car.
pub fn livery_part(new: &str, n: usize) -> String {
    format!("{new}_wrappart_{n}")
}

fn livery_wrap(new: &str, n: usize) -> String {
    format!("{new}_wrap_{n}")
}

fn livery_picture(new: &str, n: usize) -> String {
    format!("{new}_wrappic_{n}")
}

/// The text label of livery `n`.
fn livery_label(new: &str, n: usize) -> String {
    format!("{new}_livery_{n}")
}

/// The names of the mask and the colours of livery `n`.
fn livery_textures(new: &str, n: usize) -> [String; 2] {
    ["mask", "color"].map(|t| format!("{new}_livery_{n}_{t}"))
}

/// The entries of the plain list `l` of an item, none where it has no such list.
fn entries<'a, 'i>(n: Node<'a, 'i>, l: &str) -> impl Iterator<Item = Node<'a, 'i>> {
    child(n, l).into_iter().flat_map(|c| c.children()).filter(Node::is_element)
}

/// The names of the wraps in a car's file, and of every item that names one of them, straight or through another item.
/// The game loads and drops their pictures with the car. A copy that shares a picture's name with its donor can be left
/// with the picture of a car that is gone, and the game crashes on it. So a new car has none of these under the donor's
/// names. A name of 0 is no name: every empty field reads the same.
fn wraps<'a>(list: &[Node<'a, '_>]) -> HashSet<&'a str> {
    let name = tag("name");
    let real = |n: &&str| !n.is_empty() && *n != NO_NAME;
    let mut out: HashSet<&str> = list.iter().filter(|i| is(i, WRAP)).map(|i| text(*i, &name)).filter(real).collect();
    loop {
        let named = |i: &Node| i.descendants().any(|f| f.is_element() && (f.parent() != Some(*i) || !f.has_tag_name(name.as_str())) && f.text().is_some_and(|t| out.contains(t.trim())));
        let own = |i: &Node| [CAR, KIT, LAYOUT].iter().any(|t| is(i, t));
        let more: Vec<&str> = list.iter().filter(|i| !own(i) && named(i)).map(|i| text(*i, &name)).filter(|n| real(n) && !out.contains(n)).collect();
        if more.is_empty() {
            return out;
        }
        out.extend(more);
    }
}

/// The items of `list` whose name is in `among` and that `from` names, straight or through another one of them, without
/// those in `keep`.
fn reached<'a, 'i>(list: &[Node<'a, 'i>], keep: &[Node<'a, 'i>], from: Vec<&'a str>, among: &HashSet<&str>) -> Vec<Node<'a, 'i>> {
    let name = tag("name");
    let (mut out, mut seen, mut todo) = (Vec::new(), HashSet::new(), from);
    while let Some(n) = todo.pop() {
        if !among.contains(n) || !seen.insert(n) {
            continue;
        }
        for i in list.iter().filter(|i| text(**i, &name) == n && !keep.contains(i)) {
            out.push(*i);
            todo.extend(texts(*i));
        }
    }
    out
}

/// Every text in an item.
fn texts<'a>(i: Node<'a, '_>) -> Vec<&'a str> {
    i.descendants().filter(Node::is_text).filter_map(|t| t.text()).map(str::trim).collect()
}

/// The new car's own names for `items`, by the names they have.
fn own_names<'a>(items: &[Node<'a, '_>], new: &str) -> HashMap<&'a str, String> {
    let name = tag("name");
    items.iter().filter_map(|i| { let old = text(*i, &name); Some((old, format!("0x{:08X}", own_name(new, old)?))) }).collect()
}

/// Gives the new car a chassis part and a body element of its own, which name its own model: the donor's name the
/// donor's. Returns where the two are in `list`.
fn own_body(e: &mut Edits, list: &[Node], layout: Node, donor: &str, new: &str, own: &Own) -> Result<[usize; 2]> {
    let (name, elements) = (tag("name"), tag("elements"));
    let of = |n: Node<'_, '_>, l: &str| -> Vec<String> { entries(n, l).map(|i| i.text().unwrap_or("").trim().to_string()).collect() };
    let worn = of(layout, LAYOUT_PARTS);
    let body = list.iter().position(|i| is(i, ELEMENT) && text(*i, ELEMENT_MODEL) == model_hex(donor)).with_context(|| format!("it has no element with the model of {donor}: pick another donor"))?;
    let body_id = text(list[body], &name);
    let part = list.iter().position(|i| is(i, PART) && worn.iter().any(|w| w == text(*i, &name)) && of(*i, &elements).iter().any(|x| x == body_id));
    let part = part.with_context(|| format!("its layout has no part with the body of {donor}: pick another donor"))?;
    e.set(list[body], &name, &hash(&body_name(new)))?;
    e.set(list[body], ELEMENT_MODEL, &model_hex(new))?;
    e.set(list[part], &name, &hash(&chassis_name(new)))?;
    for i in entries(list[part], &elements).filter(|i| i.text().unwrap_or("").trim() == body_id) {
        e.put(i, &hash(&body_name(new)));
    }
    if let Some(c) = own.colour {
        e.set(layout, LAYOUT_COLOUR, &c.to_string())?;
    }
    Ok([body, part])
}

/// The number plates and the frames in the game's shared file, each kind in the order of `PLATE_SLOTS`. A part without an
/// element draws nothing and is left out.
fn plate_parts(d: &[u8]) -> Result<[HashSet<String>; 2]> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let list = items(&doc, ITEMS)?;
    let (name, slot) = (tag("name"), tag("slot"));
    let of = |s: &str| list.iter().filter(|i| is(i, PART) && text(**i, &slot) == s && entries(**i, &tag("elements")).next().is_some()).map(|i| text(*i, &name).to_string()).collect();
    Ok(PLATE_SLOTS.map(of))
}

/// The wraps in `list` with a pattern of their own.
fn patterned<'a>(list: &[Node<'a, '_>]) -> HashSet<&'a str> {
    let (name, data, none) = (tag("name"), tag("data"), "0".repeat(16));
    let pictures: HashSet<_> = list.iter().filter(|i| !["", &none, PLAIN_PATTERN].contains(&text(**i, TEXTURES[0]))).map(|i| text(*i, &name)).collect();
    list.iter().filter(|i| is(i, WRAP) && pictures.contains(text(**i, &data))).map(|i| text(*i, &name)).collect()
}

/// The names of the parts in `list` that only fit a stock car: the ones with a load, the ones with a model other than
/// `body`'s, and the ones with a wrap that has a pattern of its own. With them come those in `shared`, and the choices in
/// `list` that have one of these.
fn stock_parts(list: &[Node], body: &str, shared: &[HashSet<String>; 3]) -> [HashSet<String>; 3] {
    let (name, none) = (tag("name"), "0".repeat(16));
    let loads: HashSet<_> = list.iter().filter(|i| is(i, LOAD)).map(|i| text(*i, &name)).collect();
    let models: HashSet<_> = list.iter().filter(|i| is(i, ELEMENT) && !["", &none, body].contains(&text(**i, ELEMENT_MODEL))).map(|i| text(*i, &name)).collect();
    [(PART_WRAPS.to_string(), loads, &shared[0]), (tag("elements"), models, &shared[1]), (PART_WRAPS.to_string(), patterned(list), &shared[2])].map(|(l, of, shared)| {
        let names = |ty: &str, l: &str, of: &dyn Fn(&str) -> bool| -> Vec<String> {
            let has = |i: &&Node| is(i, ty) && entries(**i, l).any(|e| of(e.text().unwrap_or("").trim()));
            list.iter().filter(has).map(|i| text(*i, &name).to_string()).collect()
        };
        let mut out = shared.clone();
        out.extend(names(PART, &l, &|n| of.contains(n)));
        let choices = names(CHOICE, CHOICE_PARTS, &|n| out.contains(n));
        out.extend(choices);
        out
    })
}

/// `stock_parts` of the files all cars share. One can name what is in another.
fn shared_parts(files: &[String]) -> Result<[HashSet<String>; 3]> {
    let docs = files.iter().map(|x| Ok(Document::parse(x)?)).collect::<Result<Vec<_>>>()?;
    let mut all = Vec::new();
    for d in &docs {
        all.extend(items(d, ITEMS)?);
    }
    Ok(stock_parts(&all, "", &Default::default()))
}

/// What `layout` has to name to have a number plate, when it has none: the plate of the first of `others` with one, and
/// its frame when `layout` has no frame. The game takes a stock car's layout by chance, and only some have no plate. A
/// new car has just one.
fn plate_for<'a>(layout: Node, others: &[Node<'a, '_>], plates: &[HashSet<String>; 2]) -> Vec<&'a str> {
    fn of<'a>(l: Node<'a, '_>, kind: &HashSet<String>) -> Option<&'a str> {
        entries(l, LAYOUT_PARTS).filter_map(|i| i.text()).map(str::trim).find(|t| kind.contains(*t))
    }
    let [plate, frame] = plates;
    if of(layout, plate).is_some() {
        return Vec::new();
    }
    let Some((from, p)) = others.iter().find_map(|l| Some((*l, of(*l, plate)?))) else { return Vec::new() };
    let frame = if of(layout, frame).is_some() { None } else { of(from, frame) };
    [Some(p), frame].into_iter().flatten().collect()
}

/// The first kit of `donor` that has a layout, and its first layout.
fn kit_and_layout<'a, 'i>(list: &[Node<'a, 'i>], donor: &str) -> Result<(Node<'a, 'i>, Node<'a, 'i>)> {
    let kits: Vec<_> = list.iter().copied().filter(|i| is(i, KIT) && text(*i, KIT_CAR) == model_hex(donor)).collect();
    ensure!(!kits.is_empty(), "it has no kit of {donor}: pick another car to copy");
    // In cometretro, declasse500, devanity, hermes, jugular and stallion a layout's label is the same value as the name of a
    // part with a wrap, and `Edits::names` would rename it. It is never the first layout, the one taken here.
    let layout = |kit: Node| list.iter().copied().find(|i| is(i, LAYOUT) && text(*i, LAYOUT_KIT) == text(kit, &tag("name")));
    kits.iter().find_map(|k| Some((*k, layout(*k)?))).with_context(|| format!("it has no layout for a kit of {donor}: pick another car to copy"))
}

/// The text of a new item with everything `item` has, but for the fields `set` and the plain lists `lists`.
fn item_like(x: &str, item: Node, set: &[(&str, String)], lists: &[(&str, &[String])]) -> Result<String> {
    let x = &x[item.range()];
    let doc = Document::parse(x)?;
    let item = doc.root_element();
    let mut e = Edits::default();
    for (f, v) in set {
        e.set(item, f, v)?;
    }
    for (f, l) in lists {
        let old = child(item, f).with_context(|| format!("the item has no list {f}"))?;
        e.0.push((old.range(), format!("<{f} n=\"{}\">{}</{f}>", l.len(), l.iter().map(|i| format!("<Item>{i}</Item>")).collect::<String>())));
    }
    e.0.push((5..5, " new=\"1\"".into()));
    Ok(e.apply(x))
}

/// Puts `new` at the end of a list with something in it.
fn append(e: &mut Edits, list: Node, new: &[String]) -> Result<()> {
    let last = list.children().rfind(Node::is_element).context("a list with nothing in it")?;
    let n = list.attribute_node("n").with_context(|| format!("the list {} has no length", list.tag_name().name()))?;
    e.0.push((last.range().end..last.range().end, new.concat()));
    e.0.push((n.range_value(), (list.children().filter(Node::is_element).count() + new.len()).to_string()));
    Ok(())
}

/// `donor`'s vehicleinfo with a wrap and a shop part for each livery of `new`, all in the shop and the first on the car.
/// They are like a part of the donor's that is one wrap and nothing else, in the same slot, and have the names they keep.
fn with_liveries(d: &[u8], donor: &str, new: &str, liveries: &[usize]) -> Result<Vec<u8>> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let list = items(&doc, ITEMS)?;
    let (kit, layout) = kit_and_layout(&list, donor)?;
    let (name, slot, elements) = (tag("name"), tag("slot"), tag("elements"));
    let none = || format!("{donor} has no wrap in the shop, so it can't get the car's liveries either: pick another donor, or leave the .ytd files out");
    // the list that names a part's wraps has other things in it too, on the chassis most of all
    let real: HashSet<&str> = list.iter().filter(|i| is(i, WRAP)).map(|i| text(*i, &name)).collect();
    let wraps = |p: &Node| entries(*p, PART_WRAPS).filter(|i| i.text().is_some_and(|t| real.contains(t.trim()))).count();
    let parts: Vec<_> = list.iter().copied().filter(|i| is(i, PART) && wraps(i) > 0).collect();
    ensure!(!parts.is_empty(), none());
    // a new item needs one in the file with as much in its lists
    let alone = |p: &&Node| entries(**p, &elements).next().is_none() && entries(**p, PART_WRAPS).count() == 1;
    let (part, at, kind) = WRAP_SLOTS.iter().find_map(|(at, kind)| Some((*parts.iter().filter(alone).find(|p| text(**p, &slot) == *at)?, *at, *kind)))
        .with_context(|| format!("{donor} has no shop part that is one wrap and nothing else, so it can't get the car's liveries either: pick another donor, or leave the .ytd files out"))?;
    let wrap = *list.iter().find(|i| is(i, WRAP)).with_context(none)?;
    let mut made = Vec::new();
    for n in liveries.iter().copied() {
        let own = hash(&livery_wrap(new, n));
        // the values of the banshee's wrap that has a mask and colours
        let set = [(&*name, own.clone()), (&*tag("data"), hash(&livery_picture(new, n))), ("_0xB13F2C2F", "0x447688F1".into()), (&*tag("layout"), "0x91DC6B5F".into()), ("_0xB5317599", kind.into()), ("_0x1C690582", "false".into())];
        made.push(item_like(&x, wrap, &set, &[])?);
        let set = [(&*name, hash(&livery_part(new, n))), (&*slot, at.into()), (LABEL, hash(&livery_label(new, n))), ("_0x756CB465", NO_NAME.into()), ("_0x7A5C560D", NO_NAME.into()), ("_0x5F648F4F", "0".repeat(16))];
        made.push(item_like(&x, part, &set, &[(&elements, &[]), (PART_WRAPS, &[own])])?);
    }
    let mut e = Edits::default();
    append(&mut e, child(doc.root_element(), ITEMS).unwrap(), &made)?;
    let names: Vec<_> = liveries.iter().map(|n| format!("<Item new=\"1\">{}</Item>", hash(&livery_part(new, *n)))).collect();
    for (at, l, names) in [(kit, KIT_PARTS, &names[..]), (layout, LAYOUT_PARTS, &names[..1])] {
        append(&mut e, child(at, l).with_context(|| format!("its {} lists no parts", if at == kit { "kit" } else { "layout" }))?, names)?;
    }
    put(d, &e.apply(&x))
}

/// The shop part of `donor` in `slot` that one of the new car's can be like, and its element: one model that hangs on the
/// chassis and hides what it takes the place of.
fn part_like<'a, 'i>(list: &[Node<'a, 'i>], slot: &str) -> Option<[Node<'a, 'i>; 2]> {
    let (name, at, on) = (tag("name"), hash(slot), hash("chassis"));
    list.iter().filter(|i| is(i, PART) && text(**i, &tag("slot")) == at).find_map(|p| {
        let mut of = entries(*p, &tag("elements")).map(|i| i.text().unwrap_or("").trim());
        let (Some(id), None) = (of.next(), of.next()) else { return None };
        let e = list.iter().find(|i| is(i, ELEMENT) && text(**i, &name) == id)?;
        (text(*e, ELEMENT_BONE) == on && entries(*e, ELEMENT_HIDES).next().is_some()).then_some([*p, *e])
    })
}

/// Whether a new car made from `donor` can have a tuning part in `slot`.
pub fn takes_part(donor: &Donor, slot: &str) -> Result<bool> {
    let x = xml(&donor.info)?;
    let doc = Document::parse(&x)?;
    Ok(part_like(&items(&doc, ITEMS)?, slot).is_some())
}

/// `donor`'s vehicleinfo with a shop part for each of `parts`, and an element with its model, all in the kit under the names
/// they keep. The car has none of them on.
fn with_tuning(d: &[u8], donor: &str, new: &str, parts: &[Part]) -> Result<Vec<u8>> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let list = items(&doc, ITEMS)?;
    let (kit, _) = kit_and_layout(&list, donor)?;
    let (name, elements) = (tag("name"), tag("elements"));
    let (mut made, mut names) = (Vec::new(), Vec::new());
    for p in parts {
        let [part, element] = part_like(&list, p.slot).with_context(|| format!("{donor} has no part with a model of its own in the slot {}", p.slot))?;
        let (id, model) = (hash(&part_name(new, p.number)), model_name(new, p.number));
        made.push(item_like(&x, element, &[(&*name, hash(&model)), (ELEMENT_MODEL, model_hex(&model))], &[])?);
        made.push(item_like(&x, part, &[(&*name, id.clone()), (LABEL, hash(&part_label(new, p.number)))], &[(&elements, &[hash(&model)])])?);
        names.push(format!("<Item new=\"1\">{id}</Item>"));
    }
    let mut e = Edits::default();
    append(&mut e, child(doc.root_element(), ITEMS).unwrap(), &made)?;
    append(&mut e, child(kit, KIT_PARTS).context("its kit lists no parts")?, &names)?;
    let d = put(d, &e.apply(&x))?;
    // a new item has lists as long as those of the one it is like, so they get their own length after that
    let x = xml(&d)?;
    let doc = Document::parse(&x)?;
    let list = items(&doc, ITEMS)?;
    let mut e = Edits::default();
    for p in parts {
        let of = |ty: &str, n: String| list.iter().copied().find(|i| is(i, ty) && text(*i, &name) == n).context("a new item is gone");
        let element = of(ELEMENT, hash(&model_name(new, p.number)))?;
        entries(of(PART, hash(&part_name(new, p.number)))?, PART_WRAPS).for_each(|i| e.delete(i));
        let mut hides = p.hides.iter().map(|b| hash(b));
        for i in entries(element, ELEMENT_HIDES) {
            match hides.next() {
                Some(h) => e.put(i, &h),
                None => e.delete(i),
            }
        }
        let more: Vec<_> = hides.map(|h| format!("<Item new=\"1\">{h}</Item>")).collect();
        if !more.is_empty() {
            append(&mut e, child(element, ELEMENT_HIDES).unwrap(), &more)?;
        }
    }
    put(&d, &e.apply(&x))
}

/// Why a new car made from `donor` can't have liveries, when it can't.
pub fn check_liveries(donor: &Donor) -> Result<()> {
    with_liveries(&donor.info, &donor.name, "new", &[1])?;
    let (_, d) = donor.other.iter().find(|o| o.0 == OTHER_FILES[0]).with_context(|| format!("{} has no file with the pictures of its wraps: pick another donor", donor.name))?;
    with_pictures(d, "new", &[1]).map(|_| ())
}

/// `donor`'s vehicleinfostr with the picture of each livery of `new`.
fn with_pictures(d: &[u8], new: &str, liveries: &[usize]) -> Result<Vec<u8>> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let list = items(&doc, ITEMS)?;
    let none = "0".repeat(16);
    // the nearest to one with a mask and colours, but no pattern
    let far = |i: &&Node| TEXTURES.iter().zip([false, true, true]).filter(|(t, want)| (text(**i, t) != none) != *want).count();
    let like = list.iter().filter(|i| is(i, PICTURE)).min_by_key(far).context("it has no picture of a wrap: pick another donor")?;
    let key = |t: &str| name64(t).to_le_bytes().iter().map(|b| format!("{b:02X}")).collect::<String>();
    let mut made = Vec::new();
    for n in liveries.iter().copied() {
        let [mask, colour] = livery_textures(new, n);
        let mut set = vec![(tag("name"), hash(&livery_picture(new, n)))];
        set.extend(TEXTURES.iter().zip([none.clone(), key(&mask), key(&colour)]).map(|(t, v)| (t.to_string(), v)));
        // how the sentinelclassic2's picture of that kind has them. The banshee's has 196608 in the first, and its part names a
        // second item beside the wrap. No part in the game has the one without the other
        set.extend([("0CA3D8DD", 0), ("C8972740", 262144), ("3B97F9DA", 65537), ("8E53DD5E", 1), ("523D6730", 1), ("4FE4A3FB", 1)].map(|(f, v)| (format!("_0x{f}"), v.to_string())));
        set.extend(["825BDF52", "75C34D79", "48922A39", "EA79B532", "FCE38E29", "F2F9F588", "1D00FFEB"].map(|f| (format!("_0x{f}"), "0".into())));
        set.extend(PICTURE_LOOK.map(|(f, v)| (f.into(), v.into())));
        let set: Vec<_> = set.iter().map(|(f, v)| (&**f, v.clone())).collect();
        made.push(with_slots(&item_like(&x, *like, &set, &[])?)?);
    }
    let mut e = Edits::default();
    append(&mut e, child(doc.root_element(), ITEMS).unwrap(), &made)?;
    put(d, &e.apply(&x))
}

/// The picture of a wrap with its slots as the sentinelclassic2's own has them. Most donors only have one with a pattern, whose
/// slots give the picture one flat colour.
fn with_slots(x: &str) -> Result<String> {
    let doc = Document::parse(x)?;
    let mut e = Edits::default();
    for (i, list) in SLOTS.iter().enumerate() {
        let slots: Vec<_> = child(doc.root_element(), list).with_context(|| format!("the picture of its wrap has no list {list}"))?.children().filter(Node::is_element).collect();
        ensure!(slots.len() == 32, "the picture of its wrap has {} slots, not 32", slots.len());
        for (k, slot) in slots.into_iter().enumerate() {
            for (field, usual) in SLOT {
                let worn = SLOTS_WORN.iter().find(|w| i == 0 && (w.0, w.1) == (k, field));
                e.set(slot, field, worn.map_or(usual, |w| w.2))?;
            }
        }
    }
    Ok(e.apply(x))
}

/// `donor`'s vehicleinfo cut to its record, its first kit that has a layout and that kit's first layout, all three
/// under `new`'s names. Everything else in them stays the donor's, but for the wraps and what `own` changes. The wraps go,
/// or with `own.wraps` come along: each one the car, its kit or its layout names, and the parts it is in. A layout without
/// one of `plates` gets that of another layout of the kit. With `own.other_shape` the loads go, and so do the parts with a
/// model that the layout names: the donor's own, and those in `shared` (`shared_parts`), where a wrap with a pattern is
/// enough too. The wraps of `own.liveries` and the parts of `own.parts` are in the file already, under names that stay
/// (`with_liveries`, `with_tuning`).
pub fn info(d: &[u8], donor: &str, new: &str, own: Option<&Own>, plates: &[HashSet<String>; 2], shared: &[HashSet<String>; 3]) -> Result<Info> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let list = items(&doc, ITEMS)?;
    let car = car_record(&list, donor).with_context(|| format!("it has no car record of {donor}"))?;
    let name = tag("name");
    let (kit, layout) = kit_and_layout(&list, donor)?;

    let mut e = Edits::default();
    let mut keep = vec![car, kit, layout];
    // the parts the car loses, and the one that gets a new name
    let (wraps, mut without, mut chassis) = (wraps(&list), Vec::new(), None);
    // the items with a wrap that it keeps, and their new names
    let (mut wrapped, mut names) = (Vec::new(), HashMap::new());
    let other = own.is_some_and(|o| o.other_shape);
    let liveries = own.map_or(&[][..], |o| &o.liveries);
    let parts = own.map_or(&[][..], |o| &o.parts);
    let mut mine: HashSet<String> = liveries.iter().flat_map(|l| [livery_wrap(new, l.number), livery_part(new, l.number)]).map(|n| hash(&n)).collect();
    mine.extend(parts.iter().flat_map(|p| [part_name(new, p.number), model_name(new, p.number)]).map(|n| hash(&n)));
    if let Some(own) = own {
        let [body, part] = own_body(&mut e, &list, layout, donor, new, own)?;
        keep.extend([list[body], list[part]]);
        if own.wraps || !mine.is_empty() {
            let among = wraps.iter().copied().filter(|_| own.wraps).chain(mine.iter().map(|n| &**n)).collect();
            wrapped = reached(&list, &keep, keep.iter().flat_map(|i| texts(*i)).collect(), &among);
            names = own_names(&wrapped, new);
            names.iter_mut().filter(|(old, _)| mine.contains(**old)).for_each(|(old, n)| *n = old.to_string());
            // these two have a name of their own already
            names.retain(|n, _| ![body, part].iter().any(|i| text(list[*i], &name) == *n));
        }
        // the part stays, so a wrap in it goes on its own, and a model made for the donor's body too. A wrap in the body
        // element stops the copy below.
        let body = text(list[body], &name);
        for i in entries(list[part], &tag("elements")) {
            let t = i.text().unwrap_or("").trim();
            if t != body && (other || wraps.contains(t) && !names.contains_key(t)) {
                e.delete(i);
            }
        }
        chassis = Some(text(list[part], &name));
        let slot = tag("slot");
        without.extend(list.iter().filter(|i| is(i, PART) && own.without.iter().any(|s| text(**i, &slot) == format!("0x{s:08X}"))).map(|i| text(*i, &name)));
        for (f, v) in &own.record {
            e.set(car, f, v)?;
        }
    }
    // what only fits the donor's body: with a load, and with a model
    let [loads, mut models, _] = if other { stock_parts(&list, &model_hex(donor), shared) } else { Default::default() };
    if other {
        models.retain(|n| !mine.contains(n));
        if child(layout, LAYOUT_LOAD).is_some() {
            e.set(layout, LAYOUT_LOAD, NO_NAME)?;
        }
    }
    let bare = own.is_some_and(|o| o.bare);
    // only the kit loses these
    let mut worn = Vec::new();
    if bare {
        worn.extend(list.iter().filter(|i| is(i, PART) && entries(**i, &tag("elements")).next().is_some()).map(|i| text(*i, &name)).filter(|n| !n.is_empty()));
    }
    // the donor's own part would hide what it has there, and that isn't there on another body
    let taken: HashSet<String> = parts.iter().map(|p| hash(p.slot)).collect();
    let theirs = list.iter().filter(|i| is(i, PART) && taken.contains(text(**i, &tag("slot"))) && entries(**i, &tag("elements")).next().is_some());
    worn.extend(theirs.map(|i| text(*i, &name)).filter(|n| !mine.contains(*n)));
    let others: Vec<_> = list.iter().copied().filter(|i| is(i, LAYOUT) && text(*i, LAYOUT_KIT) == text(kit, &name)).collect();
    let plate = plate_for(layout, &others, plates);
    if let (Some(last), false) = (entries(layout, LAYOUT_PARTS).last(), plate.is_empty()) {
        let (end, n) = (last.range().end, entries(layout, LAYOUT_PARTS).count() + plate.len());
        e.0.push((end..end, plate.iter().map(|p| format!("<Item new=\"1\">{p}</Item>")).collect()));
        let list = child(layout, LAYOUT_PARTS).and_then(|l| l.attribute_node("n")).context("its layout has a list of parts without a length")?;
        e.0.push((list.range_value(), n.to_string()));
    }
    for (at, l) in [(kit, KIT_PARTS), (kit, KIT_CHOICES), (layout, LAYOUT_PARTS)] {
        for i in entries(at, l) {
            let t = i.text().unwrap_or("").trim();
            if at == layout && !plate.is_empty() && t == NO_PLATE {
                e.delete(i);
            } else if chassis == Some(t) {
                e.put(i, &hash(&chassis_name(new)));
            } else if loads.contains(t) || models.contains(t) && (at == layout || bare) || other && at == layout && shared[2].contains(t) {
                e.delete(i);
            } else if wraps.contains(t) && !names.contains_key(t) || at == layout && without.contains(&t) || at == kit && worn.contains(&t) {
                e.delete(i);
            }
        }
    }
    let pictures = wrapped.iter().filter(|i| is(i, WRAP)).map(|i| text(*i, &tag("data")).to_string()).collect();
    keep.extend(&wrapped);
    keep.iter().for_each(|i| e.names(*i, &names));
    for i in &list {
        if !keep.contains(i) {
            e.delete(*i);
        }
    }
    for f in [MODEL_NAME, TEXTURE_NAME] {
        ensure!(child(car, f).is_some_and(|c| c.attribute("hex").is_none()), "the {f} of {donor} is not text: pick another car to copy");
        e.set(car, f, new)?;
    }
    e.set(car, CAR_HANDLING, &hash(new))?;
    e.set(car, GAME_NAME, &hash(new))?;
    e.set(kit, &name, &hash(&kit_name(new)))?;
    e.set(kit, KIT_CAR, &model_hex(new))?;
    e.set(kit, LABEL, &hash(&label(new)))?;
    e.set(layout, &name, &hash(&layout_name(new)))?;
    e.set(layout, LAYOUT_KIT, &hash(&kit_name(new)))?;
    e.set(layout, &tag("handling"), &hash(new))?;
    let class = own.and_then(|o| o.record.iter().find(|r| r.0 == CLASS)).map_or(text(car, CLASS), |r| &r.1);
    let class = class.parse().context("the car's class is not a number")?;
    let cut = put(d, &e.apply(&x))?;
    let made = xml(&cut)?;
    for i in items(&Document::parse(&made)?, ITEMS)? {
        if let Some(f) = i.descendants().find(|f| f.is_element() && f.text().is_some_and(|t| wraps.contains(t.trim()) && !mine.contains(t.trim()))) {
            bail!("the {} of {donor} names a wrap in {}, and it can't have a name of its own there: pick another car to copy", i.attribute("type").unwrap_or("item"), f.tag_name().name());
        }
    }
    // the handling and model names below the layout, and what the cut leaves in the file
    let mut bytes = cut.clone();
    rename(&mut bytes, donor, new);
    Ok(Info { bytes: put_back(&cut, bytes, &KEPT)?, class, pictures })
}

/// Gives `fields` of `d`, and everything in them, the text they have in `before`, the same file before `rename`.
fn put_back(before: &[u8], d: Vec<u8>, fields: &[&str]) -> Result<Vec<u8>> {
    let (old, x) = (xml(before)?, xml(&d)?);
    let texts = |x: &str| -> Result<Vec<Range<usize>>> {
        let doc = Document::parse(x)?;
        let own = doc.descendants().filter(|n| n.is_text() && n.ancestors().any(|a| fields.contains(&a.tag_name().name())));
        Ok(own.map(|n| n.range()).collect())
    };
    let (was, now) = (texts(&old)?, texts(&x)?);
    ensure!(was.len() == now.len(), "the new names change how the file reads: use another name");
    let mut e = Edits::default();
    e.0.extend(now.into_iter().zip(was).filter(|(n, w)| x[n.clone()] != old[w.clone()]).map(|(n, w)| (n, old[w].to_string())));
    if e.0.is_empty() {
        return Ok(d);
    }
    put(&d, &e.apply(&x))
}

/// The class item of a model that is only looked at: how it starts a list of three names, and its plain values, one after
/// the other. Most parts of the game's own cars have these, and the part the new ones are made from does.
const PLAIN: (&str, [&str; 7]) = ("0300000003000000", ["1", "2", "1", "false", "true", "true", "true"]);
/// Where that list is, whether the item is in use, a mark that few have, and the box of the model.
const CLASS_MODELS: [&str; 2] = ["_0xB7D899B8", "_0x2CB469C7"];
const CLASS_USED: &str = "_0x2E68A5C9";
const CLASS_MARK: [&str; 2] = ["_0x74077DD7", "_0x79C37FB0"];
const CLASS_BOX: &str = "_0x9C727D67";

fn is_plain(i: &Node) -> bool {
    let of = |[a, b]: [&str; 2]| child(*i, a).map_or("", |c| text(c, b));
    let values = i.descendants().skip(1).filter(|n| n.has_tag_name("Item") && n.attribute("n").is_none()).map(|n| n.text().unwrap_or("").trim());
    is(i, CLASS_ITEMS[0]) && text(*i, CLASS_USED) == "true" && of(CLASS_MARK) != "true" && of(CLASS_MODELS).starts_with(PLAIN.0) && values.eq(PLAIN.1)
}

/// How many tuning parts a new car made from `donor` has place for in its class file.
pub fn part_places(donor: &Donor) -> Result<usize> {
    let x = xml(&donor.class)?;
    let doc = Document::parse(&x)?;
    Ok(items(&doc, ITEMS)?.iter().filter(|i| text(**i, &tag("name")) != model_hex(&donor.name) && is_plain(i)).count())
}

/// A class file cut to the items of `donor`, under `new`'s name. The game loads no model that isn't in a class file, so each of
/// `parts` gets the item of a stock part, with its own name and box.
pub fn class(d: &[u8], donor: &str, new: &str, parts: &[Part]) -> Result<Vec<u8>> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let (name, own) = (tag("name"), model_hex(donor));
    let (mut e, mut kept) = (Edits::default(), Vec::new());
    let (mut left, mut lent) = (parts.iter(), Vec::new());
    for i in items(&doc, ITEMS)? {
        if text(i, &name) == own {
            e.set(i, &name, &model_hex(new))?;
            kept.push(i.attribute("type").unwrap_or(""));
        } else if let Some(p) = is_plain(&i).then(|| left.next()).flatten() {
            let model = model_name(new, p.number);
            e.set(i, &name, &model_hex(&model))?;
            let room = child(i, CLASS_BOX).context("its item of a part has no box")?;
            for (f, [x, y, z]) in ["min", "max"].map(tag).into_iter().zip(p.room.map(|c| c.map(|v| v as f32))) {
                e.set(room, &f, &format!("{x}, {y}, {z}, 0"))?;
            }
            lent.push((text(i, &name).to_string(), model));
        } else {
            e.delete(i);
        }
    }
    for t in CLASS_ITEMS {
        ensure!(kept.contains(&t), "it has no {t} of {donor}");
    }
    ensure!(lent.len() == parts.len(), "it has place for {} tuning parts, not for {}: pick another car to copy", lent.len(), parts.len());
    own_models(put(d, &e.apply(&x))?, donor, new, &lent)
}

/// One of the files the game loads and drops with a car, cut to the items under the car's own name and the pictures the
/// new car's wraps name, which get names of `new`, but for those of its liveries (`mine`). Any other item has a name the
/// donor's own file also has, and the game can keep the one of the two that is dropped first. Also returns the new names of
/// the pictures, by their old ones.
fn own_items(d: &[u8], donor: &str, new: &str, pictures: &HashSet<String>, mine: &HashSet<String>) -> Result<(Vec<u8>, HashMap<String, String>)> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let (name, own) = (tag("name"), model_hex(donor));
    let list = items(&doc, ITEMS)?;
    let mut e = Edits::default();
    let (mut keep, other): (Vec<_>, Vec<_>) = list.iter().copied().partition(|i| text(*i, &name) == own);
    ensure!(!keep.is_empty(), "it has no item of {donor}: pick another car to copy");
    if other.is_empty() {
        return Ok((d.to_vec(), HashMap::new()));
    }
    // a picture that names another item of the file takes it along
    let among: HashSet<_> = other.iter().map(|i| text(*i, &name)).filter(|n| !n.is_empty() && *n != NO_NAME).collect();
    let shown = reached(&list, &keep, among.iter().copied().filter(|n| pictures.contains(*n)).collect(), &among);
    let mut names = own_names(&shown, new);
    names.retain(|old, _| !mine.contains(*old));
    keep.extend(shown);
    keep.iter().for_each(|i| e.names(*i, &names));
    other.iter().filter(|i| !keep.contains(i)).for_each(|i| e.delete(*i));
    Ok((put(d, &e.apply(&x))?, names.into_iter().map(|(old, new)| (old.to_string(), new)).collect()))
}

/// Gives the wraps in a new car's file the new names of their pictures. A picture that isn't in the donor's own file keeps
/// its name.
fn own_pictures(d: &[u8], names: &HashMap<String, String>) -> Result<Vec<u8>> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let data = tag("data");
    let mut e = Edits::default();
    for i in items(&doc, ITEMS)?.into_iter().filter(|i| is(i, WRAP)) {
        if let Some(n) = names.get(text(i, &data)) {
            e.set(i, &data, n)?;
        }
    }
    put(d, &e.apply(&x))
}

/// Gives the items of a light file names of the new car, where they have a plain name. The new car's parts go on naming
/// the donor's lights: the game always has those loaded. A light without a name stays without one.
fn own_lights(d: &mut [u8], new: &str) -> Result<()> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let name = tag("name");
    for i in items(&doc, ITEMS)? {
        let old = text(i, &name);
        if let Some(n) = own_name(new, old) {
            swap(d, u32::from_str_radix(&old[2..], 16)?.to_le_bytes(), n.to_le_bytes());
        }
    }
    xml(d).context("it can't be read once its lights have names of the new car: pick another car to copy")?;
    Ok(())
}

/// The near, middle and far model of a car, as its class item lists them.
fn model_list(car: &str) -> Vec<u8> {
    ["_hi", "_mid", ""].iter().flat_map(|part| name64(&format!("{car}{part}")).to_le_bytes()).collect()
}

/// The class item of `donor` lists the car's three models by name. With the donor's names left in it the game draws only
/// the far model of `new`, at every distance. The same goes for the items `lent` to parts: each the old name of its far model,
/// the last of the three, as the XML shows it, and the part's model.
fn own_models(d: Vec<u8>, donor: &str, new: &str, lent: &[(String, String)]) -> Result<Vec<u8>> {
    let kind: Vec<u8> = d.iter().skip(8).take(8).copied().collect();
    let (virt, mut body) = resource_file(d);
    let old = model_list(donor);
    let at: Vec<usize> = (0..body.len()).step_by(8).filter(|o| body[*o..].starts_with(&old)).collect();
    ensure!(at.len() == 1, "it lists the near, middle and far model of {donor} {} times, not once", at.len());
    body[at[0]..at[0] + old.len()].copy_from_slice(&model_list(new));
    for (old, model) in lent {
        let old = u64::from_str_radix(old, 16).with_context(|| format!("{old} is not a model's name"))?.to_be_bytes();
        let list = model_list(model);
        let last = list.len() - old.len();
        let at: Vec<usize> = (last..body.len()).step_by(8).filter(|o| body[*o..].starts_with(&old)).collect();
        ensure!(at.len() == 1, "it lists the far model of a part {} times, not once", at.len());
        body[at[0] - last..at[0] + old.len()].copy_from_slice(&list);
    }
    match virt {
        Some(v) => write::loose_resource(&kind, &body, Some(v)),
        None => {
            pso::checksum(&mut body);
            Ok(body)
        }
    }
}

/// The name of the handling record `donor` uses, as its car record has it.
pub fn handling_name(donor: &Donor) -> Result<String> {
    Ok(record(&donor.info, &donor.name, &[CAR_HANDLING])?.remove(0))
}

/// The typed records of the handling item `i`.
fn kids<'a, 'i>(i: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
    child(i, HANDLING_RECORDS).into_iter().flat_map(|l| l.children()).filter(Node::is_element)
}

/// The record of type `ty` that the handling item `of` takes from its nearest parent that has one.
fn inherited<'a, 'i>(list: &[Node<'a, 'i>], of: Node<'a, 'i>, ty: &str) -> Option<Node<'a, 'i>> {
    // one name can be there twice, and parents in a ring end
    let (mut seen, mut todo) = (HashSet::from([text(of, HANDLING_NAME)]), VecDeque::from([text(of, HANDLING_PARENT)]));
    while let Some(name) = todo.pop_front() {
        if name.is_empty() || name == NO_NAME || !seen.insert(name) {
            continue;
        }
        for i in list.iter().filter(|i| text(**i, HANDLING_NAME) == name) {
            if let Some(k) = kids(*i).find(|k| is(k, ty)) {
                return Some(k);
            }
            todo.push_back(text(*i, HANDLING_PARENT));
        }
    }
    None
}

/// A patch that adds the handling records named `record` again under `new`. `record` is what the car record of `donor`
/// has in `CAR_HANDLING`: for some stock cars it is not the car's own name. A record only holds what differs from its
/// parent. Of each type in `need` it doesn't have, the copy gets the whole one of the nearest parent that has it. A type no
/// parent has stays away.
pub fn handling_patch(d: &[u8], donor: &str, record: &str, need: &[&str], new: &str) -> Result<Value> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let list = items(&doc, HANDLINGS)?;
    let types = |i: Node| kids(i).filter_map(|k| k.attribute("type")).map(str::to_string).collect::<Vec<_>>();
    // the game's file has the types in one order in every item
    let before = |a: &str, b: &str| {
        list.iter().any(|i| {
            let t = types(*i);
            t.iter().position(|t| t == a).is_some_and(|p| t[p..].iter().any(|t| t == b))
        })
    };
    ensure!(!list.iter().any(|i| text(*i, HANDLING_NAME) == hash(new)), "it already has a handling record named {new}: use another name");
    let mut patches = Vec::new();
    for i in list.iter().filter(|i| text(**i, HANDLING_NAME) == record) {
        let mut e = Edits::default();
        e.set(*i, HANDLING_NAME, &hash(new))?;
        let mut all: Vec<Node> = kids(*i).collect();
        let had = all.len();
        for t in need {
            if !all.iter().any(|k| is(k, t)) {
                if let Some(k) = inherited(&list, *i, t) {
                    let at = all.iter().position(|o| before(t, o.attribute("type").unwrap_or_default())).unwrap_or(all.len());
                    all.insert(at, k);
                }
            }
        }
        if let Some(l) = child(*i, HANDLING_RECORDS).filter(|_| all.len() > had) {
            let whole: String = all.iter().map(|k| &x[k.range()]).collect();
            e.0.push((l.range(), format!("<{HANDLING_RECORDS} n=\"{}\">{whole}</{HANDLING_RECORDS}>", all.len())));
        }
        let at = i.range().start;
        for (r, _) in &mut e.0 {
            *r = r.start - at..r.end - at;
        }
        let item = e.apply(&x[i.range()]);
        patches.push(json!({ "xpath": format!("/*/{HANDLINGS}"), "add": item }));
    }
    ensure!(!patches.is_empty(), "it has no handling record {record}, the one {donor} uses: pick another car to copy");
    Ok(json!({ "patches": patches }))
}

/// The first of the class files that has the items of `name` with its model. Each of `files` comes with its path.
fn first_class<T>(name: &str, files: impl Iterator<Item = (T, String, Result<Vec<u8>>)>) -> Result<(T, Vec<u8>)> {
    let mut why = Vec::new();
    for (of, path, d) in files {
        let d = d?;
        match class(&d, name, name, &[]) {
            Ok(_) => return Ok((of, d)),
            Err(e) => why.push(format!("{path}: {e:#}")),
        }
    }
    let why = if why.is_empty() { String::new() } else { format!(" ({})", why.join("; ")) };
    bail!("no class file under {CLASSES} has {name} with its model{why}: pick another car to copy")
}

/// The lists in `NAMED_IN` that have `car`, each by its path in the content list `d`. The path finds the list by the
/// car's name in it, so it still fits after another mod adds or removes a list.
fn named_in(d: &[u8], car: &str) -> Result<Vec<String>> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let mut on = Vec::new();
    for (outer, inner) in NAMED_IN.iter().filter_map(|l| l.split_once("/Item/")) {
        let lists = child(doc.root_element(), outer).into_iter().flat_map(|l| l.children()).filter_map(|i| child(i, inner));
        let mut names = lists.flat_map(|l| l.children()).filter(Node::is_element).filter_map(|i| i.text()).map(str::trim);
        if let Some(n) = names.find(|n| n.eq_ignore_ascii_case(car) || *n == hash(car)) {
            on.push(format!("{outer}/Item/{inner}[Item='{n}']"));
        }
    }
    Ok(on)
}

/// A patch that puts `new` and its files on the game's lists of cars, car files and class files, and on `lists`, the
/// ones in `NAMED_IN` that have the donor.
pub fn content_patch(new: &str, lists: &[String]) -> Value {
    let add = |list: &str, item: &str| json!({ "xpath": format!("/*/{list}"), "add": format!("<Item>{item}</Item>") });
    let mut patches = vec![add(CAR_FILES, &format!("{new}/vehicleinfo")), add(CLASS_FILES, &format!("{new}/vehicleclass")), add(STOCK_CARS, new)];
    patches.extend(lists.iter().map(|l| add(l, new)));
    json!({ "patches": patches })
}

/// The cars the content list patch `d` adds, each by its folder.
pub fn cars_added(d: &[u8]) -> Vec<String> {
    let Ok(v) = serde_json::from_slice::<Value>(d) else { return Vec::new() };
    let mut out = Vec::new();
    for p in v["patches"].as_array().into_iter().flatten() {
        if !p["xpath"].as_str().is_some_and(|x| x.contains(CAR_FILES)) {
            continue;
        }
        let Some(add) = p["add"].as_str() else { continue };
        let whole = format!("<r>{add}</r>");
        let Ok(doc) = Document::parse(&whole) else { continue };
        let names = doc.root_element().children().filter_map(|i| i.text()?.trim().strip_suffix("/vehicleinfo").map(str::to_ascii_lowercase));
        out.extend(names);
    }
    out
}

/// Where in a mod the patch of the content list is.
pub fn content_file() -> String {
    format!("{METADATA}/vehiclecontent.zmt{}", crate::patch::SUFFIX)
}

/// What a car in the game is made of.
pub struct Donor {
    pub name: String,
    /// its vehicleinfo, a loose resource (RSC8) in the game
    pub info: Vec<u8>,
    pub class: Vec<u8>,
    /// the other files of its folder it has, by their name in `OTHER_FILES`
    pub other: Vec<(String, Vec<u8>)>,
    /// the lists in `NAMED_IN` that have it, by their paths
    pub lists: Vec<String>,
    /// the number plates and their frames of all cars, as `plate_parts` gives them
    pub plates: [HashSet<String>; 2],
    /// the parts all cars share that only fit a stock car, as `shared_parts` gives them
    pub shared: [HashSet<String>; 3],
    pub handling: Vec<u8>,
    /// each model as a loose file, by what its name has after the car's (`.zft`, `_mid.zft`, `_hi.zft`)
    pub models: Vec<(String, Vec<u8>)>,
}

/// A mod folder that isn't written yet.
pub struct Package {
    pub name: String,
    pub shown: String,
    pub class: u32,
    /// every file but the manifest, by its place in the folder
    pub files: BTreeMap<String, Vec<u8>>,
}

/// The mod for a car `new`, shown as `shown`, with everything `donor` has, but for what `own` changes.
pub fn package(donor: &Donor, new: &str, shown: &str, own: Option<&Own>) -> Result<Package> {
    check_name(new)?;
    ensure!(!shown.trim().is_empty() && !shown.contains(char::is_control), "the shown name is empty or has a line break or another control character: give --shown one line of text");
    let from = &donor.name;
    let liveries = own.map_or(&[][..], |o| &o.liveries);
    let numbers: Vec<_> = liveries.iter().map(|l| l.number).collect();
    let mine = numbers.iter().map(|n| hash(&livery_picture(new, *n))).collect();
    let at = || format!("{METADATA}/{from}/vehicleinfo.zmt");
    let mut source = Cow::Borrowed(&donor.info);
    if !numbers.is_empty() {
        check_liveries(donor)?;
        source = Cow::Owned(with_liveries(&donor.info, from, new, &numbers).with_context(at)?);
    }
    let parts = own.map_or(&[][..], |o| &o.parts);
    if !parts.is_empty() {
        source = Cow::Owned(with_tuning(&source, from, new, parts).with_context(at)?);
    }
    let mut info = info(&source, from, new, own, &donor.plates, &donor.shared).with_context(at)?;
    let class = class(&donor.class, from, new, parts).with_context(|| format!("the class file of {from}"))?;
    let mut files = BTreeMap::new();
    let pretty = |v: &Value| -> Result<Vec<u8>> { Ok((serde_json::to_string_pretty(v)? + "\n").into_bytes()) };
    files.insert(content_file(), pretty(&content_patch(new, &donor.lists))?);
    // each is stored as a file of its own kind: a car's own file is a resource, a class file an ordinary file like the
    // content list
    let mut own_files = Vec::new();
    for (file, bytes) in &donor.other {
        let at = || format!("{METADATA}/{from}/{file}.zmt");
        let lights = file == "lights";
        let mut bytes = bytes.clone();
        if lights {
            own_lights(&mut bytes, new).with_context(at)?;
        } else {
            if file == OTHER_FILES[0] && !numbers.is_empty() {
                bytes = with_pictures(&bytes, new, &numbers).with_context(at)?;
            }
            let (cut, names) = own_items(&bytes, from, new, &info.pictures, &mine).with_context(at)?;
            bytes = cut;
            if !names.is_empty() {
                info.bytes = own_pictures(&info.bytes, &names).with_context(|| format!("{METADATA}/{from}/vehicleinfo.zmt"))?;
            }
        }
        let named = rename(&mut bytes, from, new) > 0;
        let path = |car: &str| joaat(&format!("{car}/{file}")).to_le_bytes();
        let known = swap(&mut info.bytes, path(from), path(new)) > 0;
        ensure!(lights || named && known, "{} does not have the name of its car, or the car's record does not name it: pick another car to copy", at());
        own_files.push((file.as_str(), bytes, format!("{from}/{file}.zmt")));
    }
    own_files.push(("vehicleinfo", info.bytes, format!("{from}/vehicleinfo.zmt")));
    own_files.push(("vehicleclass", class, "vehiclecontent.zmt".into()));
    for (file, bytes, like) in own_files {
        files.insert(format!("{METADATA}/{new}/{file}.zmt"), bytes);
        files.insert(format!("{METADATA}/{new}/{file}.zmt.like"), (like + "\n").into_bytes());
    }
    let need = own.map_or(&[][..], |o| &o.records[..]);
    let mut handling = handling_patch(&donor.handling, from, &handling_name(donor)?, need, new).context(HANDLING)?;
    if let (Some(own), Some(p)) = (own, handling["patches"].as_array_mut()) {
        p.extend(own.handling.iter().cloned());
    }
    files.insert(format!("{HANDLING}{}", crate::patch::SUFFIX), pretty(&handling)?);
    let texts = labels(new).map(|l| (l, shown.to_string())).into_iter().chain(numbers.iter().map(|n| (livery_label(new, *n), format!("Livery {n}"))));
    let texts = texts.chain(parts.iter().map(|p| (part_label(new, p.number), p.shown.clone())));
    files.insert(format!("{TEXTS}/global.json"), pretty(&json!(texts.collect::<BTreeMap<_, _>>()))?);
    for l in liveries {
        for (name, bytes) in livery_textures(new, l.number).iter().zip([&l.mask, &l.picture]) {
            files.insert(format!("{TEXTURE_STORES}{}_1.ttpf/{name}.dds", name64(name) & 1), bytes.clone());
        }
    }
    for (rest, bytes) in &donor.models {
        files.insert(format!("stream/{new}{rest}"), bytes.clone());
    }
    for (p, (rest, bytes)) in parts.iter().flat_map(|p| p.files.iter().map(move |f| (p, f))) {
        files.insert(format!("stream/{}{rest}", model_name(new, p.number)), bytes.clone());
    }
    Ok(Package { name: new.into(), shown: shown.into(), class: info.class, files })
}

/// Refuses an output folder that holds something, or a file.
pub(crate) fn check_out(out: &Path) -> Result<()> {
    if let Ok(m) = std::fs::symlink_metadata(out) {
        ensure!(m.is_dir(), "{} is a file: give -o a new folder", out.display());
        ensure!(std::fs::read_dir(out)?.next().is_none(), "{} already holds something: give -o a new folder, or empty that one yourself", out.display());
    }
    Ok(())
}

impl Package {
    pub fn json(&self, out: &Path, from: &str) -> Value {
        json!({ "mod": out.display().to_string(), "car": self.name, "from": from, "shown": self.shown, "class": self.class, "files": self.files.keys().collect::<Vec<_>>() })
    }

    /// Says what to do with the folder.
    pub fn next(&self, root: &Path, out: &Path) {
        println!("Put it in the game with: vicerpf mod install \"{}\" \"{}\"", root.display(), out.display());
    }

    fn manifest(&self, build: &str) -> Value {
        json!({
            "name": self.name,
            "version": "1.0.0",
            "author": "",
            "description": format!("Adds the car {}", self.name),
            "build": build,
            "cars": [{ "name": self.name, "shown": self.shown, "class": self.class }],
            "files": self.files.keys().collect::<Vec<_>>(),
        })
    }

    /// Writes the folder, all of it or nothing: it is made beside `out` and then gets its name.
    pub fn write(&self, out: &Path, build: &str) -> Result<()> {
        write_mod(&self.files, &self.manifest(build), out)
    }
}

/// Writes the mod folder `out` with `files` and the manifest, all of it or nothing: it is made beside `out` and then
/// gets its name.
pub(crate) fn write_mod(files: &BTreeMap<String, Vec<u8>>, manifest: &Value, out: &Path) -> Result<()> {
    check_out(out)?;
    let mut name = out.file_name().with_context(|| format!("{}: not a folder's name", out.display()))?.to_os_string();
    name.push(format!(".partial-{}", std::process::id()));
    let tmp = out.with_file_name(name);
    let fill = || -> Result<()> {
        let manifest = (serde_json::to_string_pretty(manifest)? + "\n").into_bytes();
        for (rel, bytes) in files.iter().map(|(f, b)| (f.as_str(), b)).chain([(mods::MANIFEST, &manifest)]) {
            let p = tmp.join(rel);
            std::fs::create_dir_all(p.parent().unwrap())?;
            std::fs::write(&p, bytes).with_context(|| format!("writing {}", p.display()))?;
        }
        if out.is_dir() {
            std::fs::remove_dir(out)?;
        }
        mods::patiently(|| std::fs::rename(&tmp, out)).with_context(|| format!("writing {}", out.display()))
    };
    let made = std::fs::create_dir_all(out.parent().unwrap()).and_then(|_| std::fs::create_dir(&tmp)).with_context(|| format!("making {}", tmp.display()));
    made?;
    let r = fill();
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    r
}

/// The label the nested archive `label` has when no name list knows it.
fn hashed(label: &str) -> Option<String> {
    let (top, path) = label.split_once('/')?;
    Some(format!("{top}/{:016x}.rpf", name64(path.strip_suffix(".rpf")?)))
}

/// The game's archives a car is read from.
pub struct Game<'a> {
    ctx: &'a Ctx,
    root: &'a Path,
    archives: Vec<Archive>,
}

impl<'a> Game<'a> {
    pub fn open(ctx: &'a Ctx, root: &'a Path) -> Result<Self> {
        let mut archives = ctx.archives(root)?;
        // without a name list a nested archive is labelled by its hash
        let known = catalog::vehicle_archives().map(|a| format!("{CLASSES}{a}.rpf")).chain([METADATA.to_string()]);
        let known: HashMap<String, String> = known.filter_map(|l| Some((hashed(&l)?, l))).collect();
        for a in &mut archives {
            if let Some(l) = known.get(&a.label.replace('\\', "/").to_ascii_lowercase()) {
                a.label = l.clone();
            }
        }
        Ok(Self { ctx, root, archives })
    }

    fn archive(&self, label: &str) -> Result<&Archive> {
        self.archives.iter().find(|a| a.label.replace('\\', "/").eq_ignore_ascii_case(label)).with_context(|| format!("{} has no {label}", self.root.display()))
    }

    /// Whether `e` is `stem` with the platform's extension for `rest` (`ft`: `.zft` on Xbox).
    fn is(&self, e: &Entry, stem: &str, rest: &str) -> bool {
        e.name == name64(stem) && e.ty.and_then(|t| self.ctx.exe.ext(t)).is_some_and(|x| x.trim_start_matches('.') == self.ctx.exe.platform.ext(rest)[1..].to_string())
    }

    fn find<'b>(&self, a: &'b Archive, stem: &str, rest: &str) -> Option<&'b Entry> {
        a.entries.iter().find(|e| self.is(e, stem, rest))
    }

    /// An entry's contents, a resource as a loose one, which says where its virtual block ends.
    fn load(&self, a: &Archive, e: &Entry) -> Result<Vec<u8>> {
        let d = a.read(&self.ctx.exe, e)?;
        if e.virt == 0 {
            return Ok(d);
        }
        write::loose_resource(&a.resource_location(&self.ctx.exe, e)?, &d, Some(e.virt))
    }

    fn read(&self, a: &Archive, stem: &str) -> Result<Vec<u8>> {
        let e = self.find(a, stem, "mt").with_context(|| format!("{} has no {stem}.zmt", a.label))?;
        self.load(a, e)
    }

    /// The names of the game's own cars.
    pub fn cars(&self) -> Result<Vec<String>> {
        let x = xml(&self.read(self.archive(METADATA)?, "vehiclecontent")?)?;
        let doc = Document::parse(&x)?;
        Ok(items(&doc, STOCK_CARS)?.iter().filter_map(|i| i.text()).map(|t| t.trim().to_ascii_lowercase()).collect())
    }

    /// Everything the car `name` is made of; an error names what it lacks.
    pub fn donor(&self, name: &str) -> Result<Donor> {
        let name = name.to_ascii_lowercase();
        let cars = self.cars()?;
        ensure!(cars.contains(&name), "{name} is not one of the game's {} cars: give a car's model name, like banshee", cars.len());
        let metadata = self.archive(METADATA)?;
        let info = self.read(metadata, &format!("{name}/vehicleinfo")).with_context(|| format!("{name} has no file of its own to copy: pick another car"))?;
        let files = self.archives.iter().filter_map(|a| {
            let label = a.label.replace('\\', "/").to_ascii_lowercase();
            let stem = label.strip_prefix(CLASSES).and_then(|l| l.strip_suffix(".rpf")).filter(|s| !s.contains('/'))?;
            self.find(a, &name, "ft")?;
            let e = self.find(a, stem, "mt")?;
            Some((a, format!("{}/{stem}.zmt", a.label), self.load(a, e)))
        });
        let (a, class) = first_class(&name, files)?;
        let ext = self.ctx.exe.platform.ext("ft");
        let mut models = Vec::new();
        for part in ["", "_mid", "_hi"] {
            let e = self.find(a, &format!("{name}{part}"), "ft").with_context(|| format!("{} has no {name}{part}{ext}: a car to copy needs all three models, so pick another", a.label))?;
            ensure!(e.virt > 0, "{name}{part}{ext} is not a resource");
            models.push((format!("{part}{ext}"), self.load(a, e)?));
        }
        let handling = self.read(self.archive("data.rpf")?, "data/vehiclehandling")?;
        let mut other = Vec::new();
        for f in OTHER_FILES {
            if let Some(e) = self.find(metadata, &format!("{name}/{f}"), "mt") {
                other.push((f.to_string(), self.load(metadata, e)?));
            }
        }
        let lists = named_in(&self.read(metadata, "vehiclecontent")?, &name)?;
        let plates = match self.find(metadata, PLATES, "mt") {
            Some(e) => plate_parts(&self.load(metadata, e)?).with_context(|| format!("{METADATA}/{PLATES}.zmt"))?,
            None => Default::default(),
        };
        let mut shared = Vec::new();
        for f in SHARED {
            if let Some(e) = self.find(metadata, &format!("_common/{f}"), "mt") {
                shared.push(self.load(metadata, e).and_then(|d| xml(&d)).with_context(|| format!("{METADATA}/_common/{f}.zmt"))?);
            }
        }
        let shared = shared_parts(&shared).with_context(|| format!("the shared files of {METADATA}"))?;
        Ok(Donor { name, info, class, other, lists, plates, shared, handling, models })
    }

    /// Refuses a new name the game already uses for a car, a model, an item of its file or a text.
    pub fn check_new(&self, new: &str) -> Result<()> {
        check_name(new)?;
        ensure!(!self.cars()?.iter().any(|c| c == new), "the game has a car named {new}: use another name");
        let model = self.archives.iter().find(|a| ["", "_mid", "_hi"].iter().any(|p| self.find(a, &format!("{new}{p}"), "ft").is_some()));
        if let Some(a) = model {
            bail!("the game has a model named {new} ({}): use another name", a.label);
        }
        let metadata = self.archive(METADATA)?;
        let ids = [(KIT, kit_name(new)), (LAYOUT, layout_name(new)), (PART, chassis_name(new)), (ELEMENT, body_name(new))].map(|(t, n)| (t, joaat(&n).to_le_bytes(), n));
        let taken = metadata.entries.par_iter().map(|e| -> Result<Option<String>> {
            if !e.ty.and_then(|t| self.ctx.exe.ext(t)).is_some_and(|x| x.ends_with("mt")) {
                return Ok(None);
            }
            let d = metadata.read(&self.ctx.exe, e)?;
            let hit: Vec<_> = ids.iter().filter(|i| d.windows(4).any(|w| w == i.1)).collect();
            if hit.is_empty() {
                return Ok(None);
            }
            let x = xml(&self.load(metadata, e)?)?;
            let doc = Document::parse(&x)?;
            let name = tag("name");
            let has = |i: &&&(&str, [u8; 4], String)| doc.descendants().any(|n| is(&n, i.0) && text(n, &name) == hash(&i.2));
            Ok(hit.iter().find(has).map(|i| format!("{} already has an item with the hash of {}: use another name", self.ctx.name(e), i.2)))
        });
        if let Some(why) = taken.collect::<Result<Vec<_>>>()?.into_iter().flatten().next() {
            bail!("{why}");
        }
        let texts = lang::tables(self.ctx, self.root, "american")?;
        for own in labels(new) {
            if let Some((table, _)) = texts.iter().find(|(_, t)| t.iter().any(|(k, _)| *k == joaat(&own))) {
                bail!("the game's text table {table} already has the label {own}: use another name");
            }
        }
        Ok(())
    }
}

/// The cars the manifest `m` says its mod adds.
pub fn cars_of(m: &Value) -> impl Iterator<Item = &str> {
    m["cars"].as_array().into_iter().flatten().filter_map(|c| c["name"].as_str())
}

/// `car copy`: writes to `out` a mod that adds the game's car `donor` again as `new`. `installed` is a mods folder
/// whose mods may not have the name either.
pub fn copy(ctx: &Ctx, root: &Path, donor: &str, new: &str, shown: Option<&str>, installed: Option<&Path>, out: &Path) -> Result<()> {
    let game = start(ctx, root, new, installed, out)?;
    let from = game.donor(donor)?;
    game.check_new(new)?;
    let p = package(&from, new, shown.unwrap_or(new), Some(&Own { wraps: true, ..Own::default() }))?;
    p.write(out, &mods::game_build(root)?)?;
    if ctx.json {
        println!("{}", p.json(out, &from.name));
        return Ok(());
    }
    println!("{}: {new}, a copy of {}, shown as {}, {} files", out.display(), from.name, p.shown, p.files.len());
    p.next(root, out);
    Ok(())
}

/// The game a new car `new` is made from, after the checks that need no archive.
pub fn start<'a>(ctx: &'a Ctx, root: &'a Path, new: &str, installed: Option<&Path>, out: &Path) -> Result<Game<'a>> {
    check_name(new)?;
    crate::mcp::out_allowed(root, out)?;
    check_out(out)?;
    for m in installed.map(mods::manifests).transpose()?.into_iter().flatten() {
        let name = m["name"].as_str().unwrap_or("");
        ensure!(!cars_of(&m).any(|c| c.eq_ignore_ascii_case(new)) && !name.eq_ignore_ascii_case(new), "the installed mod {name} already uses the name {new}: use another name, or uninstall that mod first");
    }
    Game::open(ctx, root)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modpack::tests::archive;
    use crate::pso::tests::{psin, short, to_text};
    use std::collections::BTreeSet;
    use std::path::PathBuf;
    use vicerpf_core::exe::Exe;
    use vicerpf_core::rpf::{COL_LOC, COL_NAME};

    const RPF: Option<u8> = Some(0);
    const ZMT: Option<u8> = Some(11);

    fn num(tag: &str) -> u32 {
        u32::from_str_radix(tag.trim_start_matches("_").trim_start_matches("0x"), 16).unwrap()
    }

    /// `info` without a number plate to give.
    fn cut_info(d: &[u8], donor: &str, new: &str, own: Option<&Own>) -> Result<Info> {
        info(d, donor, new, own, &Default::default(), &Default::default())
    }

    /// A data file whose root has the list `list` of `items` (type, bytes), each a block of its own.
    fn listed(list: &str, items: &[(&str, Vec<u8>)]) -> Vec<u8> {
        made(list, items, false)
    }

    /// Three types of handling record, in the game's order, each with a field `gta5::handling` writes.
    pub(crate) const MASS: [&str; 2] = ["_0xB4E0F8B0", "_0x23762435"];
    pub(crate) const SPEED: [&str; 2] = ["_0x6FDD2F18", "_0xB52D7A76"];
    pub(crate) const STEERING: [&str; 2] = ["_0xEDF48412", "_0xD9CD734B"];

    /// A handling item: name, number, parent, and its records, each a type and the value of its field.
    pub(crate) type Handled<'a> = (&'a str, u32, &'a str, &'a [([&'a str; 2], f32)]);

    /// A handling file with these items.
    pub(crate) fn handled(of: &[Handled]) -> Vec<u8> {
        let (mut items, mut more, first) = (Vec::new(), Vec::new(), of.len() + 4);
        for (name, v, parent, records) in of {
            let n = records.len() as u32;
            let list = if n == 0 { 0 } else { (first + more.len()) as u64 };
            let parent = if parent.is_empty() { 0 } else { joaat(parent) };
            items.push((HANDLED, [words(&[joaat(name), *v, parent, 0, n, n]), list.to_le_bytes().to_vec()].concat()));
            if n > 0 {
                let at = first + more.len() + 1;
                more.push((0x47, (0..n as usize).flat_map(|k| ((at + k) as u64).to_le_bytes()).collect()));
                more.extend(records.iter().map(|([t, _], f)| (num(t), [f.to_le_bytes(), 5u32.to_le_bytes()].concat())));
            }
        }
        with_more(HANDLINGS, &items, more, false)
    }

    /// `listed`, as a loose resource when `loose` is set.
    fn made(list: &str, items: &[(&str, Vec<u8>)], loose: bool) -> Vec<u8> {
        with_more(list, items, Vec::new(), loose)
    }

    /// `made`, with the blocks `more` after the items.
    fn with_more(list: &str, items: &[(&str, Vec<u8>)], more: Vec<(u32, Vec<u8>)>, loose: bool) -> Vec<u8> {
        let (name, n) = (joaat("name"), items.len() as u32);
        let car: &[_] = &[(num(MODEL_NAME), 0, 66, 0, 0), (num(TEXTURE_NAME), 8, 66, 0, 0), (num(CAR_HANDLING), 16, 74, 0, 0), (num(GAME_NAME), 20, 74, 0, 0), (num(CLASS), 24, 21, 0, 0), (0x71, 28, 21, 0, 0)];
        let kit: &[_] = &[(num(KIT_CAR), 0, 34, 0, 0), (name, 8, 74, 0, 0), (num(LABEL), 12, 74, 0, 0), (0x71, 16, 21, 0, 0)];
        let layout: &[_] = &[(name, 0, 74, 0, 0), (num(LAYOUT_KIT), 4, 74, 0, 0), (joaat("handling"), 8, 74, 0, 0), (0x71, 12, 21, 0, 0)];
        let class: &[_] = &[(name, 0, 34, 0, 0), (0x71, 8, 21, 0, 0)];
        let handling: &[_] = &[(num(HANDLING_NAME), 0, 74, 0, 0), (0x71, 4, 21, 0, 0), (num(HANDLING_PARENT), 8, 74, 0, 0), (num(HANDLING_RECORDS), 16, 92, 4, 0), (0x100, 0, 7, 0, 0)];
        let [mass, steering, speed]: [&[_]; 3] = [&[(num(MASS[1]), 0, 33, 0, 0), (0x71, 4, 21, 0, 0)], &[(num(STEERING[1]), 0, 33, 0, 0), (0x71, 4, 21, 0, 0)], &[(num(SPEED[1]), 0, 33, 0, 0), (0x71, 4, 21, 0, 0)]];
        let top: &[_] = &[(num(list), 0, 92, 1, 0), (0x100, 0, 7, 0, 0)];
        let refs = (0..n as u64).flat_map(|i| (i + 4).to_le_bytes()).collect();
        let root = [&n.to_le_bytes()[..], &n.to_le_bytes(), &1u64.to_le_bytes()].concat();
        let mut blocks = vec![(0x47, refs), (0xF1, root), (0x10, CHARS.to_vec())];
        blocks.extend(items.iter().map(|(t, b)| (num(t), b.clone())));
        blocks.extend(more);
        let named: &[_] = &[(name, 0, 74, 0, 0), (0x71, 4, 21, 0, 0), (0x72, 8, 74, 0, 0), (0x73, 12, 21, 0, 0)];
        let sorts = [(0xF1, 16, top), (num(NAMED), 16, named), (num(CAR), 32, car), (num(KIT), 24, kit), (num(LAYOUT), 16, layout), (num(CLASS_ITEMS[0]), 40, class), (num(CLASS_ITEMS[1]), 16, class), (num(HANDLED), 32, handling), (num(MASS[0]), 8, mass), (num(STEERING[0]), 8, steering), (num(SPEED[0]), 8, speed)];
        if loose {
            // the last region is the physical block
            blocks.push((0x10, vec![0; 16]));
            let (d, virt) = crate::pso::resource::tests::resource(&sorts, (0xE1, &[]), &blocks, 2);
            return write::loose_resource(&[5, 0, 0, 0, 0, 0, 0, 0], &d, Some(virt)).unwrap();
        }
        psin(&blocks, &sorts, 2)
    }

    /// The text that car records point at, in block 3.
    const CHARS: &[u8] = b"fast\0other\0";

    const HANDLED: &str = "_0x90779A14";

    /// The names of two lights. They are hashes, so nothing else in a file has the same bytes.
    const LIGHTS: [u32; 2] = [0x5A11_0C01, 0x5A11_0C02];

    /// An item with a plain name that names another one.
    const NAMED: &str = "_0xB07176AB";

    fn a_named(name: u32, other: u32) -> (&'static str, Vec<u8>) {
        (NAMED, words(&[name, 5, other, 6]))
    }

    fn words(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    fn a_car(name: &str, class: u32) -> (&'static str, Vec<u8>) {
        let at = CHARS.windows(name.len()).position(|w| w == name.as_bytes()).unwrap() as u64;
        (CAR, [to_text(3, at), to_text(3, at), words(&[joaat(name), joaat(name), class, 77])].concat())
    }

    fn a_kit(car: &str, name: &str) -> (&'static str, Vec<u8>) {
        (KIT, [&name64(car).to_le_bytes()[..], &words(&[joaat(name), joaat("shown"), 5, 0])].concat())
    }

    fn a_layout(name: &str, kit: &str) -> (&'static str, Vec<u8>) {
        (LAYOUT, words(&[joaat(name), joaat(kit), joaat("fast"), joaat(name)]))
    }

    fn a_class_item(k: usize, car: &str) -> (&'static str, Vec<u8>) {
        let models = if k == 0 { model_list(car) } else { Vec::new() };
        (CLASS_ITEMS[k], [&name64(car).to_le_bytes()[..], &words(&[joaat(car), 0]), &models].concat())
    }

    /// The donor `fast`: its first kit has no layout, its second has two.
    fn donor() -> Donor {
        let info = [a_kit("fast", "kit0"), a_car("other", 1), a_layout("l9", "kit9"), a_car("fast", 6), a_kit("fast", "kit1"), a_layout("l1", "kit1"), a_layout("l2", "kit1")];
        let class = [a_class_item(0, "other"), a_class_item(0, "fast"), a_class_item(1, "other"), a_class_item(1, "fast")];
        let model = |b: u8| [&b"RSC8\x50\x1F\0\0\x15\0\0\0\0\0\0\0"[..], &[b; 16]].concat();
        Donor {
            name: "fast".into(),
            info: listed(ITEMS, &info),
            class: listed(ITEMS, &class),
            other: Vec::new(),
            lists: named_in(&content(), "fast").unwrap(),
            plates: Default::default(),
            shared: Default::default(),
            handling: handling(),
            models: vec![(".zft".into(), model(1)), ("_mid.zft".into(), model(2)), ("_hi.zft".into(), model(3))],
        }
    }

    fn handling() -> Vec<u8> {
        let own: &[_] = &[(MASS, 1000.0)];
        handled(&[("fast", 11, "", own), ("other", 12, "", own), ("fast", 13, "", own)])
    }

    /// The donor `fast` with a body: `donor()`'s, but its kit and layout list parts, and the file has the parts and their
    /// elements. `more` are fields (name, type, bytes) the car records get after their first 32 bytes.
    pub(crate) fn with_body(more: &[(u32, u8, Vec<u8>)], loose: bool) -> Donor {
        with_parts(more, loose, "fast", &["p_seat", "p_chassis", "p_roof"])
    }

    /// The car file of `with_body`, with a wrap in place of the element of the roof.
    fn with_wrap() -> Vec<u8> {
        wrapped(&[], &["e_seat", "e_body"])
    }

    /// `with_wrap`, with what the car records get and the elements of the chassis part.
    fn wrapped(more: &[(u32, u8, Vec<u8>)], chassis: &[&str]) -> Vec<u8> {
        body_file(more, false, "fast", &[&["p_seat", "p_chassis", "p_roof"]], WRAP, chassis)
    }

    /// `with_body`, with the model the body element names and the parts of the layout.
    fn with_parts(more: &[(u32, u8, Vec<u8>)], loose: bool, model: &str, worn: &[&str]) -> Donor {
        Donor { info: body_file(more, loose, model, &[worn], ELEMENT, &["e_seat", "e_body"]), ..donor() }
    }

    /// The car file of `with_parts`, with a layout for each of `worn`, where the item the roof names is a `roof` and the
    /// chassis part names `chassis`.
    fn body_file(more: &[(u32, u8, Vec<u8>)], loose: bool, model: &str, worn: &[&[&str]], roof: &'static str, chassis: &[&str]) -> Vec<u8> {
        let name = joaat("name");
        let mut car = vec![(num(MODEL_NAME), 0, 66, 0, 0), (num(TEXTURE_NAME), 8, 66, 0, 0), (num(CAR_HANDLING), 16, 74, 0, 0), (num(GAME_NAME), 20, 74, 0, 0), (num(CLASS), 24, 21, 0, 0), (0x71, 28, 21, 0, 0)];
        let mut tail = Vec::new();
        for (field, ty, bytes) in more {
            car.push((*field, 32 + tail.len() as u32, *ty, 0, 0));
            tail.extend(bytes);
        }
        tail.resize(tail.len().next_multiple_of(16), 0);
        let car_size = 32 + tail.len() as u32;
        // a list of hashes: count, room, where (block n)
        let mut lists: Vec<(u32, Vec<u8>)> = Vec::new();
        let kinds = ["p_spare", "p_chassis", "p_roof", "p_seat"];
        let first = 4 + 2 + 1 + worn.len() as u64 + kinds.len() as u64 + 3;
        let mut hashes = |l: &[&str]| -> Vec<u8> {
            lists.push((0x4A, words(&l.iter().map(|n| joaat(n)).collect::<Vec<_>>())));
            [&words(&[l.len() as u32, l.len() as u32])[..], &(first + lists.len() as u64 - 1).to_le_bytes()].concat()
        };
        let mut items = vec![a_car("other", 1), a_car("fast", 6)];
        items.iter_mut().for_each(|c| c.1.extend(&tail));
        items.push((KIT, [a_kit("fast", "kit1").1, hashes(&["p_chassis", "p_roof", "p_seat"])].concat()));
        for (i, l) in worn.iter().enumerate() {
            items.push((LAYOUT, [a_layout(&format!("l{}", i + 1), "kit1").1, hashes(l), words(&[0xFF11_2233, 0])].concat()));
        }
        // a part with the body that the layout doesn't have comes first
        for (n, slot, e) in [(kinds[0], "chassis", &["e_body"][..]), (kinds[1], "chassis", chassis), (kinds[2], "roof", &["e_roof"]), (kinds[3], "seat", &["e_seat"])] {
            items.push((PART, [words(&[joaat(n), joaat(slot)]), hashes(e), words(&[5, 0])].concat()));
        }
        for (n, m, ty) in [("e_seat", "seat", ELEMENT), ("e_body", model, ELEMENT), ("e_roof", "fast_roof", roof)] {
            items.push((ty, [&words(&[joaat(n), 5])[..], &name64(m).to_le_bytes()].concat()));
        }
        let kit: &[_] = &[(num(KIT_CAR), 0, 34, 0, 0), (name, 8, 74, 0, 0), (num(LABEL), 12, 74, 0, 0), (0x71, 16, 21, 0, 0), (num(KIT_PARTS), 24, 92, 5, 0), (0x100, 0, 74, 0, 0)];
        let layout: &[_] = &[(name, 0, 74, 0, 0), (num(LAYOUT_KIT), 4, 74, 0, 0), (joaat("handling"), 8, 74, 0, 0), (0x71, 12, 21, 0, 0), (num(LAYOUT_PARTS), 16, 92, 5, 0), (0x100, 0, 74, 0, 0), (num(LAYOUT_COLOUR), 32, 21, 0, 0)];
        let part: &[_] = &[(name, 0, 74, 0, 0), (joaat("slot"), 4, 74, 0, 0), (joaat("elements"), 8, 92, 3, 0), (0x100, 0, 74, 0, 0), (0x71, 24, 21, 0, 0)];
        let element: &[_] = &[(name, 0, 74, 0, 0), (0x71, 4, 21, 0, 0), (num(ELEMENT_MODEL), 8, 34, 0, 0)];
        // its picture is 5, as `PICTURE` has it
        let wrap: &[_] = &[(name, 0, 74, 0, 0), (joaat("data"), 4, 74, 0, 0), (num(ELEMENT_MODEL), 8, 34, 0, 0)];
        let top: &[_] = &[(num(ITEMS), 0, 92, 1, 0), (0x100, 0, 7, 0, 0)];
        let n = items.len() as u32;
        let root = [&words(&[n, n])[..], &1u64.to_le_bytes()].concat();
        let mut blocks = vec![(0x47, (0..n as u64).flat_map(|i| (i + 4).to_le_bytes()).collect()), (0xF1, root), (0x10, CHARS.to_vec())];
        blocks.extend(items.into_iter().map(|(t, b)| (num(t), b)));
        assert_eq!(blocks.len() as u64 + 1, first);
        blocks.extend(lists);
        let sorts = [(0xF1, 16, top), (num(CAR), car_size, &car[..]), (num(KIT), 40, kit), (num(LAYOUT), 40, layout), (num(PART), 32, part), (num(ELEMENT), 16, element), (num(WRAP), 16, wrap)];
        if loose {
            blocks.push((0x10, vec![0; 16]));
            let (d, virt) = crate::pso::resource::tests::resource(&sorts, (0xE1, &[]), &blocks, 2);
            write::loose_resource(&[5, 0, 0, 0, 0, 0, 0, 0], &d, Some(virt)).unwrap()
        } else {
            psin(&blocks, &sorts, 2)
        }
    }

    /// Some layouts of a stock car have no number plate, and the first one can be one of them.
    #[test]
    fn a_new_car_has_a_number_plate_when_a_layout_of_the_donor_has_one() {
        const CAR: [&str; 3] = ["p_seat", "p_chassis", "p_roof"];
        let plates = [["p_plate", "p_other"], ["p_frame", "p_edge"]].map(|l| l.iter().map(|n| hash(n)).collect::<HashSet<_>>());
        // what the new car's layout names, when the donor's layouts name `of` besides the car itself
        let made = |own: Option<&Own>, loose: bool, of: &[&[&str]]| -> Vec<String> {
            let all: Vec<Vec<&str>> = of.iter().map(|l| [&CAR[..], l].concat()).collect();
            let mut d = body_file(&[], loose, "fast", &all.iter().map(Vec::as_slice).collect::<Vec<_>>(), ELEMENT, &["e_seat", "e_body"]);
            swap(&mut d, joaat("p_none").to_le_bytes(), num(NO_PLATE).to_le_bytes());
            let new = info(&d, "fast", "vrcar1", own, &plates, &Default::default()).unwrap().bytes;
            let x = xml(&new).unwrap();
            let doc = Document::parse(&x).unwrap();
            let layouts: Vec<_> = items(&doc, ITEMS).unwrap().into_iter().filter(|i| is(i, LAYOUT)).collect();
            assert_eq!(layouts.len(), 1);
            let names: Vec<_> = entries(layouts[0], LAYOUT_PARTS).map(|i| i.text().unwrap().to_string()).collect();
            assert_eq!(names[..3], [hash(CAR[0]), if own.is_some() { hash(&chassis_name("vrcar1")) } else { hash(CAR[1]) }, hash(CAR[2])]);
            names[3..].to_vec()
        };
        let own = Own::default();
        for (own, loose) in [(None, false), (Some(&own), false), (Some(&own), true)] {
            let is = |of: &[&[&str]], want: &[&str]| assert_eq!(made(own, loose, of), want.iter().map(|n| hash(n)).collect::<Vec<_>>(), "{of:?}");
            // none, only a frame, and the game's word for none
            is(&[&[], &["p_rim"], &["p_plate", "p_frame"], &["p_other"]], &["p_plate", "p_frame"]);
            is(&[&["p_edge", "p_rim"], &["p_frame", "p_plate"]], &["p_edge", "p_rim", "p_plate"]);
            is(&[&["p_none", "p_rim"], &["p_other"]], &["p_rim", "p_other"]);
            // it has one, or no layout has
            is(&[&["p_other"], &["p_plate", "p_frame"]], &["p_other"]);
            is(&[&["p_rim"], &["p_frame"]], &["p_rim"]);
            assert_eq!(made(own, loose, &[&["p_none"], &["p_rim"]]), [NO_PLATE]);
        }
    }

    /// A part without an element draws nothing, and the game has such ones for a car without a plate.
    #[test]
    fn plate_parts_are_those_with_an_element() {
        let mut d = body_file(&[], false, "fast", &[&["p_seat", "p_chassis"]], ELEMENT, &[]);
        assert_eq!(plate_parts(&d).unwrap(), [HashSet::new(), HashSet::new()]);
        for (slot, plate) in [("chassis", PLATE_SLOTS[0]), ("roof", PLATE_SLOTS[1])] {
            swap(&mut d, joaat(slot).to_le_bytes(), num(plate).to_le_bytes());
        }
        assert_eq!(plate_parts(&d).unwrap(), [HashSet::from([hash("p_spare")]), HashSet::from([hash("p_roof")])]);
    }

    /// The fields of `car`'s record in a car file, by their tag.
    pub(crate) fn fields_of(d: &[u8], car: &str) -> BTreeMap<String, String> {
        let x = xml(d).unwrap();
        let doc = Document::parse(&x).unwrap();
        let car = car_record(&items(&doc, ITEMS).unwrap(), car).unwrap();
        car.children().filter(Node::is_element).map(|f| (f.tag_name().name().to_string(), f.text().unwrap_or("").to_string())).collect()
    }

    /// Each item of `list` in a data file: its type and its fields' texts, the texts of a list with spaces between them.
    fn shown(d: &[u8], list: &str) -> Vec<(String, Vec<String>)> {
        let x = xml(d).unwrap();
        let doc = Document::parse(&x).unwrap();
        let one = |f: Node| {
            let of: Vec<_> = f.children().filter(Node::is_element).map(|i| i.text().unwrap_or("")).collect();
            if of.is_empty() { f.text().unwrap_or("").to_string() } else { of.join(" ") }
        };
        let fields = |i: &Node| i.children().filter(Node::is_element).map(one).collect();
        items(&doc, list).unwrap().iter().map(|i| (i.attribute("type").unwrap_or("").to_string(), fields(i))).collect()
    }

    pub(crate) fn why<T>(r: Result<T>) -> String {
        format!("{:#}", r.err().expect("refused"))
    }

    pub(crate) fn has(e: String, parts: &[&str]) {
        assert!(parts.iter().all(|p| e.contains(p)), "{e}");
    }

    #[test]
    fn a_car_file_is_cut_to_one_car_with_a_kit_that_has_a_layout() {
        let i = cut_info(&donor().info, "fast", "vrcar1", None).unwrap();
        assert_eq!(i.class, 6);
        let h = |n: &str| hash(n);
        let want = [
            (CAR, vec!["vrcar1".to_string(), "vrcar1".into(), h("vrcar1"), h("vrcar1"), "6".into(), "77".into()]),
            (KIT, vec![model_hex("vrcar1"), h("vrcar1_kit"), h("vrcar1_name"), "5".into()]),
            (LAYOUT, vec![h("vrcar1_layout"), h("vrcar1_kit"), h("vrcar1"), joaat("l1").to_string()]),
        ];
        assert_eq!(shown(&i.bytes, ITEMS), want.map(|(t, f)| (t.to_string(), f)));
        assert_eq!(model_hex("banshee"), "37de769e1fbe9248");
        // what a donor can lack
        let of = |items: &[(&str, Vec<u8>)]| why(cut_info(&listed(ITEMS, items), "fast", "x", None));
        has(of(&[a_car("other", 1)]), &["no car record of fast"]);
        has(of(&[a_car("fast", 1), a_kit("other", "k")]), &["no kit of fast", "pick another"]);
        has(of(&[a_car("fast", 1), a_kit("fast", "k"), a_layout("l", "k2")]), &["no layout", "pick another"]);
        has(why(cut_info(b"not a data file, but long enough to look at", "fast", "x", None)), &["not a PSIN file"]);
    }

    fn an_own() -> Own {
        let handling = json!({ "xpath": "//Item[_0x93DB5464='vrcar1']/_0x00000071", "set": "99" });
        Own { record: vec![(CLASS.into(), "3".into()), ("_0x00000071".into(), "78".into())], colour: Some(0xFFC8_1E1E), without: vec![joaat("roof")], bare: false, other_shape: false, wraps: false, records: Vec::new(), handling: vec![handling], liveries: Vec::new(), parts: Vec::new() }
    }

    /// The new car's chassis part and body element have names of their own and its model, the kit and the layout name
    /// that part, the roof is off the layout, and nothing else of the donor's file is in the new one.
    #[test]
    fn a_car_with_a_body_gets_a_part_and_an_element_of_its_own() {
        let hashes = |n: &[&str]| n.iter().map(|n| hash(n)).collect::<Vec<_>>().join(" ");
        let want = |class: &str, last: &str, parts: &[&str], colour: u32| {
            [
                (CAR, vec!["vrcar1".to_string(), "vrcar1".into(), hash("vrcar1"), hash("vrcar1"), class.into(), last.into()]),
                (KIT, vec![model_hex("vrcar1"), hash("vrcar1_kit"), hash("vrcar1_name"), "5".into(), hashes(&["vrcar1_chassis", "p_roof", "p_seat"])]),
                (LAYOUT, vec![hash("vrcar1_layout"), hash("vrcar1_kit"), hash("vrcar1"), joaat("l1").to_string(), hashes(parts), colour.to_string()]),
                (PART, vec![hash("vrcar1_chassis"), hash("chassis"), hashes(&["e_seat", "vrcar1_body"]), "5".into()]),
                (ELEMENT, vec![hash("vrcar1_body"), "5".into(), model_hex("vrcar1")]),
            ]
            .map(|(t, f)| (t.to_string(), f))
        };
        for loose in [false, true] {
            let d = with_body(&[], loose).info;
            let i = cut_info(&d, "fast", "vrcar1", Some(&an_own())).unwrap();
            assert_eq!(i.class, 3);
            assert_eq!(shown(&i.bytes, ITEMS), want("3", "78", &["p_seat", "vrcar1_chassis"], 0xFFC8_1E1E), "{loose}");
            assert_eq!(i.bytes.starts_with(b"RSC8"), loose);
            // with nothing of its own but the body, the rest is the donor's
            let i = cut_info(&d, "fast", "vrcar1", Some(&Own::default())).unwrap();
            assert_eq!(i.class, 6);
            assert_eq!(shown(&i.bytes, ITEMS), want("6", "77", &["p_seat", "vrcar1_chassis", "p_roof"], 0xFF11_2233), "{loose}");
        }
    }

    /// The shop of a bare one keeps the chassis and the parts without a model, and the layout stays as it is.
    #[test]
    fn a_bare_one_has_no_shop_parts_with_a_model() {
        let d = with_body(&[], false).info;
        // the seat part loses its element
        let x = xml(&d).unwrap();
        let doc = Document::parse(&x).unwrap();
        let mut e = Edits::default();
        let seat = items(&doc, ITEMS).unwrap().into_iter().find(|i| is(i, PART) && text(*i, &tag("name")) == hash("p_seat")).unwrap();
        entries(seat, &tag("elements")).for_each(|i| e.delete(i));
        let d = put(&d, &e.apply(&x)).unwrap();
        let hashes = |n: &[&str]| n.iter().map(|n| hash(n)).collect::<Vec<_>>().join(" ");
        for (bare, want) in [(false, &["vrcar1_chassis", "p_roof", "p_seat"][..]), (true, &["vrcar1_chassis", "p_seat"])] {
            let made = shown(&cut_info(&d, "fast", "vrcar1", Some(&Own { bare, ..Own::default() })).unwrap().bytes, ITEMS);
            let of = |ty: &str| made.iter().find(|i| i.0 == ty).unwrap().1[4].clone();
            assert_eq!((of(KIT), of(LAYOUT)), (hashes(want), hashes(&["p_seat", "vrcar1_chassis", "p_roof"])), "{bare}");
        }
    }

    #[test]
    fn a_donor_without_a_body_of_its_own_is_refused() {
        let of = |d: Donor| why(cut_info(&d.info, "fast", "vrcar1", Some(&an_own())));
        has(of(with_parts(&[], false, "other", &["p_seat", "p_chassis"])), &["no element with the model of fast", "pick another donor"]);
        has(of(with_parts(&[], false, "fast", &["p_seat", "p_roof"])), &["no part with the body of fast", "pick another donor"]);
        let own = Own { record: vec![("_0x12345678".into(), "1".into())], ..Own::default() };
        has(why(cut_info(&with_body(&[], false).info, "fast", "vrcar1", Some(&own))), &["no field _0x12345678"]);
    }

    /// The game's own cars have their file as a resource: it stays one, and says where its virtual block ends.
    #[test]
    fn a_resource_is_cut_and_stays_a_resource() {
        let of = [a_kit("fast", "k"), a_car("other", 1), a_layout("l", "k"), a_car("fast", 6)];
        let d = made(ITEMS, &of, true);
        let i = cut_info(&d, "fast", "vrcar1", None).unwrap();
        let (was, now) = (write::read_loose(&d).unwrap(), write::read_loose(&i.bytes).unwrap());
        assert_eq!((i.class, now.1.len() as u64 - now.0), (6, was.1.len() as u64 - was.0));
        assert_eq!(i.bytes[4], d[4], "the version");
        assert_eq!(shown(&i.bytes, ITEMS), shown(&cut_info(&listed(ITEMS, &of), "fast", "vrcar1", None).unwrap().bytes, ITEMS));
        let p = package(&Donor { info: d, ..donor() }, "vrcar1", "x", None).unwrap();
        let like = |f: &str| String::from_utf8(p.files[&format!("{METADATA}/vrcar1/{f}.zmt.like")].clone()).unwrap();
        assert_eq!((like("vehicleinfo").as_str(), like("vehicleclass").as_str()), ("fast/vehicleinfo.zmt\n", "vehiclecontent.zmt\n"));
    }

    /// The car's other files come along under its name, and its record names them by the hash of their new path.
    #[test]
    fn the_other_files_of_the_car_get_its_name() {
        let paths = |car: &str| words(&OTHER_FILES[..3].iter().map(|f| joaat(&format!("{car}/{f}"))).collect::<Vec<_>>());
        let more: Vec<_> = paths("fast").chunks(4).enumerate().map(|(i, h)| (0x200 + i as u32, 74, h.to_vec())).collect();
        // resources, as the game has them: those have no checksum
        let file = |car: &str| made(ITEMS, &[a_class_item(1, car)], true);
        let lights = |of: &dyn Fn(u32) -> u32| made(ITEMS, &[a_named(of(LIGHTS[0]), of(LIGHTS[1])), a_named(of(LIGHTS[1]), 0x33)], true);
        let with = |bytes: &[u8], lights: Vec<u8>| OTHER_FILES.iter().map(|f| (f.to_string(), if *f == "lights" { lights.clone() } else { bytes.to_vec() })).collect::<Vec<_>>();
        let other = |bytes: &[u8]| with(bytes, lights(&|n| n));
        let d = Donor { other: other(&file("fast")), ..with_body(&more, false) };
        let p = package(&d, "vrcar1", "x", Some(&Own::default())).unwrap();
        // each light has a name of the new car, and so has every mention of it in the file
        for (f, want) in with(&file("vrcar1"), lights(&|n| joaat(&format!("vrcar1_{n:08x}")))) {
            assert_eq!(p.files[&format!("{METADATA}/vrcar1/{f}.zmt")], want, "{f}");
            assert_eq!(p.files[&format!("{METADATA}/vrcar1/{f}.zmt.like")], format!("fast/{f}.zmt\n").as_bytes());
        }
        let info = &p.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")];
        let has_paths = |car: &str| info.windows(12).any(|w| w == paths(car));
        assert!(has_paths("vrcar1") && !has_paths("fast"));
        for old in [&name64("fast").to_le_bytes()[..], &joaat("fast").to_le_bytes()] {
            assert!(!info.windows(old.len()).any(|w| w == old), "nothing in it says the donor");
        }
        // a file or a record that does not name the car
        let of = |d: Donor| why(package(&d, "vrcar1", "x", Some(&Own::default())));
        has(of(Donor { other: other(&file("other")), ..with_body(&more, false) }), &["vehicleinfostr", "no item of fast", "pick another"]);
        has(of(Donor { other: other(&file("fast")), ..with_body(&[], false) }), &["vehicleinfostr", "pick another"]);
        // the lists it is put on: those the donor is on
        let [lights, first] = NAMED_IN;
        assert_eq!(named_in(&content(), "other").unwrap(), [format!("{lights}[Item='other']")]);
        assert_eq!(named_in(&content(), "slow").unwrap(), [""; 0]);
        assert_eq!(named_in(&donor().class, "fast").unwrap(), [""; 0], "a file without the lists");
        let c: Value = serde_json::from_slice(&p.files[&content_file()]).unwrap();
        let on: Vec<_> = c["patches"].as_array().unwrap().iter().filter(|p| p["add"] == "<Item>vrcar1</Item>").map(|p| p["xpath"].as_str().unwrap()).collect();
        assert_eq!(on, [format!("/*/{STOCK_CARS}"), format!("/*/{lights}[Item='fast']"), format!("/*/{first}[Item='{}']", hash("fast"))]);
    }

    /// The fields in `KEPT` still have the donor's name in a copy. A field next to them with the same hash has the new one.
    #[test]
    fn a_field_that_names_shared_data_keeps_the_donors_name() {
        let h = |n: &str| joaat(n).to_le_bytes().to_vec();
        let more = [(num(KEPT[1]), 74, h("fast")), (0x300, 74, h("fast")), (num(KEPT[2]), 74, h("other"))];
        for loose in [false, true] {
            let i = cut_info(&with_body(&more, loose).info, "fast", "vrcar1", Some(&Own::default())).unwrap();
            let f = fields_of(&i.bytes, "vrcar1");
            assert_eq!([&f[KEPT[1]], &f["_0x00000300"], &f[KEPT[2]]], [&hash("fast"), &hash("vrcar1"), &hash("other")], "{loose}");
            assert_eq!([&f[CAR_HANDLING], &f[GAME_NAME]], [&hash("vrcar1"); 2]);
            // a new car named like the shared data leaves it as it is
            let i = cut_info(&with_body(&more, loose).info, "fast", "other", Some(&Own::default()));
            assert_eq!(fields_of(&i.unwrap().bytes, "other")[KEPT[2]], hash("other"));
            // the same for a list of names
            let d = with_parts(&[], loose, "fast", &["p_chassis", "fast"]).info;
            let mut new = d.clone();
            rename(&mut new, "fast", "vrcar1");
            let names = |d: &[u8]| {
                let x = xml(d).unwrap();
                let doc = Document::parse(&x).unwrap();
                let l = doc.descendants().find(|n| n.has_tag_name(LAYOUT_PARTS)).unwrap();
                l.children().filter(Node::is_element).map(|i| i.text().unwrap().to_string()).collect::<Vec<_>>()
            };
            assert_eq!(names(&new), [hash("p_chassis"), hash("vrcar1")]);
            let back = put_back(&d, new, &[LAYOUT_PARTS]).unwrap();
            assert_eq!(names(&back), [hash("p_chassis"), hash("fast")]);
            assert!(shown(&back, ITEMS) != shown(&d, ITEMS), "the other fields keep the new name");
        }
    }

    /// Two loaded files with an item of the same name can leave the game with the one it drops first.
    #[test]
    fn a_file_dropped_with_the_car_keeps_only_the_items_under_its_name() {
        for loose in [false, true] {
            let d = made(ITEMS, &[a_named(0x11, 1), a_class_item(0, "fast"), a_class_item(0, "other"), a_named(0x22, 2)], loose);
            let c = own_items(&d, "fast", "vrcar1", &HashSet::new(), &HashSet::new()).unwrap().0;
            assert_eq!(shown(&c, ITEMS), [(CLASS_ITEMS[0].to_string(), vec![model_hex("fast"), joaat("fast").to_string()])]);
            assert_eq!(c.starts_with(b"RSC8"), loose);
            // one with nothing else stays as it is, byte for byte
            let d = made(ITEMS, &[a_class_item(0, "fast")], loose);
            assert_eq!(own_items(&d, "fast", "vrcar1", &HashSet::new(), &HashSet::new()).unwrap().0, d);
        }
        has(why(own_items(&listed(ITEMS, &[a_named(0x11, 1)]), "fast", "vrcar1", &HashSet::new(), &HashSet::new())), &["no item of fast", "pick another"]);
    }

    /// A wrap goes, and so does each part that names it, straight or through another item, from the kit and the layout.
    #[test]
    fn a_new_car_has_no_wraps() {
        let x = |parts: &str| {
            let list = |l: &str| format!("<{l}>{}</{l}>", parts.split(' ').map(|p| format!("<Item>{p}</Item>")).collect::<String>());
            let named = |ty: &str, name: &str, of: &str| format!("<Item type=\"{ty}\"><{n}>{name}</{n}><a>7</a><b><Item>{of}</Item></b></Item>", n = tag("name"));
            [named(PART, "0x3", "0x2"), named("_0x57C88A9C", "0x2", "0x1"), named(WRAP, "0x1", "0x9"), named(PART, "0x4", "0x1"), named(PART, "0x5", "0x9"), named(PART, "", "0x1"), named(PART, NO_NAME, "0x1"), named(WRAP, NO_NAME, "0x9"), named(PART, "0x7", NO_NAME), format!("<Item type=\"{KIT}\"><{n}>0x6</{n}>{}</Item>", list(KIT_PARTS), n = tag("name"))].concat()
        };
        let x = format!("<r><{ITEMS}>{}</{ITEMS}></r>", x("0x3 0x4 0x5"));
        let doc = Document::parse(&x).unwrap();
        let mut gone: Vec<_> = wraps(&items(&doc, ITEMS).unwrap()).into_iter().collect();
        gone.sort();
        assert_eq!(gone, ["0x1", "0x2", "0x3", "0x4"]);
        // the file of a car: the wrap on its roof takes the part off both lists, with a body of its own or without
        let hashes = |n: &[&str]| n.iter().map(|n| hash(n)).collect::<Vec<_>>().join(" ");
        for (own, want) in [(None, ["p_chassis", "p_seat"]), (Some(Own::default()), ["vrcar1_chassis", "p_seat"])] {
            let i = cut_info(&with_wrap(), "fast", "vrcar1", own.as_ref()).unwrap();
            let all = shown(&i.bytes, ITEMS);
            let of = |ty: &str| all.iter().find(|i| i.0 == ty).unwrap().1[4].clone();
            assert_eq!(of(KIT), hashes(&want));
            assert_eq!(of(LAYOUT), hashes(&[want[1], want[0]]));
            assert!(!all.iter().any(|i| i.0 == WRAP));
        }
    }

    /// The chassis part stays in the new car, so a wrap it names itself goes from its list.
    #[test]
    fn a_wrap_on_the_chassis_goes_and_the_body_stays() {
        let i = cut_info(&wrapped(&[], &["e_seat", "e_roof", "e_body"]), "fast", "vrcar1", Some(&Own::default())).unwrap();
        let all = shown(&i.bytes, ITEMS);
        let of = |ty: &str, f: usize| all.iter().find(|i| i.0 == ty).unwrap().1[f].clone();
        let hashes = |n: &[&str]| n.iter().map(|n| hash(n)).collect::<Vec<_>>().join(" ");
        assert_eq!(of(PART, 2), hashes(&["e_seat", "vrcar1_body"]));
        assert_eq!((of(KIT, 4), of(LAYOUT, 4)), (hashes(&["vrcar1_chassis", "p_seat"]), hashes(&["p_seat", "vrcar1_chassis"])));
        // one that can't be taken out: here the car's record names it
        let d = wrapped(&[(0x300, 74, words(&[joaat("e_roof")]))], &["e_seat", "e_body"]);
        for own in [None, Some(Own::default())] {
            has(why(cut_info(&d, "fast", "vrcar1", own.as_ref())), &[CAR, "names a wrap in _0x00000300", "pick another car"]);
        }
    }

    /// The picture the wrap of `wrapped` names.
    const PICTURE: u32 = 5;

    fn with_wraps() -> Own {
        Own { wraps: true, ..Own::default() }
    }

    fn own_hash(old: u32) -> String {
        hash(&format!("vrcar1_{old:08x}"))
    }

    /// `car copy` keeps the wraps: the wrap, the part it is in and its picture have names of the new car in both files, and
    /// so has every place that names them. The other pictures in the donor's file stay out.
    #[test]
    fn a_copy_keeps_the_wraps_under_names_of_its_own() {
        let more = [(0x200, 74, words(&[joaat("fast/vehicleinfostr")]))];
        let hashes = |n: &[String]| n.join(" ");
        let (roof, wrap) = (own_hash(joaat("p_roof")), own_hash(joaat("e_roof")));
        for loose in [false, true] {
            let own_file = made(ITEMS, &[a_named(0x44, 1), a_class_item(1, "fast"), a_named(PICTURE, 0x33), a_named(0x55, PICTURE)], loose);
            // on the roof, and on the chassis too
            for (chassis, want) in [(&["e_seat", "e_body"][..], vec![hash("e_seat"), hash("vrcar1_body")]), (&["e_seat", "e_roof", "e_body"], vec![hash("e_seat"), wrap.clone(), hash("vrcar1_body")])] {
                let info = body_file(&more, loose, "fast", &[&["p_seat", "p_chassis", "p_roof"]], WRAP, chassis);
                let d = Donor { info, other: vec![("vehicleinfostr".into(), own_file.clone())], ..donor() };
                let p = package(&d, "vrcar1", "x", Some(&with_wraps())).unwrap();
                let file = |f: &str| shown(&p.files[&format!("{METADATA}/vrcar1/{f}.zmt")], ITEMS);
                let all = file("vehicleinfo");
                let of = |ty: &str| all.iter().filter(|i| i.0 == ty).map(|i| i.1.clone()).collect::<Vec<_>>();
                assert_eq!(of(KIT)[0][4], hashes(&[hash("vrcar1_chassis"), roof.clone(), hash("p_seat")]));
                assert_eq!(of(LAYOUT)[0][4], hashes(&[hash("p_seat"), hash("vrcar1_chassis"), roof.clone()]));
                let parts = of(PART);
                assert_eq!(parts.iter().map(|p| (p[0].clone(), p[1].clone(), p[2].clone())).collect::<Vec<_>>(), [(hash("vrcar1_chassis"), hash("chassis"), hashes(&want)), (roof.clone(), hash("roof"), wrap.clone())]);
                assert_eq!(of(WRAP), [[wrap.clone(), own_hash(PICTURE), model_hex("fast_roof")]]);
                let pictures = file("vehicleinfostr");
                assert_eq!(pictures.iter().map(|i| (i.0.as_str(), i.1[0].clone())).collect::<Vec<_>>(), [(CLASS_ITEMS[1], model_hex("vrcar1")), (NAMED, own_hash(PICTURE))], "{loose}");
                // a car with another body has none of it
                let p = package(&d, "vrcar1", "x", Some(&Own::default())).unwrap();
                let file = |f: &str| shown(&p.files[&format!("{METADATA}/vrcar1/{f}.zmt")], ITEMS);
                assert!(!file("vehicleinfo").iter().any(|i| i.0 == WRAP) && file("vehicleinfostr").len() == 1);
            }
        }
    }

    /// The numbers `with_pictures` sets, but for the textures.
    const NUMBERS: [u32; 13] = [0x0CA3D8DD, 0x3B97F9DA, 0x8E53DD5E, 0x523D6730, 0x4FE4A3FB, 0xC8972740, 0x825BDF52, 0x75C34D79, 0x48922A39, 0xEA79B532, 0xFCE38E29, 0xF2F9F588, 0x1D00FFEB];

    /// A donor whose parts and wraps have every field a livery's have. `parts` are its shop parts: name, slot, elements and
    /// wraps. All are in the kit, and the layout has the chassis and the first of them. There are the wraps w_a and w_b,
    /// with the pictures 0x5A110A01 (a pattern alone) and 0x5A110A02 (a mask and colours).
    fn a_shop(parts: &[(&str, &str, &[&str], &[&str])]) -> Donor {
        a_shop_with(parts, &[])
    }

    /// A class file with the items of `models`, as the game's own have them. The first is a car, and the second has a point more
    /// than a part has.
    fn a_class_with(models: &[&str]) -> Vec<u8> {
        let (n, first) = (models.len() as u64, 4 + models.len() as u64 + 1);
        let mut items = vec![a_class_item(1, models[0])];
        // each has: its list's record, the list, three numbers, three lists of marks, and the marks; two share the points
        let (each, points) = (7, first + 7 * n);
        let list = |n: u32, at: u64| [&words(&[n, n])[..], &at.to_le_bytes()].concat();
        let mut more: Vec<(u32, Vec<u8>)> = Vec::new();
        for (k, m) in models.iter().enumerate() {
            let at = first + each * k as u64;
            let odd = if k == 1 { list(1, points) } else { vec![0; 16] };
            let flags = [&words(&[1, 0])[..], &at.to_le_bytes()].concat();
            let sides = words(&[1f32.to_bits(), 2f32.to_bits(), 3f32.to_bits(), 0, 4f32.to_bits(), 5f32.to_bits(), 6f32.to_bits(), 0]);
            items.push((CLASS_ITEMS[0], [name64(m).to_le_bytes().to_vec(), words(&[joaat(m), 0]), flags, list(3, at + 2), list(3, at + 3), sides, odd].concat()));
            more.push((0xA73568B2, [vec![0; 8], list(3, at + 1)].concat()));
            more.push((0x4F, model_list(m)));
            more.push((0x11, vec![1, 2, 1]));
            more.push((0x5C, [list(1, at + 4), list(2, at + 5), list(1, at + 6)].concat()));
            more.extend([&[0u8][..], &[1, 1], &[1]].map(|b| (0x01, b.to_vec())));
        }
        more.push((0x34, words(&[0; 4])));
        let name = joaat("name");
        let top: &[_] = &[(num(ITEMS), 0, 92, 1, 0), (0x100, 0, 7, 0, 0)];
        let item: &[_] = &[(name, 0, 34, 0, 0), (0x71, 8, 21, 0, 0), (num(CLASS_USED), 16, 1, 0, 0), (num(CLASS_MODELS[0]), 24, 7, 0, 0xA73568B2), (0x36497D1C, 32, 92, 5, 0), (0x100, 0, 17, 0, 0), (0x35F7D006, 48, 92, 7, 0), (0x100, 0, 92, 8, 0), (0x100, 0, 1, 0, 0), (num(CLASS_BOX), 64, 5, 0, 0xF377E8C8), (0xD54FAEAC, 96, 92, 11, 0), (0x100, 0, 52, 0, 0)];
        let other: &[_] = &[(name, 0, 34, 0, 0), (0x71, 8, 21, 0, 0)];
        let room: &[_] = &[(joaat("min"), 0, 52, 0, 0), (joaat("max"), 16, 52, 0, 0)];
        let listed: &[_] = &[(num(CLASS_MODELS[1]), 8, 92, 1, 0), (0x100, 0, 79, 0, 0)];
        let count = items.len() as u32;
        let mut blocks = vec![(0x47, (0..count as u64).flat_map(|i| (i + 4).to_le_bytes()).collect()), (0xF1, [&words(&[count, count])[..], &1u64.to_le_bytes()].concat()), (0x10, CHARS.to_vec())];
        blocks.extend(items.into_iter().map(|(t, b)| (num(t), b)));
        blocks.extend(more);
        psin(&blocks, &[(0xF1, 16, top), (num(CLASS_ITEMS[0]), 112, item), (num(CLASS_ITEMS[1]), 16, other), (0xF377E8C8, 32, room), (0xA73568B2, 24, listed)], 2)
    }

    /// `a_shop` with more elements: each a name, the bone it is on and the bones it hides. Their model is `fast_bump`. One named
    /// `e_base` is on the chassis part beside the body, as a trailer's are.
    fn a_shop_with(parts: &[(&str, &str, &[&str], &[&str])], elements: &[(&str, &str, &[&str])]) -> Donor {
        let name = joaat("name");
        let mut lists: Vec<(u32, Vec<u8>)> = Vec::new();
        let first = 4 + 3 + 2 * parts.len() as u64 + 1 + 2 + elements.len() as u64 + 2 + 1;
        let mut hashes = |l: &[&str]| -> Vec<u8> {
            if l.is_empty() {
                return vec![0; 16];
            }
            lists.push((0x4A, words(&l.iter().map(|n| joaat(n)).collect::<Vec<_>>())));
            [&words(&[l.len() as u32, l.len() as u32])[..], &(first + lists.len() as u64 - 1).to_le_bytes()].concat()
        };
        let mut car = a_car("fast", 6);
        car.1.extend(words(&[joaat("fast/vehicleinfostr"), 0, 0, 0]));
        let all: Vec<_> = ["p_chassis"].into_iter().chain(parts.iter().map(|p| p.0)).collect();
        // the kit has a choice for each part too
        let choices: Vec<_> = parts.iter().map(|p| format!("choice_{}", p.0)).collect();
        let mut items = vec![car, (KIT, [a_kit("fast", "kit1").1, hashes(&all), hashes(&choices.iter().map(String::as_str).collect::<Vec<_>>())].concat())];
        items.push((LAYOUT, [a_layout("l1", "kit1").1, hashes(&all[..all.len().min(2)]), words(&[0xFF11_2233, joaat("a_load")])].concat()));
        // like the game's: the list that names the wraps has other things in it on the chassis, and no wrap
        let base: Vec<_> = ["e_body"].into_iter().chain(elements.iter().map(|e| e.0).filter(|n| *n == "e_base")).collect();
        for (n, slot, elements, on) in [("p_chassis", "chassis", &base[..], &["x_not_here", "e_horn"][..])].iter().chain(parts) {
            let slot = if slot.starts_with("0x") { num(slot) } else { joaat(slot) };
            items.push((PART, [words(&[joaat(n), slot, joaat("shown"), 7]), hashes(elements), hashes(on), 5u64.to_le_bytes().to_vec(), words(&[77, 5])].concat()));
        }
        for (n, model, bone, hides) in [("e_body", "fast", "chassis", &[][..]), ("e_horn", "horn", "chassis", &[][..])].into_iter().chain(elements.iter().map(|e| (e.0, "fast_bump", e.1, e.2))) {
            items.push((ELEMENT, [&words(&[joaat(n), 5])[..], &name64(model).to_le_bytes(), &words(&[joaat(bone), 0]), &hashes(hides)].concat()));
        }
        for (n, picture) in [("w_a", 0x5A11_0A01), ("w_b", 0x5A11_0A02)] {
            items.push((WRAP, words(&[joaat(n), picture, 9, 9, 9, 1, 0, 0])));
        }
        items.push((LOAD, words(&[joaat("x_load"), joaat("a_load"), 0, 0])));
        for (c, p) in choices.iter().zip(parts) {
            items.push((CHOICE, [words(&[joaat(c), 0]), hashes(&["x_not_here", p.0])].concat()));
        }
        let car: &[_] = &[(num(MODEL_NAME), 0, 66, 0, 0), (num(TEXTURE_NAME), 8, 66, 0, 0), (num(CAR_HANDLING), 16, 74, 0, 0), (num(GAME_NAME), 20, 74, 0, 0), (num(CLASS), 24, 21, 0, 0), (0x71, 28, 21, 0, 0), (0x200, 32, 74, 0, 0)];
        let kit: &[_] = &[(num(KIT_CAR), 0, 34, 0, 0), (name, 8, 74, 0, 0), (num(LABEL), 12, 74, 0, 0), (0x71, 16, 21, 0, 0), (num(KIT_PARTS), 24, 92, 5, 0), (0x100, 0, 74, 0, 0), (num(KIT_CHOICES), 40, 92, 7, 0), (0x100, 0, 74, 0, 0)];
        let layout: &[_] = &[(name, 0, 74, 0, 0), (num(LAYOUT_KIT), 4, 74, 0, 0), (joaat("handling"), 8, 74, 0, 0), (0x71, 12, 21, 0, 0), (num(LAYOUT_PARTS), 16, 92, 5, 0), (0x100, 0, 74, 0, 0), (num(LAYOUT_COLOUR), 32, 21, 0, 0), (num(LAYOUT_LOAD), 36, 74, 0, 0)];
        let part: &[_] = &[(name, 0, 74, 0, 0), (joaat("slot"), 4, 74, 0, 0), (num(LABEL), 8, 74, 0, 0), (0x756CB465, 12, 74, 0, 0), (joaat("elements"), 16, 92, 5, 0), (0x100, 0, 74, 0, 0), (num(PART_WRAPS), 32, 92, 7, 0), (0x100, 0, 74, 0, 0), (0x5F648F4F, 48, 34, 0, 0), (0x71, 56, 21, 0, 0), (0x7A5C560D, 60, 74, 0, 0)];
        let element: &[_] = &[(name, 0, 74, 0, 0), (0x71, 4, 21, 0, 0), (num(ELEMENT_MODEL), 8, 34, 0, 0), (num(ELEMENT_BONE), 16, 74, 0, 0), (num(ELEMENT_HIDES), 24, 92, 5, 0), (0x100, 0, 74, 0, 0)];
        let wrap: &[_] = &[(name, 0, 74, 0, 0), (joaat("data"), 4, 74, 0, 0), (0xB13F2C2F, 8, 74, 0, 0), (joaat("layout"), 12, 74, 0, 0), (0xB5317599, 16, 21, 0, 0), (0x1C690582, 20, 1, 0, 0)];
        let top: &[_] = &[(num(ITEMS), 0, 92, 1, 0), (0x100, 0, 7, 0, 0)];
        let file = |items: Vec<(&str, Vec<u8>)>, more: Vec<(u32, Vec<u8>)>, sorts: &[(u32, u32, &[(u32, u32, u8, u16, u32)])]| {
            let n = items.len() as u32;
            let mut blocks = vec![(0x47, (0..n as u64).flat_map(|i| (i + 4).to_le_bytes()).collect()), (0xF1, [&words(&[n, n])[..], &1u64.to_le_bytes()].concat()), (0x10, CHARS.to_vec())];
            blocks.extend(items.into_iter().map(|(t, b)| (num(t), b)));
            blocks.extend(more);
            psin(&blocks, sorts, 2)
        };
        assert_eq!(items.len() as u64 + 4, first);
        let info = file(items, lists, &[(0xF1, 16, top), (num(CAR), 48, car), (num(KIT), 56, kit), (num(LAYOUT), 40, layout), (num(PART), 64, part), (num(ELEMENT), 40, element), (num(WRAP), 32, wrap), (num(LOAD), 16, &[(name, 0, 74, 0, 0), (0x2850D1B3, 4, 74, 0, 0)]), (num(CHOICE), 24, &[(name, 0, 74, 0, 0), (num(CHOICE_PARTS), 8, 92, 2, 0), (0x100, 0, 74, 0, 0)])]);
        let class: &[_] = &[(name, 0, 34, 0, 0), (0x71, 8, 21, 0, 0)];
        let mut picture = vec![(name, 0, 74, 0, 0)];
        picture.extend(TEXTURES.iter().zip([8, 16, 24]).map(|(t, at)| (num(t), at, 34, 0, 0)));
        picture.extend(NUMBERS.iter().zip((32..).step_by(4)).map(|(f, at)| (*f, at, 21, 0, 0)));
        picture.push((0x71, 84, 21, 0, 0));
        picture.extend(PICTURE_LOOK.iter().zip([4, 88, 92]).map(|((f, _), at)| (num(f), at, 74, 0, 0)));
        // three lists of 32 slots, in blocks after those of the three items
        for (i, list) in SLOTS.iter().enumerate() {
            picture.extend([(num(list), 96 + 16 * i as u32, 92, picture.len() as u16 + 1, 0), (0x100, 0, 5, 0, 0x825D_57AB)]);
        }
        let slot: &[_] = &[(0x9150_1139, 0, 21, 0, 0), (num(SLOT_COLOUR), 4, 74, 0, 0), (0xDD22_2AEF, 8, 74, 0, 0), (num(SLOT_FINISH), 12, 74, 0, 0), (0xDB0F_3F7C, 16, 74, 0, 0)];
        let slots = vec![(0x825D_57AB, (0..32).flat_map(|k| words(&[k, 0xFECA_9F48, 0x11, 0x22, 0x33])).collect::<Vec<u8>>()); 6];
        let one = |n: u32, keys: [u64; 3], last: u32, lists: u64| (NAMED, [words(&[n, 3]), keys.iter().flat_map(|k| k.to_le_bytes()).collect(), words(&[3; 13]), words(&[last, 3, 3]), (lists..lists + 3).flat_map(|l| [words(&[32, 32]), l.to_le_bytes().to_vec()].concat()).collect()].concat());
        let pictures = file(vec![one(0x5A11_0A01, [1, 0, 0], 70, 7), a_class_item(1, "fast"), one(0x5A11_0A02, [0, 1, 1], 71, 10)], slots, &[(0xF1, 16, top), (num(CLASS_ITEMS[1]), 16, class), (num(NAMED), 144, &picture), (0x825D_57AB, 20, slot)]);
        Donor { info, other: vec![(OTHER_FILES[0].into(), pictures)], class: a_class_with(&["fast", "odd", "one", "two", "three", "four"]), ..donor() }
    }

    /// A crate of the donor's, its horn or its light bar hangs beside a body of another shape, so the car loses them all. What
    /// stays is the chassis with the body alone, and the parts that are neither.
    #[test]
    fn a_body_of_another_shape_loses_the_loads_and_parts_of_the_donors() {
        let parts: &[(&str, &str, &[&str], &[&str])] = &[("p_plain", "seat", &[], &["x_not_here"]), ("p_crate", "CARGO", &[], &["x_not_here", "x_load"]), ("p_bump", "bumper_f", &["e_bump"], &[]), ("p_ours", "CARGO", &[], &[]), ("p_theirs", "aerials", &[], &[]), ("p_camo", "CARGO", &[], &[])];
        // the last three are in the shared files: one with a load, one with a model, one with a wrap
        let shared = [["p_ours"], ["p_theirs"], ["p_camo"]].map(|n| n.map(|n| hash(n)).into());
        let made = |worn: usize, own: Own| {
            // the layout names the first one only
            let mut parts = parts.to_vec();
            parts.swap(0, worn);
            let d = Donor { shared: shared.clone(), ..a_shop_with(&parts, &[("e_bump", "chassis", &[]), ("e_base", "chassis", &[])]) };
            let p = package(&d, "vrcar1", "Fast", Some(&own)).unwrap();
            let info = xml(&p.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")]).unwrap();
            let doc = Document::parse(&info).unwrap();
            let list = items(&doc, ITEMS).unwrap();
            let of = |ty: &str| *list.iter().find(|i| is(i, ty)).unwrap();
            let names = |n: Node, l: &str| entries(n, l).map(|i| i.text().unwrap().to_string()).collect::<BTreeSet<_>>();
            // the kit's choices are those of the parts it has
            let choices = |n: &str| names(of(KIT), KIT_PARTS).contains(&hash(n)) == names(of(KIT), KIT_CHOICES).contains(&hash(&format!("choice_{n}")));
            assert!(parts.iter().all(|p| choices(p.0)) && !names(of(KIT), KIT_CHOICES).is_empty(), "{worn}");
            (names(of(KIT), KIT_PARTS), names(of(LAYOUT), LAYOUT_PARTS), names(of(PART), &tag("elements")), text(of(LAYOUT), LAYOUT_LOAD).to_string())
        };
        let all = |n: &[&str]| n.iter().map(|n| hash(n)).collect::<BTreeSet<_>>();
        for (i, (name, ..)) in parts.iter().enumerate() {
            let worn = if i == 0 { all(&["vrcar1_chassis", name]) } else { all(&["vrcar1_chassis"]) };
            // a car's shop keeps the parts with a model or a wrap, and a bare one's loses those with a model
            let of = made(i, Own { other_shape: true, ..Own::default() });
            assert_eq!(of, (all(&["vrcar1_chassis", "p_plain", "p_bump", "p_theirs", "p_camo"]), worn.clone(), all(&["vrcar1_body"]), NO_NAME.to_string()), "{name}");
            let of = made(i, Own { other_shape: true, bare: true, ..Own::default() });
            assert_eq!(of, (all(&["vrcar1_chassis", "p_plain", "p_camo"]), worn, all(&["vrcar1_body"]), NO_NAME.to_string()), "{name}");
            // a body of the donor's shape keeps them
            let of = made(i, Own::default());
            assert_eq!(of, (all(&["vrcar1_chassis", "p_plain", "p_crate", "p_bump", "p_ours", "p_theirs", "p_camo"]), all(&["vrcar1_chassis", name]), all(&["vrcar1_body", "e_base"]), hash("a_load")), "{name}");
        }
    }

    /// A shared file can name a load that is in another one. A wrap without a pattern of its own stays: most stock cars
    /// wear one, and some layouts would be left with a mix no stock one has.
    #[test]
    fn shared_parts_are_those_with_a_load_a_model_or_a_wrap() {
        let file = |parts: &[(&str, &str, &[&str], &[&str])]| xml(&a_shop_with(parts, &[("e_bump", "chassis", &[])]).info).unwrap();
        let (one, two) = (file(&[("p_plain", "seat", &[], &["w_a"]), ("p_paint", "seat", &[], &["w_b"]), ("p_crate", "CARGO", &[], &["x_load"])]), file(&[("p_bump", "bumper_f", &["e_bump"], &[])]));
        // the first one's loads are only in the second
        let named = one.replace(&format!("<Item type=\"{LOAD}\">"), &format!("<Item type=\"{WRAP}\">"));
        assert!(named != one);
        // the picture of each wrap, in the same file
        let with = |patterns: [&str; 2]| {
            let at = named.find("<Item type=").unwrap();
            let items = ["5A110A01", "5A110A02"].iter().zip(patterns).map(|(n, p)| format!("<Item type=\"_0xD62C0436\"><{0}>0x{n}</{0}><{1} hex=\"1\">{p}</{1}></Item>", tag("name"), TEXTURES[0]));
            [&named[..at], &items.collect::<String>(), &named[at..]].concat()
        };
        let (own, none) = ("a37dc3eb7b1a4a17", "0000000000000000");
        let want = |loads: &[&str], models: &[&str], wraps: &[&str]| [loads, models, wraps].map(|l| l.iter().map(|n| hash(n)).collect::<HashSet<_>>());
        assert_eq!(shared_parts(&[with([own, PLAIN_PATTERN]), two.clone()]).unwrap(), want(&["p_crate", "choice_p_crate"], &["p_chassis", "p_bump", "choice_p_bump"], &["p_plain", "choice_p_plain"]));
        assert_eq!(shared_parts(&[with([own, none]), two.replace(LOAD, WRAP)]).unwrap(), want(&[], &["p_chassis", "p_bump", "choice_p_bump"], &["p_plain", "choice_p_plain"]));
        assert_eq!(shared_parts(&[with([PLAIN_PATTERN, own]), two]).unwrap()[2], want(&[], &[], &["p_paint", "choice_p_paint"])[2]);
    }

    /// A tuning part is a shop part with one element, which has the model of that part, on the chassis, and hides what the mod
    /// says, be it more or less than the donor's. The donor's own in that slot are gone, and the car has none of them on.
    #[test]
    fn a_car_gets_its_tuning_parts_in_the_shop() {
        let parts: &[(&str, &str, &[&str], &[&str])] = &[("p_seat", "seat", &[], &[]), ("p_none", "bumper_f", &[], &[]), ("p_bump", "bumper_f", &["e_bump"], &["w_a", "w_b"]), ("p_bare", "bumper_f", &["e_bump"], &[]), ("p_rear", "bumper_r", &["e_rear"], &[]), ("p_side", "side", &["e_side"], &[]), ("p_two", "two", &["e_bump", "e_rear"], &[])];
        let d = a_shop_with(parts, &[("e_bump", "chassis", &["bumper_f", "misc_z"]), ("e_rear", "chassis", &[]), ("e_side", "door", &["door"])]);
        // one that hides nothing, one on another bone, and one with two models are not like a bumper
        assert_eq!(["bumper_f", "bumper_r", "side", "two", "seat"].map(|s| takes_part(&d, s).unwrap()), [true, false, false, false, false]);
        let one = |number: usize, hides: &[&str]| Part { number, slot: "bumper_f", shown: format!("Bumper {number}"), hides: hides.iter().map(|h| h.to_string()).collect(), room: [[-0.5, -1.25, number as f64], [0.5, 1.0, 99.0]], files: [".zft", "_mid.zft", "_hi.zft"].map(|r| (r.to_string(), vec![number as u8; 4])).to_vec() };
        let own = |liveries| Own { parts: vec![one(1, &["bumper_f"]), one(2, &["bumper_f", "misc_a", "misc_b", "misc_c"]), one(12, &[])], liveries, ..Own::default() };
        for liveries in [Vec::new(), with_two_liveries().liveries] {
            let worn: Vec<String> = liveries.iter().map(|l: &Livery| hash(&livery_part("vrcar1", l.number))).collect();
            // the livery's shop part has one wrap and nothing else
            let other = a_shop_with(&[parts, &[("p_wrap", "0x46268FEE", &[], &["w_b"])]].concat(), &[("e_bump", "chassis", &["bumper_f", "misc_z"])]);
            let d = if worn.is_empty() { &d } else { &other };
            let p = package(d, "vrcar1", "Fast", Some(&own(liveries))).unwrap();
            let info = xml(&p.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")]).unwrap();
            let doc = Document::parse(&info).unwrap();
            let info = items(&doc, ITEMS).unwrap();
            let names = |n: Node, l: &str| entries(n, l).map(|i| i.text().unwrap().to_string()).collect::<Vec<_>>();
            let of = |ty: &str, n: &str| *info.iter().find(|i| is(i, ty) && text(**i, &tag("name")) == hash(n)).unwrap_or_else(|| panic!("no {n}"));
            let (kit, layout) = (of(KIT, "vrcar1_kit"), of(LAYOUT, "vrcar1_layout"));
            let mine = ["vrcar1_part_1", "vrcar1_part_2", "vrcar1_part_12"].map(hash).to_vec();
            let stay = ["vrcar1_chassis", "p_seat", "p_none", "p_rear", "p_side", "p_two"].map(hash).to_vec();
            assert_eq!(names(kit, KIT_PARTS), [stay, worn.clone(), mine].concat());
            assert_eq!(names(layout, LAYOUT_PARTS).len(), 2 + worn.len().min(1));
            for (n, model, hides) in [(1, "vrcar1_00000000001", &["bumper_f"][..]), (2, "vrcar1_00000000002", &["bumper_f", "misc_a", "misc_b", "misc_c"]), (12, "vrcar1_00000000012", &[])] {
                assert_eq!(model_name("vrcar1", n), model);
                let (part, element) = (of(PART, &format!("vrcar1_part_{n}")), of(ELEMENT, model));
                assert_eq!((text(part, &tag("slot")), text(part, LABEL)), (&*hash("bumper_f"), &*hash(&format!("vrcar1_part_{n}_name"))));
                assert_eq!((names(part, &tag("elements")), names(part, PART_WRAPS)), (vec![hash(model)], Vec::new()));
                assert!(text(element, ELEMENT_MODEL).eq_ignore_ascii_case(&model_hex(model)));
                assert_eq!(text(element, ELEMENT_BONE), hash("chassis"));
                assert_eq!(names(element, ELEMENT_HIDES), hides.iter().map(|h| hash(h)).collect::<Vec<_>>());
                // the game counts them by the second number, so it is the same as the first, also where the donor's had more
                let count = hides.len() as u32;
                let head = [name64(model).to_le_bytes().to_vec(), words(&[joaat("chassis"), 0, count, count])].concat();
                assert_eq!(p.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")].windows(head.len()).filter(|w| *w == head).count(), 1, "{model}");
                for rest in [".zft", "_mid.zft", "_hi.zft"] {
                    assert_eq!(p.files[&format!("stream/{model}{rest}")], [n as u8; 4]);
                }
            }
            let texts: Value = serde_json::from_slice(&p.files[&format!("{TEXTS}/global.json")]).unwrap();
            assert_eq!(texts["vrcar1_part_12_name"], "Bumper 12");
            // each has an item in the class file with its name, its box and its three models, and nothing of another is left
            let class = &p.files[&format!("{METADATA}/vrcar1/vehicleclass.zmt")];
            let x = xml(class).unwrap();
            let doc = Document::parse(&x).unwrap();
            let list: Vec<_> = items(&doc, ITEMS).unwrap().into_iter().filter(|i| is(i, CLASS_ITEMS[0])).collect();
            let models = ["vrcar1", "vrcar1_00000000001", "vrcar1_00000000002", "vrcar1_00000000012"];
            assert_eq!(list.iter().map(|i| text(*i, &tag("name"))).collect::<Vec<_>>(), models.map(model_hex));
            for (i, low) in list[1..].iter().zip([1, 2, 12]) {
                let room = child(*i, CLASS_BOX).unwrap();
                assert_eq!(room.children().filter(Node::is_element).map(|c| c.text().unwrap().to_string()).collect::<Vec<_>>(), [format!("-0.5, -1.25, {low}, 0"), "0.5, 1, 99, 0".into()]);
            }
            let there = |m: &str| class.windows(24).filter(|w| *w == model_list(m)).count();
            assert_eq!((models.map(there), there("fast")), ([1; 4], 0));
        }
        // the class file has no place for a fifth
        assert_eq!(part_places(&d).unwrap(), 4);
        let many = Own { parts: (1..6).map(|n| one(n, &[])).collect(), ..Own::default() };
        has(why(package(&d, "vrcar1", "Fast", Some(&many))), &["class file of fast", "place for 4 tuning parts, not for 5"]);
        // without them the donor's own that has no wrap stays in the kit
        let p = package(&d, "vrcar1", "Fast", Some(&Own::default())).unwrap();
        let info = xml(&p.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")]).unwrap();
        assert!(info.contains(&hash("p_bare")) && !info.contains(&hash("vrcar1_part_1")));
        let e = Own { parts: vec![Part { slot: "bumper_r", ..one(1, &[]) }], ..Own::default() };
        has(why(package(&d, "vrcar1", "Fast", Some(&e))), &["fast has no part with a model of its own in the slot bumper_r"]);
    }

    fn with_two_liveries() -> Own {
        let one = |number: usize| Livery { number, mask: vec![number as u8; 4], picture: vec![number as u8 + 100; 4] };
        Own { liveries: vec![one(1), one(3)], ..Own::default() }
    }

    /// Each livery is a shop part with one wrap with one picture with two textures, all under names of the new car, and the
    /// car has the first of them on. Nothing of the donor's own wraps comes along.
    #[test]
    fn a_car_gets_its_liveries_as_wraps_in_the_shop() {
        let d = a_shop(&[("p_worn", "0x46268FEE", &["e_roof"], &["w_a"]), ("p_door", "0x805D8F10", &[], &["w_b"]), ("p_two", "0x46268FEE", &[], &["w_a", "w_b"]), ("p_plain", "0x46268FEE", &[], &["w_a"]), ("p_seat", "seat", &[], &[])]);
        check_liveries(&d).unwrap();
        let own = with_two_liveries();
        let p = package(&d, "vrcar1", "Fast", Some(&own)).unwrap();
        let text_of = |f: &str| xml(&p.files[&format!("{METADATA}/vrcar1/{f}.zmt")]).unwrap();
        let (info, pictures) = (text_of("vehicleinfo"), text_of("vehicleinfostr"));
        let (info_doc, picture_doc) = (Document::parse(&info).unwrap(), Document::parse(&pictures).unwrap());
        let (info, pictures) = (items(&info_doc, ITEMS).unwrap(), items(&picture_doc, ITEMS).unwrap());
        let of = |ty: &str| info.iter().copied().filter(|i| is(i, ty)).collect::<Vec<_>>();
        let names = |n: Node, l: &str| entries(n, l).map(|i| i.text().unwrap().to_string()).collect::<Vec<_>>();
        let name = tag("name");
        let mine = ["vrcar1_wrappart_1", "vrcar1_wrappart_3"].map(hash);
        // all in the kit, the first in the layout, and the donor's part without a wrap stays in the kit
        assert_eq!(names(of(KIT)[0], KIT_PARTS), [hash("vrcar1_chassis"), hash("p_seat"), mine[0].clone(), mine[1].clone()]);
        assert_eq!(names(of(LAYOUT)[0], LAYOUT_PARTS), [hash("vrcar1_chassis"), mine[0].clone()]);
        let part = |n: &str| *of(PART).iter().find(|p| text(**p, &name) == n).unwrap();
        let wraps = of(WRAP);
        assert_eq!((of(PART).len(), wraps.len(), pictures.len()), (3, 2, 3));
        for (n, id) in [1, 3].iter().zip(&mine) {
            let part = part(id);
            assert_eq!((text(part, &tag("slot")), text(part, LABEL), text(part, "_0x756CB465"), text(part, "_0x7A5C560D")), ("0x46268FEE", &*hash(&format!("vrcar1_livery_{n}")), NO_NAME, NO_NAME));
            assert!(names(part, &tag("elements")).is_empty());
            assert_eq!(names(part, PART_WRAPS), [hash(&format!("vrcar1_wrap_{n}"))]);
            let wrap = wraps.iter().find(|w| text(**w, &name) == hash(&format!("vrcar1_wrap_{n}"))).unwrap();
            assert_eq!(["_0xB13F2C2F", &tag("layout"), "_0xB5317599", "_0x1C690582"].map(|f| text(*wrap, f)), ["0x447688F1", "0x91DC6B5F", "1", "false"]);
            let picture = pictures.iter().find(|i| text(**i, &name) == text(*wrap, &tag("data"))).expect("the picture the wrap names");
            // like the donor's one with a mask and colours
            assert_eq!((text(*picture, "_0x00000071"), text(*picture, "_0x0CA3D8DD"), text(*picture, "_0xC8972740")), ("71", "0", "262144"));
            assert_eq!(["_0x8366A224", "_0xD23ABE1A", "_0xAF45AAEB"].map(|f| text(*picture, f)), [NO_NAME, "0x9E3B7264", "0x4EF6BC16"]);
            // but its slots are never the donor's: with those of one with a pattern the picture is a flat colour
            for (i, list) in ["_0xD6E7BE1F", "_0x984CB76A", "_0x877C2010"].iter().enumerate() {
                let slots: Vec<_> = child(*picture, list).unwrap().children().filter(Node::is_element).collect();
                assert_eq!(slots.len(), 32);
                for (k, s) in slots.into_iter().enumerate() {
                    let (colour, finish) = match (i, k) { (0, 16) => ("0xFECA9F48", "0xB66AF745"), (0, 17) => ("0xB1AA3045", "0xB66AF745"), (0, 18) => ("0x685DE4EF", "0xB66AF745"), _ => ("0x9872324C", "0xE4DF46D5") };
                    let want = [&*k.to_string(), colour, "0xBBE2B9FD", finish, "0x494B44AB"];
                    assert_eq!(["_0x91501139", "_0x328F860C", "_0xDD222AEF", "_0xA609A79A", "_0xDB0F3F7C"].map(|f| text(s, f)), want, "{list} {k}");
                }
            }
            let files = [("mask", *n as u8), ("color", *n as u8 + 100)].map(|(t, b)| (format!("vrcar1_livery_{n}_{t}"), b));
            assert_eq!(text(*picture, TEXTURES[0]), "0".repeat(16));
            for ((file, byte), field) in files.iter().zip(&TEXTURES[1..]) {
                assert!(text(*picture, field).eq_ignore_ascii_case(&model_hex(file)));
                assert_eq!(p.files[&format!("data/ttdb/vehicles/ttdb_vehicles_loose_{}_1.ttpf/{file}.dds", name64(file) & 1)], [*byte; 4]);
            }
        }
        // no name of the donor's wraps, their parts or their pictures is left, in either file
        let old = ["w_a", "w_b", "p_worn", "p_door", "p_two", "p_plain"].map(joaat).into_iter().chain([0x5A11_0A01, 0x5A11_0A02]);
        for n in old {
            for f in ["vehicleinfo", "vehicleinfostr"] {
                assert!(!text_of(f).contains(&format!("{n:08X}")), "{n:08X} in {f}");
            }
        }
        let texts: Value = serde_json::from_slice(&p.files[&format!("{TEXTS}/global.json")]).unwrap();
        assert_eq!((&texts["vrcar1_livery_1"], &texts["vrcar1_livery_3"]), (&json!("Livery 1"), &json!("Livery 3")));
        // the same car without liveries has none of it
        let p = package(&d, "vrcar1", "Fast", Some(&Own::default())).unwrap();
        assert!(!p.files.keys().any(|f| f.ends_with(".dds")));
        assert!(!shown(&p.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")], ITEMS).iter().any(|i| i.0 == WRAP));
    }

    /// The slot of each livery of a car and the field of its wrap that goes with it. The game goes through the car's parts
    /// without an element when one in the chassis slot is put on. One that is both would be put on again without end.
    fn livery_slots(p: &Package) -> Vec<(String, String)> {
        let x = xml(&p.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")]).unwrap();
        let doc = Document::parse(&x).unwrap();
        let list = items(&doc, ITEMS).unwrap();
        let (slot, elements) = (tag("slot"), tag("elements"));
        assert!(!list.iter().any(|i| is(i, PART) && text(*i, &slot) == hash("chassis") && entries(*i, &elements).next().is_none()), "a part without an element is in the chassis slot");
        let named = |ty: &str, n: String| list.iter().copied().find(|i| is(i, ty) && text(*i, &tag("name")) == hash(&n)).unwrap();
        [1, 3].map(|n| (text(named(PART, livery_part("vrcar1", n)), &slot).to_string(), text(named(WRAP, livery_wrap("vrcar1", n)), "_0xB5317599").to_string())).to_vec()
    }

    /// The game's wraps are in two slots, and each has its own value in the wrap. Nothing else gives the liveries their slot.
    #[test]
    fn a_livery_is_in_a_slot_for_wraps() {
        for (parts, want) in [
            (&[("p_door", "0x805D8F10", &[][..], &["w_b"][..]), ("p_plain", "0x46268FEE", &[], &["w_a"])][..], ("0x46268FEE", "1")),
            (&[("p_door", "0x805D8F10", &[], &["w_b"])], ("0x805D8F10", "0")),
        ] {
            let p = package(&a_shop(parts), "vrcar1", "Fast", Some(&with_two_liveries())).unwrap();
            assert_eq!(livery_slots(&p), vec![(want.0.to_string(), want.1.to_string()); 2]);
        }
        // a wrap in another slot is no example, and neither is a part with one thing that is no wrap
        let d = a_shop(&[("p_door", "door", &[], &["w_b"]), ("p_horn", "0x46268FEE", &[], &["e_horn"])]);
        has(why(check_liveries(&d)), &["fast has no shop part that is one wrap and nothing else"]);
    }

    /// Not every stock car has a wrap in the shop, and one without can't show a livery.
    #[test]
    fn a_donor_without_a_wrap_in_the_shop_gives_no_liveries() {
        let d = a_shop(&[("p_seat", "seat", &[], &[])]);
        has(why(check_liveries(&d)), &["fast has no wrap in the shop", "pick another donor"]);
        has(why(package(&d, "vrcar1", "Fast", Some(&with_two_liveries()))), &["fast has no wrap in the shop"]);
        package(&d, "vrcar1", "Fast", Some(&Own::default())).unwrap();
        // its wraps are only in parts with a model or with two of them
        let d = a_shop(&[("p_worn", "0x46268FEE", &["e_roof"], &["w_a"]), ("p_two", "0x46268FEE", &[], &["w_a", "w_b"])]);
        has(why(check_liveries(&d)), &["fast has no shop part that is one wrap and nothing else", "pick another donor"]);
        let d = Donor { other: Vec::new(), ..a_shop(&[("p_plain", "0x46268FEE", &[], &["w_a"])]) };
        has(why(check_liveries(&d)), &["fast has no file with the pictures"]);
    }

    /// The car's record can name a wrap in a copy that keeps them, but not in a field that keeps the donor's names. A picture
    /// takes along what it names, and one that isn't in the donor's own file keeps its name.
    #[test]
    fn a_wrap_gets_its_new_name_wherever_the_copy_names_it() {
        let named = |field: u32| wrapped(&[(field, 74, words(&[joaat("e_roof")]))], &["e_seat", "e_body"]);
        let i = cut_info(&named(0x300), "fast", "vrcar1", Some(&with_wraps())).unwrap();
        assert_eq!(fields_of(&i.bytes, "vrcar1")["_0x00000300"], own_hash(joaat("e_roof")));
        assert_eq!(i.pictures, HashSet::from([format!("0x{PICTURE:08X}")]));
        has(why(cut_info(&named(num(KEPT[1])), "fast", "vrcar1", Some(&with_wraps()))), &[CAR, "names a wrap in", KEPT[1], "pick another car"]);
        // the picture 0x11 names 0x22, which names it back
        let d = made(ITEMS, &[a_class_item(1, "fast"), a_named(0x11, 0x22), a_named(0x22, 0x11), a_named(0x33, 0x11)], false);
        let (new, names) = own_items(&d, "fast", "vrcar1", &HashSet::from(["0x00000011".to_string(), "0x00000077".into()]), &Default::default()).unwrap();
        let of: Vec<_> = shown(&new, ITEMS)[1..].iter().map(|i| (i.1[0].clone(), i.1[2].clone())).collect();
        assert_eq!(of, [(own_hash(0x11), own_hash(0x22)), (own_hash(0x22), own_hash(0x11))]);
        assert_eq!(names, HashMap::from([("0x00000011".into(), own_hash(0x11)), ("0x00000022".into(), own_hash(0x22))]));
        assert_eq!(own_pictures(&i.bytes, &names).unwrap(), i.bytes, "its picture is not one of these");
    }

    /// The bytes of an empty name are all over a file, so they never get another name.
    #[test]
    fn a_light_without_a_name_stays_as_it_is() {
        let [a, b] = LIGHTS;
        let mut d = made(ITEMS, &[a_named(a, 0), a_named(0, a), a_named(b, 0x33)], true);
        let new = |n: u32| joaat(&format!("vrcar1_{n:08x}"));
        own_lights(&mut d, "vrcar1").unwrap();
        assert_eq!(d, made(ITEMS, &[a_named(new(a), 0), a_named(0, new(a)), a_named(new(b), 0x33)], true));
    }

    #[test]
    fn a_class_file_is_cut_to_both_items_of_the_car() {
        let c = class(&donor().class, "fast", "vrcar1", &[]).unwrap();
        assert_eq!(shown(&c, ITEMS), CLASS_ITEMS.map(|t| (t.to_string(), vec![model_hex("vrcar1"), joaat("fast").to_string()])));
        has(why(class(&listed(ITEMS, &[a_class_item(0, "fast"), a_class_item(1, "other")]), "fast", "x", &[])), &[CLASS_ITEMS[1], "fast"]);
        // the three models it lists are the new car's
        let there = |car: &str| c.windows(24).filter(|w| *w == model_list(car)).count();
        assert_eq!((there("vrcar1"), there("fast")), (1, 0));
        // and its checksum is that of the new bytes
        let mut again = c.clone();
        pso::checksum(&mut again);
        assert!(again == c && c.windows(4).any(|w| w == b"CHKS"), "the checksum holds");
        // a class file that is a resource stays one
        let items = [a_class_item(0, "other"), a_class_item(0, "fast"), a_class_item(1, "fast")];
        let d = made(ITEMS, &items, true);
        let c = class(&d, "fast", "vrcar1", &[]).unwrap();
        assert_eq!((&c[..8], write::read_loose(&c).unwrap().1.len()), (&d[..8], write::read_loose(&d).unwrap().1.len()));
        assert_eq!(shown(&c, ITEMS), CLASS_ITEMS.map(|t| (t.to_string(), vec![model_hex("vrcar1"), joaat("fast").to_string()])));
        assert_eq!(c.windows(24).filter(|w| *w == model_list("vrcar1")).count(), 1);
        let mut none = a_class_item(0, "fast");
        none.1[16..].fill(0);
        let bad = listed(ITEMS, &[none, a_class_item(1, "fast")]);
        has(why(class(&bad, "fast", "x", &[])), &["model of fast 0 times"]);
        // the first file that fits is taken; without one the message has the reason for each
        let files = |l: &[&Vec<u8>]| l.iter().enumerate().map(|(n, d)| (n, format!("f{n}.zmt"), Ok(d.to_vec()))).collect::<Vec<_>>().into_iter();
        let other = listed(ITEMS, &[a_class_item(0, "other")]);
        assert_eq!(first_class("fast", files(&[&bad, &donor().class])).unwrap(), (1, donor().class));
        has(why(first_class("fast", files(&[&bad, &other]))), &["no class file", "f0.zmt: it lists", "model of fast 0 times", "f1.zmt: it has no", "pick another car"]);
    }

    #[test]
    fn every_handling_record_of_the_car_is_added_under_the_new_name() {
        let d = handling();
        let p = handling_patch(&d, "fast", &hash("fast"), &[], "vrcar1").unwrap();
        let items: Vec<&str> = p["patches"].as_array().unwrap().iter().map(|p| p["add"].as_str().unwrap()).collect();
        assert_eq!(items.len(), 2);
        for (i, v) in items.iter().zip(["11", "13"]) {
            assert!(i.contains(&hash("vrcar1")) && i.contains(&format!(">{v}<")) && !i.contains(&hash("fast")), "{i}");
        }
        has(why(handling_patch(&d, "slow", &hash("slow"), &[], "vrcar1")), &["no handling record 0x", "the one slow uses", "pick another"]);
        has(why(handling_patch(&d, "fast", &hash("fast"), &[], "other")), &["already has", "use another name"]);
    }

    /// A copy gets the whole records its handling needs and lacks from the nearest parent that has them, in the game's
    /// order. One that no parent has stays away, and so does one that is not asked for.
    #[test]
    fn a_missing_handling_record_comes_from_the_nearest_parent() {
        let need = [STEERING[0], SPEED[0], MASS[0]];
        let types = |own: &[_], parent: &[_], next: &[_], need: &[&str]| {
            // the last item only says in which order the types are
            let d = handled(&[("fast", 1, "p1", own), ("p1", 2, "p2", parent), ("p2", 3, "p1", next), ("order", 4, "", &[(MASS, 0.0), (SPEED, 0.0), (STEERING, 0.0)])]);
            let p = handling_patch(&d, "fast", &hash("fast"), need, "vrcar1").unwrap();
            assert_eq!(p["patches"].as_array().unwrap().len(), 1);
            let item = p["patches"][0]["add"].as_str().unwrap();
            let doc = Document::parse(item).unwrap();
            let r = doc.root_element();
            assert_eq!((text(r, HANDLING_NAME), text(r, HANDLING_PARENT)), (&*hash("vrcar1"), &*hash("p1")));
            let l: Vec<_> = kids(r).map(|k| (k.attribute("type").unwrap().to_string(), k.children().filter(Node::is_element).map(|f| f.text().unwrap().to_string()).collect::<Vec<_>>().join(" "))).collect();
            assert_eq!(child(r, HANDLING_RECORDS).unwrap().attribute("n").unwrap(), l.len().to_string());
            l
        };
        let is = |l: Vec<(String, String)>, want: &[([&str; 2], &str)]| assert_eq!(l, want.iter().map(|(t, v)| (t[0].to_string(), v.to_string())).collect::<Vec<_>>());
        // its own one stays, one comes from the parent, one from the parent's parent, and the nearest one counts
        is(types(&[(MASS, 1.0)], &[(MASS, 2.0), (STEERING, 2.0)], &[(SPEED, 3.0), (STEERING, 3.0)], &need), &[(MASS, "1 5"), (SPEED, "3 5"), (STEERING, "2 5")]);
        // no parent has the speed, and the two parents name each other
        is(types(&[(STEERING, 1.0)], &[], &[(MASS, 3.0)], &need), &[(MASS, "3 5"), (STEERING, "1 5")]);
        // an item with no records at all
        is(types(&[], &[(MASS, 2.0)], &[], &need), &[(MASS, "2 5")]);
        is(types(&[], &[(MASS, 2.0)], &[], &[]), &[]);
    }

    /// A stock car can use a handling record that does not have its name, also when there is one that does.
    #[test]
    fn a_copy_gets_the_handling_record_the_car_uses() {
        let with = |record: &str| {
            let (car, mut b) = a_car("fast", 6);
            b[16..20].copy_from_slice(&joaat(record).to_le_bytes());
            Donor { info: listed(ITEMS, &[(car, b), a_kit("fast", "kit1"), a_layout("l1", "kit1")]), ..donor() }
        };
        let p = package(&with("other"), "vrcar1", "x", None).unwrap();
        let patch: Value = serde_json::from_slice(&p.files[&format!("{HANDLING}{}", crate::patch::SUFFIX)]).unwrap();
        let items = patch["patches"].as_array().unwrap();
        let item = items[0]["add"].as_str().unwrap();
        assert_eq!(items.len(), 1);
        assert!(item.contains(&hash("vrcar1")) && item.contains(">12<") && !item.contains(&hash("other")), "{item}");
        let info = &p.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")];
        assert_eq!(record(info, "vrcar1", &[CAR_HANDLING]).unwrap(), [hash("vrcar1")]);
        has(why(package(&with("none"), "vrcar1", "x", None)), &[&hash("none"), "the one fast uses", "pick another"]);
    }

    #[test]
    fn names_that_do_not_fit_are_refused() {
        for n in ["a", "vrcar1", "a_b_c", "123456789012345"] {
            check_name(n).unwrap();
        }
        for n in ["", "1234567890123456", "Car", "my car", "a-b", "a/b", "h\u{e9}"] {
            has(why(check_name(n)), &["1 to 15 of a-z, 0-9 and _"]);
            assert!(package(&donor(), n, "x", None).is_err());
        }
        for n in ["con", "aux", "nul", "com1"] {
            has(why(check_name(n)), &["Windows keeps it for a device"]);
        }
        for n in ["0x1", "0x12ab34cd"] {
            has(why(check_name(n)), &["it reads as a number"]);
        }
        for shown in ["", "  ", "two\nlines"] {
            has(why(package(&donor(), "vrcar1", shown, None)), &["--shown"]);
        }
    }

    #[test]
    fn the_folder_is_written_whole_and_never_over_another() {
        let dir = std::env::temp_dir().join(format!("vicerpf-newcar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = package(&donor(), "vrcar1", "The \"Fast\" One", None).unwrap();
        let m = "packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf";
        let mut want: Vec<String> = ["vehiclecontent.zmt.patch.json", "vrcar1/vehicleclass.zmt", "vrcar1/vehicleclass.zmt.like", "vrcar1/vehicleinfo.zmt", "vrcar1/vehicleinfo.zmt.like"].map(|f| format!("{m}/{f}")).into();
        want.extend(["data.rpf/data/vehiclehandling.zmt.patch.json", "data.rpf/data/lang/american_final.rpf/global.json", "stream/vrcar1.zft", "stream/vrcar1_mid.zft", "stream/vrcar1_hi.zft"].map(String::from));
        want.sort();
        assert_eq!(p.files.keys().cloned().collect::<Vec<_>>(), want);
        assert_eq!(p.files["data.rpf/data/lang/american_final.rpf/global.json"], b"{\n  \"vrcar1\": \"The \\\"Fast\\\" One\",\n  \"vrcar1_name\": \"The \\\"Fast\\\" One\"\n}\n");
        assert_eq!(cars_added(&p.files[&content_file()]), ["vrcar1"]);
        let count = || std::fs::read_dir(&dir).unwrap().count();
        // a new folder and an empty one
        std::fs::create_dir(dir.join("empty")).unwrap();
        for out in [dir.join("new"), dir.join("empty")] {
            p.write(&out, "1.0.2.1").unwrap();
            let (manifest, _) = (mods::manifest(&out).unwrap(), ());
            assert_eq!(manifest["cars"], json!([{ "name": "vrcar1", "shown": "The \"Fast\" One", "class": 6 }]));
            assert_eq!((manifest["build"].as_str(), manifest["files"].as_array().unwrap().len()), (Some("1.0.2.1"), 10));
            assert_eq!(std::fs::read(out.join("stream/vrcar1_hi.zft")).unwrap(), donor().models[2].1);
        }
        // one that holds something, and a file, stay as they are
        let full = dir.join("full");
        std::fs::create_dir(&full).unwrap();
        std::fs::write(full.join("mine.txt"), "mine").unwrap();
        std::fs::write(dir.join("file"), "mine").unwrap();
        has(why(p.write(&full, "1")), &["already holds something", "-o"]);
        has(why(p.write(&dir.join("file"), "1")), &["is a file", "-o"]);
        assert_eq!((std::fs::read_dir(&full).unwrap().count(), std::fs::read(dir.join("file")).unwrap(), count()), (1, b"mine".to_vec(), 4));
        // a stop in the middle leaves nothing
        let mut bad = package(&donor(), "vrcar1", "x", None).unwrap();
        bad.files.insert("stream/vrcar1.zft/below".into(), Vec::new());
        assert!(bad.write(&dir.join("half"), "1").is_err());
        assert_eq!(count(), 4);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A made-up game with the four files a new car changes, and the class file and models left out.
    fn game(dir: &Path) -> (Ctx, PathBuf) {
        let mut exts = vec![""; 12];
        (exts[0], exts[11]) = ("rpf", "zmt");
        let mut ctx = Ctx { exe: Exe::with_exts(&exts), ..crate::modpack::tests::ctx() };
        for n in ["packs/base/data/vehicles/vehicle_metadata", "data/lang/american_final"] {
            ctx.names.add(n);
        }
        let g = dir.join("game");
        std::fs::create_dir_all(&g).unwrap();
        std::fs::write(g.join("appxmanifest.xml"), r#"<Package><Identity Name="x" Version="1.0.2.1" /></Package>"#).unwrap();
        let cols = [(COL_LOC, 24), (COL_NAME, 8)];
        let made = |name: &str, entries: Vec<(&str, Option<u8>, Vec<u8>)>| {
            let p = dir.join(name);
            archive(&ctx, &p, &cols, entries);
            std::fs::read(p).unwrap()
        };
        let metadata = made("m.rpf", vec![("vehiclecontent", ZMT, content()), ("fast/vehicleinfo", ZMT, donor().info), ("other/vehicleinfo", ZMT, listed(ITEMS, &[a_car("other", 1), a_kit("other", "taken_kit")]))]);
        archive(&ctx, &g.join("packs.rpf"), &cols, vec![("packs/base/data/vehicles/vehicle_metadata", RPF, metadata)]);
        let texts = made("t.rpf", vec![("global", ZMT, crate::texttable::tests::table())]);
        archive(&ctx, &g.join("data.rpf"), &cols, vec![("data/vehiclehandling", ZMT, handling()), ("data/lang/american_final", RPF, texts)]);
        (ctx, g)
    }

    /// The content file: the stock cars, the car files and the class files, each a list of text.
    fn content() -> Vec<u8> {
        let lists: [&[&str]; 4] = [&["fast", "other"], &["fast/vehicleinfo", "x/y"], &["one/one", "two/two"], &["fast"]];
        let [(lights, light_names), (first, first_names)] = NAMED_IN.map(|l| l.split_once("/Item/").unwrap());
        let text: &[_] = &[(num(STOCK_CARS), 0, 92, 3, 0), (num(CAR_FILES), 16, 92, 3, 0), (num(CLASS_FILES), 32, 92, 3, 0), (0x100, 0, 68, 0, 0), (num(lights), 48, 92, 5, 0), (0x100, 0, 5, 0, 0xD1), (num(first), 64, 92, 7, 0), (0x100, 0, 5, 0, 0xD2)];
        let (light, prio): (&[_], &[_]) = (&[(num(light_names), 0, 92, 1, 0), (0x100, 0, 68, 0, 0)], &[(num(first_names), 0, 92, 1, 0), (0x100, 0, 74, 0, 0)]);
        let chars = b"fast/vehicleinfo\0".to_vec();
        let value = |t: &str| if t.len() < 15 { short(t) } else { crate::pso::tests::far(9, 0, t.len() as u16) };
        let mut blocks: Vec<(u32, Vec<u8>)> = lists.iter().map(|l| (0x44, l.iter().flat_map(|t| value(t)).collect())).collect();
        blocks.push((0x4A, joaat("fast").to_le_bytes().to_vec()));
        let array = |n: u32, b: u64| [&n.to_le_bytes()[..], &n.to_le_bytes(), &b.to_le_bytes()].concat();
        blocks.extend([(0xD1, [array(1, 10), array(1, 4)].concat()), (0xD2, array(1, 5))]);
        blocks.push((0xF2, [array(2, 1), array(2, 2), array(2, 3), array(2, 6), array(1, 7)].concat()));
        // the first list of light files has another car
        blocks.extend([(0x10, chars), (0x44, short("other"))]);
        psin(&blocks, &[(0xD1, 16, light), (0xD2, 16, prio), (0xF2, 80, text)], 8)
    }

    fn lines(d: &[u8], list: &str) -> Vec<String> {
        let x = xml(d).unwrap();
        let doc = Document::parse(&x).unwrap();
        if let Some((_, names)) = list.split_once("/Item/") {
            let lists = doc.descendants().filter(|n| n.has_tag_name(names));
            return lists.flat_map(|l| l.children()).filter_map(|i| i.first_child()?.text()).map(String::from).collect();
        }
        items(&doc, list).unwrap().iter().map(|i| i.text().unwrap_or("").to_string()).collect()
    }

    /// Two cars installed together, one removed: the other is whole, then without both nothing is left.
    #[test]
    fn two_cars_install_together_and_each_can_go() {
        let dir = std::env::temp_dir().join(format!("vicerpf-twocars-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (ctx, g) = game(&dir);
        let root = dir.join("mods");
        let src = |n: &str| dir.join(format!("src-{n}"));
        let cars = ["vrcar1", "vrcar2"];
        for n in cars {
            package(&donor(), n, &format!("Shown {n}"), None).unwrap().write(&src(n), "1.0.2.1").unwrap();
        }
        let stock = mods::tests::snapshot(&g);
        // the stock lists with these cars' own lines after them, and their files and streamed models
        let check = |on: &[&str]| {
            let all = ctx.archives(&root.join("rpf")).unwrap();
            let read = |label: &str, stem: &str| {
                let a = all.iter().find(|a| a.label == label)?;
                a.entries.iter().find(|e| e.name == name64(stem)).map(|e| a.read(&ctx.exe, e).unwrap())
            };
            let with = |own: &[&str], file: &str| own.iter().map(|s| s.to_string()).chain(on.iter().map(|n| format!("{n}/{file}"))).collect::<Vec<_>>();
            let c = read(METADATA, "vehiclecontent").unwrap();
            let named = |own: &[&str]| own.iter().chain(on).map(|n| n.to_string()).collect::<Vec<_>>();
            assert_eq!(lines(&c, STOCK_CARS), named(&["fast", "other"]));
            assert_eq!(lines(&c, NAMED_IN[0]), named(&["other", "fast"]));
            assert_eq!(lines(&c, NAMED_IN[1]), named(&["fast"]).iter().map(|n| hash(n)).collect::<Vec<_>>());
            assert_eq!(lines(&c, CAR_FILES), with(&["fast/vehicleinfo", "x/y"], "vehicleinfo"));
            assert_eq!(lines(&c, CLASS_FILES), with(&["one/one", "two/two"], "vehicleclass"));
            let h = shown(&read("data.rpf", "data/vehiclehandling").unwrap(), HANDLINGS);
            assert_eq!((&h[..3], h.len()), (&shown(&handling(), HANDLINGS)[..], 3 + 2 * on.len()));
            let texts = crate::texttable::entries(&read(TEXTS, "global").unwrap()).unwrap().unwrap();
            let own = crate::texttable::entries(&crate::texttable::tests::table()).unwrap().unwrap();
            assert!(texts.len() == own.len() + 2 * on.len() && own.iter().all(|t| texts.contains(t)));
            for n in cars {
                let p = package(&donor(), n, "x", None).unwrap();
                let is_on = on.contains(&n);
                assert_eq!(h[3..].iter().filter(|i| i.1[0] == hash(n)).count(), 2 * is_on as usize);
                for l in labels(n) {
                    assert_eq!(texts.iter().any(|t| *t == (joaat(&l), format!("Shown {n}"))), is_on, "{l}");
                }
                for f in ["vehicleinfo", "vehicleclass"] {
                    assert_eq!(read(METADATA, &format!("{n}/{f}")), is_on.then(|| p.files[&format!("{METADATA}/{n}/{f}.zmt")].clone()), "{n}/{f}");
                }
                for (rest, bytes) in donor().models {
                    let f = root.join("loose").join(n).join("stream").join(format!("{n}{rest}"));
                    assert_eq!(std::fs::read(f).ok(), is_on.then_some(bytes));
                }
            }
        };
        let install = |n: &str| mods::install(&ctx, &g, &root, &src(n), false);
        for (first, last) in [("vrcar1", "vrcar2"), ("vrcar2", "vrcar1")] {
            install(first).unwrap();
            check(&[first]);
            install(last).unwrap();
            check(&[first, last]);
            mods::uninstall(&ctx, &g, &root, first).unwrap();
            check(&[last]);
            // the same mod again takes its own place
            install(last).unwrap();
            check(&[last]);
            mods::uninstall(&ctx, &g, &root, last).unwrap();
            let left: Vec<_> = crate::modpack::files(&root.join("rpf")).unwrap_or_default();
            assert!(!root.join("loose").exists() && left.iter().all(|f| !f.0.ends_with(".rpf")), "{left:?}");
        }
        assert!(mods::tests::snapshot(&g) == stock, "the game's files are as they were");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A car with values of its own, installed: the stock car's file is the same bytes and its records the same values.
    #[test]
    fn a_car_of_its_own_leaves_the_donor_as_it_was() {
        let dir = std::env::temp_dir().join(format!("vicerpf-owncar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (ctx, g) = game(&dir);
        let (src, root) = (dir.join("src"), dir.join("mods"));
        let p = package(&with_body(&[], false), "vrcar1", "Mine", Some(&an_own())).unwrap();
        p.write(&src, "1.0.2.1").unwrap();
        assert_eq!(mods::manifest(&src).unwrap()["cars"][0]["class"], 3);
        mods::install(&ctx, &g, &root, &src, false).unwrap();
        let read = |at: &Path, label: &str, stem: &str| {
            let all = ctx.archives(at).unwrap();
            let a = all.iter().find(|a| a.label == label).unwrap();
            a.read(&ctx.exe, a.entries.iter().find(|e| e.name == name64(stem)).unwrap()).unwrap()
        };
        let rpf = root.join("rpf");
        for f in ["fast/vehicleinfo", "other/vehicleinfo"] {
            assert!(read(&rpf, METADATA, f) == read(&g, METADATA, f), "{f}");
        }
        assert_eq!(read(&rpf, METADATA, "vrcar1/vehicleinfo"), p.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")]);
        let h = shown(&read(&rpf, "data.rpf", "data/vehiclehandling"), HANDLINGS);
        assert_eq!(h[..3], shown(&handling(), HANDLINGS));
        assert_eq!(h[3..].iter().map(|i| i.1.iter().map(|t| t.trim().to_string()).collect::<Vec<_>>()).collect::<Vec<_>>(), vec![vec![hash("vrcar1"), "99".into(), hash(""), String::new()]; 2]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A car or a streamed file that another mod has, one car too many, and a folder that is the person's own.
    #[test]
    fn an_install_that_clashes_is_refused_and_changes_nothing() {
        let dir = std::env::temp_dir().join(format!("vicerpf-carclash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (ctx, g) = game(&dir);
        let root = dir.join("mods");
        let install = |d: &Path| mods::install(&ctx, &g, &root, d, false);
        let car = |n: &str| {
            let d = dir.join(format!("src-{n}"));
            package(&donor(), n, "x", None).unwrap().write(&d, "1.0.2.1").unwrap();
            d
        };
        // the person's own loose folder is not taken, nor removed
        let own = root.join("loose/vrcar1/stream");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("mine.zft"), "mine").unwrap();
        let one = car("vrcar1");
        has(why(install(&one)), &["not from vicerpf", "Move that folder away"]);
        assert_eq!(std::fs::read(own.join("mine.zft")).unwrap(), b"mine");
        std::fs::remove_dir_all(root.join("loose")).unwrap();
        install(&one).unwrap();
        let before = mods::tests::snapshot(&root);
        let model = &donor().models[0].1;
        let same = mods::tests::a_mod(&dir, "samecar", &[(&content_file(), &serde_json::to_vec(&content_patch("vrcar1", &[])).unwrap())]);
        has(why(install(&same)), &["vrcar1 already adds a car named vrcar1", "uninstall that mod first"]);
        let file = mods::tests::a_mod(&dir, "samefile", &[("stream/VRCAR1.zft", model)]);
        has(why(install(&file)), &["vrcar1 already has the streamed file", "uninstall that mod first"]);
        let broken = mods::tests::a_mod(&dir, "broken", &[("stream/else.zft", b"no header")]);
        has(why(install(&broken)), &["stream/else.zft", "RSC8"]);
        // a mod may hold nothing but streamed files
        install(&mods::tests::a_mod(&dir, "models", &[("stream/else.zft", model)])).unwrap();
        assert_eq!(&std::fs::read(root.join("loose/models/stream/else.zft")).unwrap(), model);
        mods::uninstall(&ctx, &g, &root, "models").unwrap();
        assert!(!root.join("loose/models").exists());
        // 347 more fit, 348 don't: the small game has 2 of its own
        let many = |name: &str, n: usize| {
            let add: String = (0..n).map(|i| format!("<Item>c{i}/vehicleinfo</Item>")).collect();
            let p = json!({ "patches": [{ "xpath": format!("/*/{CAR_FILES}"), "add": add }] });
            mods::tests::a_mod(&dir, name, &[(&content_file(), &serde_json::to_vec(&p).unwrap())])
        };
        has(why(install(&many("toomany", 348))), &["room for 350 cars", "there would be 351", "uninstall"]);
        assert!(mods::tests::snapshot(&root) == before, "refused installs change nothing");
        install(&many("full", 347)).unwrap();
        has(why(install(&car("vrcar2"))), &["there would be 351"]);
        // the name of a car a mod adds is refused before the game is read
        let e = why(copy(&ctx, &g, "fast", "vrcar1", None, Some(&root), &dir.join("out")));
        has(e, &["the installed mod vrcar1", "use another name"]);
        assert!(!dir.join("out").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Every car of the game is copied in memory. Prints how many can be, and each reason with the cars it stops.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_stock_car_copies_or_says_why() {
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        // the archives inside others are found by their names
        ctx.names = vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap();
        let game = Game::open(&ctx, &dir).unwrap();
        game.check_new("vrcar1").unwrap();
        let cars = game.cars().unwrap();
        let (mut good, mut bad) = (0, BTreeMap::<String, Vec<&str>>::new());
        let (mut wrapped, mut elsewhere, mut plated) = (0, Vec::new(), Vec::new());
        for car in &cars {
            match game.donor(car).and_then(|d| Ok((package(&d, "vrcar1", "x", Some(&Own { wraps: true, ..Own::default() }))?, d))) {
                Ok((p, d)) => {
                    good += 1;
                    let file = |f: &str| p.files.get(&format!("{METADATA}/vrcar1/{f}.zmt")).map(|b| xml(b).unwrap());
                    let (old, new) = (xml(&d.info).unwrap(), file("vehicleinfo").unwrap());
                    let (old, new) = (Document::parse(&old).unwrap(), Document::parse(&new).unwrap());
                    let (old, new) = (items(&old, ITEMS).unwrap(), items(&new, ITEMS).unwrap());
                    // the kit and the layout have as many parts as the donor's, but for a number plate the layout got
                    let kit = *new.iter().find(|i| is(i, KIT)).unwrap();
                    let layout = *new.iter().find(|i| is(i, LAYOUT)).unwrap();
                    let count = |i: Node, l: &str| entries(i, l).count();
                    let name = tag("name");
                    let (k, on) = old.iter().filter(|i| is(i, KIT) && text(**i, KIT_CAR) == model_hex(car)).find_map(|k| {
                        let on: Vec<_> = old.iter().copied().filter(|l| is(l, LAYOUT) && text(*l, LAYOUT_KIT) == text(*k, &name)).collect();
                        (!on.is_empty()).then_some((*k, on))
                    }).unwrap();
                    assert_eq!(count(k, KIT_PARTS), count(kit, KIT_PARTS), "{car}: the kit of the copy has other parts");
                    let of = |l: Node| -> Vec<String> { entries(l, LAYOUT_PARTS).map(|i| i.text().unwrap_or("").to_string()).collect() };
                    let (plate, mut want) = (plate_for(on[0], &on, &d.plates), of(on[0]));
                    if !plate.is_empty() {
                        want.retain(|t| t != NO_PLATE);
                        want.extend(plate.iter().map(|t| t.to_string()));
                        assert_eq!(of(layout)[want.len() - plate.len()..], plate, "{car}: the plate is not at the end");
                        plated.push(car.as_str());
                    }
                    assert_eq!(want.len(), count(layout, LAYOUT_PARTS), "{car}: the layout of the copy has other parts");
                    // no name of a wrap or of a picture is in both cars
                    let donors = wraps(&old);
                    assert!(!new.iter().flat_map(|i| texts(*i)).any(|t| donors.contains(t)), "{car}: a wrap has the donor's name");
                    let named = |x: &str| -> HashSet<String> {
                        let x = Document::parse(x).unwrap();
                        items(&x, ITEMS).unwrap().iter().map(|i| text(*i, &tag("name")).to_string()).filter(|n| n.starts_with("0x") && n != NO_NAME).collect()
                    };
                    let theirs = d.other.iter().find(|o| o.0 == "vehicleinfostr").map(|o| named(&xml(&o.1).unwrap())).unwrap_or_default();
                    let ours = file("vehicleinfostr").map(|x| named(&x)).unwrap_or_default();
                    assert!(ours.is_disjoint(&theirs), "{car}: a picture has the donor's name");
                    let shows: Vec<_> = new.iter().filter(|i| is(i, WRAP)).map(|i| text(*i, &tag("data"))).collect();
                    wrapped += usize::from(!shows.is_empty());
                    assert!(!shows.iter().any(|n| theirs.contains(*n)), "{car}: a wrap names the donor's picture");
                    if shows.iter().any(|n| !ours.contains(*n)) {
                        elsewhere.push(car.as_str());
                    }
                }
                Err(e) => bad.entry(format!("{e:#}").replace(car.as_str(), "<car>")).or_default().push(car),
            }
        }
        println!("{good} of {} cars can be copied, {wrapped} of them with wraps", cars.len());
        println!("{} got a number plate from another layout: {}", plated.len(), plated.join(" "));
        println!("{} have a wrap whose picture isn't in their own file: {}", elsewhere.len(), elsewhere.join(" "));
        for (why, of) in &bad {
            println!("{} cars: {why}\n  {}", of.len(), of.join(" "));
        }
        assert!(good > 0);
    }

    /// Every stock car loses what only fits its own body when the new one has another shape, and nothing else.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_stock_car_loses_what_only_fits_its_own_body() {
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        ctx.names = vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap();
        let game = Game::open(&ctx, &dir).unwrap();
        let (name, elements) = (tag("name"), tag("elements"));
        let (mut good, mut choices, mut bad, mut changed, mut wrapped) = (0, 0, BTreeMap::<String, Vec<String>>::new(), Vec::new(), Vec::new());
        for car in game.cars().unwrap() {
            let Ok(d) = game.donor(&car) else { continue };
            assert!(d.shared.iter().all(|s| s.len() > 20), "the shared files have hardly any such parts");
            let made = |other_shape| package(&d, "vrcar1", "x", Some(&Own { other_shape, ..Own::default() }));
            let (old, new) = match made(false).and_then(|a| Ok((a, made(true)?))) {
                Ok(of) => of,
                Err(e) => {
                    bad.entry(format!("{e:#}").replace(&car, "<car>")).or_default().push(car);
                    continue;
                }
            };
            let [stock, old, new] = [d.info.clone(), old.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")].clone(), new.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")].clone()].map(|b| xml(&b).unwrap());
            let [stock, old, new] = [&stock, &old, &new].map(|x| Document::parse(x).unwrap());
            let [stock, old, new] = [&stock, &old, &new].map(|x| items(x, ITEMS).unwrap());
            let of = |l: &[Node], ty: &str, list: &str| -> Vec<String> { entries(*l.iter().find(|i| is(i, ty)).unwrap(), list).map(|i| i.text().unwrap_or("").trim().to_string()).collect() };
            let layout = of(&new, LAYOUT, LAYOUT_PARTS);
            assert!(layout.contains(&hash("vrcar1_chassis")), "{car}: no chassis");
            assert_eq!(of(&new, PART, &elements), [hash("vrcar1_body")], "{car}: more than the body on the chassis");
            assert!(new.iter().filter(|i| is(i, LAYOUT)).all(|i| child(*i, LAYOUT_LOAD).is_none_or(|l| l.text() == Some(NO_NAME))), "{car}: a load of the layout's own");
            // why each part went, read from the stock file again
            let why = |t: &String| {
                let p = stock.iter().find(|i| is(i, PART) && text(**i, &name) == t);
                let has = |l: &str, ty: &str| p.is_some_and(|p| entries(*p, l).any(|e| stock.iter().any(|i| is(i, ty) && text(*i, &name) == e.text().unwrap_or("").trim() && (ty == LOAD || !["", "0000000000000000"].contains(&text(*i, ELEMENT_MODEL))))));
                [("its own load", has(PART_WRAPS, LOAD)), ("its own model", has(&elements, ELEMENT)), ("a shared load", d.shared[0].contains(t)), ("a shared model", d.shared[1].contains(t)), ("a shared wrap", d.shared[2].contains(t))].into_iter().find(|w| w.1).map(|w| w.0)
            };
            let (gone, stays): (Vec<_>, Vec<_>) = of(&old, LAYOUT, LAYOUT_PARTS).into_iter().filter(|t| *t != hash("vrcar1_chassis")).partition(|t| !layout.contains(t));
            let whys: BTreeSet<_> = gone.iter().map(|t| why(t).unwrap_or_else(|| panic!("{car}: {t} went, and it has no load, no model and no wrap"))).collect();
            assert!(stays.iter().all(|t| why(t).is_none()), "{car}: {:?} stayed", stays.iter().find(|t| why(t).is_some()));
            let kit = |l: &[Node]| of(l, KIT, KIT_PARTS).into_iter().collect::<HashSet<_>>();
            assert!(kit(&old).difference(&kit(&new)).all(|t| why(t).is_some_and(|w| w.ends_with("load"))), "{car}: the shop lost more than loads");
            let [before, after] = [&old, &new].map(|l| of(l, KIT, KIT_CHOICES));
            assert!(!after.iter().any(|t| d.shared[0].contains(t)), "{car}: the shop has a choice of loads");
            choices += before.len() - after.len();
            good += 1;
            if gone.iter().any(|t| d.shared[2].contains(t)) {
                wrapped.push(car.to_string());
            }
            if !gone.is_empty() {
                changed.push(format!("{car} {} ({})", gone.len(), whys.into_iter().collect::<Vec<_>>().join(", ")));
            }
        }
        println!("{good} cars, {} of them lose a part, {choices} choices of loads gone:\n{}", changed.len(), changed.join("\n"));
        for (why, of) in &bad {
            println!("{} cars: {why}\n  {}", of.len(), of.join(" "));
        }
        println!("{} wear a shared wrap with a pattern: {}", wrapped.len(), wrapped.join(" "));
        // a new one can be made from one of them
        wrapped.retain(|c| crate::carbody::check_donor(c).is_ok());
        assert_eq!(wrapped, ["trailers"]);
        assert!(good > 200 && choices > 200);
    }

    /// Every stock car with a wrap in the shop takes liveries, and the others say why not.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_stock_car_takes_liveries_or_says_why() {
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        ctx.names = vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap();
        let game = Game::open(&ctx, &dir).unwrap();
        let (mut good, mut bad, mut used) = (0, BTreeMap::<String, Vec<String>>::new(), BTreeMap::<String, usize>::new());
        for car in game.cars().unwrap() {
            // a car that can't be copied at all is the matter of the test above
            let Ok(d) = game.donor(&car) else { continue };
            let Ok(plain) = package(&d, "vrcar1", "x", Some(&Own::default())) else { continue };
            let p = match package(&d, "vrcar1", "x", Some(&with_two_liveries())) {
                Ok(p) => p,
                Err(e) => {
                    bad.entry(format!("{e:#}").replace(&*car, "CAR")).or_default().push(car.to_string());
                    continue;
                }
            };
            good += 1;
            let file = |p: &Package, f: &str| shown(&p.files[&format!("{METADATA}/vrcar1/{f}.zmt")], ITEMS);
            let (old, new) = (file(&plain, "vehicleinfo"), file(&p, "vehicleinfo"));
            let count = |l: &[(String, Vec<String>)], t: &str| l.iter().filter(|i| i.0 == t).count();
            assert_eq!([PART, WRAP].map(|t| count(&new, t) - count(&old, t)), [2, 2], "{car}");
            assert_eq!(new.len(), old.len() + 4, "{car}");
            let slots = livery_slots(&p);
            assert!(slots[0] == slots[1] && WRAP_SLOTS.iter().any(|(s, v)| *s == slots[0].0 && *v == slots[0].1), "{car}: {slots:?}");
            *used.entry(slots[0].0.clone()).or_default() += 1;
            // both in the kit and the first in the layout, once each
            let of = |t: &str, n: usize| new.iter().find(|i| i.0 == t).unwrap().1.iter().flat_map(|f| f.split(' ')).filter(|x| *x == hash(&livery_part("vrcar1", n))).count();
            assert_eq!([of(KIT, 1), of(KIT, 3), of(LAYOUT, 1), of(LAYOUT, 3)], [1, 1, 1, 0], "{car}");
            assert_eq!(count(&file(&p, OTHER_FILES[0]), super::PICTURE), count(&file(&plain, OTHER_FILES[0]), super::PICTURE) + 2, "{car}");
        }
        println!("{good} cars take liveries, in the slots {used:?}");
        for (why, cars) in &bad {
            println!("{}: {why}: {}", cars.len(), cars.join(" "));
        }
        assert!(good > 200 && bad.keys().all(|e| e.contains("pick another")), "{good}");
    }

    /// Every car of the game finds the handling record it uses. Prints the cars whose record has another name.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn every_stock_car_finds_its_handling_record() {
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        // the archives inside others are found by their names
        ctx.names = vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap();
        let game = Game::open(&ctx, &dir).unwrap();
        let metadata = game.archive(METADATA).unwrap();
        let handling = game.read(game.archive("data.rpf").unwrap(), "data/vehiclehandling").unwrap();
        let cars = game.cars().unwrap();
        let mut bad = Vec::new();
        for car in &cars {
            let found = game.read(metadata, &format!("{car}/vehicleinfo")).and_then(|d| {
                let used = record(&d, car, &[CAR_HANDLING])?.remove(0);
                let n = handling_patch(&handling, car, &used, &[], "vrcar1")?["patches"].as_array().map_or(0, Vec::len);
                Ok((used, n))
            });
            match found {
                Ok((used, n)) if used != hash(car) || n != 1 => println!("{car} uses {used}, records: {n}"),
                Ok(_) => {}
                Err(e) => bad.push(format!("{car}: {e:#}")),
            }
        }
        println!("{} of {} cars find their record", cars.len() - bad.len(), cars.len());
        assert!(bad.is_empty(), "{bad:#?}");
    }

    /// With no name list the archives are found by their names' hashes, and the car installs in the same places.
    #[test]
    fn a_car_needs_no_name_list() {
        let dir = std::env::temp_dir().join(format!("vicerpf-nonames-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (ctx, g) = game(&dir);
        let cols = [(COL_LOC, 24), (COL_NAME, 8)];
        let p = dir.join("c.rpf");
        archive(&ctx, &p, &cols, vec![("vehicles_cars_sport", ZMT, handling())]);
        archive(&ctx, &g.join("levels.rpf"), &cols, vec![("levels/americas/vehicles/vehicles_cars_sport", RPF, std::fs::read(&p).unwrap())]);
        let bare = Ctx { names: crate::Names::default(), ..game(&dir.join("other")).0 };
        assert!(!bare.archives(&g).unwrap().iter().any(|a| a.label == METADATA), "the list is empty");
        let small = Game::open(&bare, &g).unwrap();
        for label in [METADATA, "levels.rpf/levels/americas/vehicles/vehicles_cars_sport.rpf"] {
            assert_eq!(small.archive(label).unwrap().label, label);
        }
        assert_eq!(small.cars().unwrap(), ["fast", "other"]);
        small.check_new("vrcar1").unwrap();
        has(why(small.check_new("taken")), &["taken_kit", "use another name"]);
        let (src, root) = (dir.join("src"), dir.join("mods"));
        let p = package(&donor(), "vrcar1", "x", None).unwrap();
        p.write(&src, "1.0.2.1").unwrap();
        mods::install(&bare, &g, &root, &src, false).unwrap();
        let all = ctx.archives(&root.join("rpf")).unwrap();
        let a = all.iter().find(|a| a.label == METADATA).unwrap();
        let e = a.entries.iter().find(|e| e.name == name64("vrcar1/vehicleinfo")).unwrap();
        assert_eq!(a.read(&ctx.exe, e).unwrap(), p.files[&format!("{METADATA}/vrcar1/vehicleinfo.zmt")]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_copy_that_can_not_be_made_says_why_and_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("vicerpf-nocopy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (ctx, g) = game(&dir);
        let out = dir.join("out");
        let copy = |from: &str, new: &str| why(copy(&ctx, &g, from, new, None, None, &out));
        has(copy("fast", "Bad Name"), &["1 to 15 of"]);
        has(copy("slow", "vrcar1"), &["slow is not one of the game's 2 cars", "like banshee"]);
        has(copy("fast", "vrcar1"), &["no class file", "pick another car"]);
        let game = Game::open(&ctx, &g).unwrap();
        has(why(game.check_new("other")), &["the game has a car named other"]);
        has(why(game.check_new("taken")), &["taken_kit", "use another name"]);
        game.check_new("vrcar1").unwrap();
        assert!(!out.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
