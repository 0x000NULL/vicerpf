//! The bytes of a new car made from one the game has: its record, kit, layout, class items, handling and the content
//! list's patch under a name of its own. The functions on bytes take one file each, so another source of cars can use
//! them. `vicerpf car copy` reads the files from the game and writes the mod folder.

use crate::hash::{joaat, name64};
use crate::{pso, write};
use anyhow::{bail, ensure, Context, Result};
use roxmltree::{Document, Node};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use std::ops::Range;

/// The archive with every car's records.
pub const METADATA: &str = "packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf";
#[doc(hidden)]
pub const HANDLING: &str = "data.rpf/data/vehiclehandling.zmt";
#[doc(hidden)]
pub const TEXTS: &str = "data.rpf/data/lang/american_final.rpf";
#[doc(hidden)]
pub const CLASSES: &str = "levels.rpf/levels/americas/vehicles/";

// item types
#[doc(hidden)]
pub const CAR: &str = "_0xE59AA857";
#[doc(hidden)]
pub const KIT: &str = "_0x78814510";
#[doc(hidden)]
pub const LAYOUT: &str = "_0x51019114";
#[doc(hidden)]
pub const PART: &str = "_0x0CAEF606";
#[doc(hidden)]
pub const ELEMENT: &str = "_0x77F2B89E";
/// A wrap: its `data` names its picture, an item of the car's vehicleinfostr.
#[doc(hidden)]
pub const WRAP: &str = "_0x44CC9D8C";
#[doc(hidden)]
pub const CLASS_ITEMS: [&str; 2] = ["_0x35113883", "_0x06B510A2"];
// lists
#[doc(hidden)]
pub const ITEMS: &str = "_0xB411FA7E";
#[doc(hidden)]
pub const HANDLINGS: &str = "_0xD7D2768D";
#[doc(hidden)]
pub const STOCK_CARS: &str = "_0x8FAF0800";
/// The files with car records the game reads, in vehiclecontent.
#[doc(hidden)]
pub const CAR_FILES: &str = "_0xBDA5F9F5";
#[doc(hidden)]
pub const CLASS_FILES: &str = "_0x7DF6A53C";
/// Two more lists of car names in vehiclecontent, by their paths under the root: the light files, and a priority list.
#[doc(hidden)]
pub const NAMED_IN: [&str; 2] = ["_0x413E2BC6/Item/_0x478ACA9A", "_0x38C23167/Item/_0x2FD9EC14"];
/// Fields that name data the stock car shares, such as another car's or a sound: the new car keeps the stock car's name
/// in them, because nothing with its own name is there.
#[doc(hidden)]
pub const KEPT: [&str; 3] = ["_0x907E59CD", "_0x1D2A64A8", "_0x30EEAC0E"];
/// The other files a car can have in its folder. Its record holds the hash of the path of each but the last.
#[doc(hidden)]
pub const OTHER_FILES: [&str; 4] = ["vehicleinfostr", "hullinfo", "handlinginfo", "lights"];
// fields
#[doc(hidden)]
pub const MODEL_NAME: &str = "_0x0B939623";
#[doc(hidden)]
pub const TEXTURE_NAME: &str = "_0xC07308CA";
#[doc(hidden)]
pub const CAR_HANDLING: &str = "_0xEC41BD9C";
#[doc(hidden)]
pub const GAME_NAME: &str = "_0x120E5836";
#[doc(hidden)]
pub const CLASS: &str = "_0x886C418D";
#[doc(hidden)]
pub const KIT_CAR: &str = "_0x9629979A";
#[doc(hidden)]
pub const LABEL: &str = "_0x73B59518";
#[doc(hidden)]
pub const LAYOUT_KIT: &str = "_0x7204A391";
#[doc(hidden)]
pub const HANDLING_NAME: &str = "_0x93DB5464";
#[doc(hidden)]
pub const HANDLING_PARENT: &str = "_0x49A01A86";
#[doc(hidden)]
pub const HANDLING_RECORDS: &str = "_0x41C8DEC7";
#[doc(hidden)]
pub const LAYOUT_PARTS: &str = "_0xE89B8540";
#[doc(hidden)]
pub const LAYOUT_COLOUR: &str = "_0x5BDC13E3";
#[doc(hidden)]
pub const KIT_PARTS: &str = "_0x381BAF1B";
/// A kit also names choices: items with a list of parts to pick one from.
#[doc(hidden)]
pub const KIT_CHOICES: &str = "_0xAB8E6E7D";
#[doc(hidden)]
pub const CHOICE: &str = "_0x63368D27";
#[doc(hidden)]
pub const CHOICE_PARTS: &str = "_0xBF340AAB";
#[doc(hidden)]
pub const ELEMENT_MODEL: &str = "_0x8605BF0E";
/// The wraps a part puts on the car.
#[doc(hidden)]
pub const PART_WRAPS: &str = "_0x61E1E572";
/// What a picture of a wrap has its pattern in.
#[doc(hidden)]
pub const PATTERN: &str = "_0x4363C5D0";
/// The pattern most of the wraps all cars share have. New cars wear such a wrap in the game and show no pattern.
#[doc(hidden)]
pub const PLAIN_PATTERN: &str = "d98c994fe77a0e79";

/// What puts loose things on a car, like crates, bags or dirt. A part names it in the same list as its wraps.
#[doc(hidden)]
pub const LOAD: &str = "_0x8F58F964";
/// The one a layout names without a part.
#[doc(hidden)]
pub const LAYOUT_LOAD: &str = "_0x618C23A5";
/// The files all cars share with parts that have a load, a model or a wrap with a pattern. The wheels, the brakes and the
/// plates are not here: a new car takes those from the game.
#[doc(hidden)]
pub const SHARED: [&str; 33] = [
    "aerials", "animscript_boat_radars", "animscript_boat_winds", "bonnets", "bumper_r", "curbfeelers", "flags",
    "intakes", "interiors", "lights_bonnet", "lights_front", "lights_roof", "lights_truckbed", "liverys",
    "mudflaps", "plaques", "police_platereaders", "policescanners", "propsets_cargo", "propsets_exterior",
    "propsets_interior", "searchlights", "seats", "shifters", "sirens_exts", "sirens_interior", "sirens_roofs",
    "snorkels", "spoilers", "steerings", "tow_secmotion", "towbars", "truckbeds",
];

/// The game's number plates and their frames are parts in a file all cars share. A layout of a car names one of each, or
/// `NO_PLATE`, or none.
#[doc(hidden)]
pub const PLATES: &str = "_common/plates";
#[doc(hidden)]
pub const PLATE_SLOTS: [&str; 2] = ["0xA239AC32", "0xE6190438"];
#[doc(hidden)]
pub const NO_PLATE: &str = "0x6ACCED78";

/// The hash of an item without a name, and of a field that names nothing.
#[doc(hidden)]
pub const NO_NAME: &str = "0x00000000";

/// A field by its plain name, as the XML shows it without a name list.
#[doc(hidden)]
pub fn tag(name: &str) -> String {
    format!("_0x{:08X}", joaat(name))
}

/// A name's hash as a field of text or a number shows it.
#[doc(hidden)]
pub fn hash(name: &str) -> String {
    format!("0x{:08X}", joaat(name))
}

/// A model's name64 as its field shows it: the eight bytes as they are stored.
#[doc(hidden)]
pub fn model_hex(name: &str) -> String {
    name64(name).to_le_bytes().iter().map(|b| format!("{b:02x}")).collect()
}

#[doc(hidden)]
pub fn kit_name(new: &str) -> String {
    format!("{new}_kit")
}

#[doc(hidden)]
pub fn layout_name(new: &str) -> String {
    format!("{new}_layout")
}

/// The part that holds the car's body, and the element in it that names the model.
#[doc(hidden)]
pub fn chassis_name(new: &str) -> String {
    format!("{new}_chassis")
}

#[doc(hidden)]
pub fn body_name(new: &str) -> String {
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
#[doc(hidden)]
pub fn labels(new: &str) -> [String; 2] {
    [new.to_string(), label(new)]
}

/// A data file as XML with every name and hash as a number, so the same file reads the same with any name list.
/// `d` is an ordinary file, or a resource as a loose file (RSC8), as `Game::load` gives it.
#[doc(hidden)]
pub fn xml(d: &[u8]) -> Result<String> {
    let (virt, body) = write::resource_file(d.to_vec());
    pso::to_xml(&body, virt.unwrap_or(0), &crate::psin::Dict(&|_: u32| None))?.context("not a data file vicerpf reads")
}

/// `d` with the edited `x` put in: a resource comes back as a loose one (RSC8), any other file as it is.
#[doc(hidden)]
pub fn put(d: &[u8], x: &str) -> Result<Vec<u8>> {
    let (virt, body) = write::resource_file(d.to_vec());
    let Some(virt) = virt else { return pso::apply(d, 0, x) };
    ensure!(d.starts_with(b"RSC8"), "a sized resource file (VRES): give a loose one, as `cat --loose` writes it");
    let new = pso::apply(&body, virt, x)?;
    // the physical block keeps its length
    let virt = (virt + new.len() as u64).checked_sub(body.len() as u64).context("the changed resource is too short")?;
    write::loose_resource(&d[8..16], &new, Some(virt))
}

#[doc(hidden)]
pub fn child<'a, 'i>(n: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    n.children().find(|c| c.has_tag_name(name))
}

#[doc(hidden)]
pub fn text<'a>(n: Node<'a, '_>, name: &str) -> &'a str {
    child(n, name).and_then(|c| c.text()).unwrap_or("").trim()
}

/// The typed items of the root's list `list`.
#[doc(hidden)]
pub fn items<'a, 'i>(doc: &'a Document<'i>, list: &str) -> Result<Vec<Node<'a, 'i>>> {
    let l = child(doc.root_element(), list).with_context(|| format!("it has no list {list}"))?;
    Ok(l.children().filter(Node::is_element).collect())
}

#[doc(hidden)]
pub fn is(n: &Node, ty: &str) -> bool {
    n.attribute("type") == Some(ty)
}

/// Changes to parts of an XML text that don't overlap.
#[derive(Default)]
#[doc(hidden)]
pub struct Edits(Vec<(Range<usize>, String)>);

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

    pub fn delete(&mut self, item: Node) {
        let at = item.range().start + 1 + item.tag_name().name().len();
        self.0.push((at..at, " delete=\"1\"".into()));
    }

    pub fn apply(mut self, text: &str) -> String {
        self.0.sort_by_key(|e| std::cmp::Reverse(e.0.start));
        let mut s = text.to_string();
        for (r, new) in self.0 {
            s.replace_range(r, &new);
        }
        s
    }
}

/// Puts `new` where the bytes of `old` are in `d`, at every fourth byte. Returns how often.
#[doc(hidden)]
pub fn swap<const N: usize>(d: &mut [u8], old: [u8; N], new: [u8; N]) -> usize {
    let at: Vec<usize> = (0..d.len()).step_by(4).filter(|o| d[*o..].starts_with(&old)).collect();
    for o in &at {
        d[*o..*o + N].copy_from_slice(&new);
    }
    at.len()
}

/// Gives a file the new car's name wherever it has the donor's as a model or as a hash.
#[doc(hidden)]
pub fn rename(d: &mut [u8], donor: &str, new: &str) -> usize {
    swap(d, name64(donor).to_le_bytes(), name64(new).to_le_bytes()) + swap(d, joaat(donor).to_le_bytes(), joaat(new).to_le_bytes())
}

/// A car's own file with its record, a kit and a layout, cut and renamed.
#[derive(Debug)]
pub struct Info {
    pub bytes: Vec<u8>,
    /// the class number the game sorts the car under
    pub class: u32,
    /// the pictures its wraps name, still under the donor's names
    pub pictures: HashSet<String>,
}

/// The car record of `donor` in its file.
#[doc(hidden)]
pub fn car_record<'a, 'i>(list: &[Node<'a, 'i>], donor: &str) -> Option<Node<'a, 'i>> {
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
}

/// The entries of the plain list `l` of an item, none where it has no such list.
#[doc(hidden)]
pub fn entries<'a, 'i>(n: Node<'a, 'i>, l: &str) -> impl Iterator<Item = Node<'a, 'i>> {
    child(n, l).into_iter().flat_map(|c| c.children()).filter(Node::is_element)
}

/// The names of the wraps in a car's file, and of every item that names one of them, straight or through another item.
/// The game loads and drops their pictures with the car. A copy that shares a picture's name with its donor can be left
/// with the picture of a car that is gone, and the game crashes on it. So a new car has none of these under the donor's
/// names. A name of 0 is no name: every empty field reads the same.
#[doc(hidden)]
pub fn wraps<'a>(list: &[Node<'a, '_>]) -> HashSet<&'a str> {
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
#[doc(hidden)]
pub fn texts<'a>(i: Node<'a, '_>) -> Vec<&'a str> {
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
#[doc(hidden)]
pub fn plate_parts(d: &[u8]) -> Result<[HashSet<String>; 2]> {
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
    let pictures: HashSet<_> = list.iter().filter(|i| !["", &none, PLAIN_PATTERN].contains(&text(**i, PATTERN))).map(|i| text(*i, &name)).collect();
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
#[doc(hidden)]
pub fn shared_parts(files: &[String]) -> Result<[HashSet<String>; 3]> {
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
#[doc(hidden)]
pub fn plate_for<'a>(layout: Node, others: &[Node<'a, '_>], plates: &[HashSet<String>; 2]) -> Vec<&'a str> {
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

/// `donor`'s vehicleinfo cut to its record, its first kit that has a layout and that kit's first layout, all three
/// under `new`'s names. Everything else in them stays the donor's, but for the wraps and what `own` changes. The wraps go,
/// or with `own.wraps` come along: each one the car, its kit or its layout names, and the parts it is in. A layout without
/// one of `plates` gets that of another layout of the kit. With `own.other_shape` the loads go, and so do the parts with a
/// model that the layout names: the donor's own, and those in `shared` (`shared_parts`), where a wrap with a pattern is
/// enough too.
pub fn info(d: &[u8], donor: &str, new: &str, own: Option<&Own>, plates: &[HashSet<String>; 2], shared: &[HashSet<String>; 3]) -> Result<Info> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let list = items(&doc, ITEMS)?;
    let car = car_record(&list, donor).with_context(|| format!("it has no car record of {donor}"))?;
    let kits: Vec<_> = list.iter().copied().filter(|i| is(i, KIT) && text(*i, KIT_CAR) == model_hex(donor)).collect();
    ensure!(!kits.is_empty(), "it has no kit of {donor}: pick another car to copy");
    let name = tag("name");
    // In cometretro, declasse500, devanity, hermes, jugular and stallion a layout's label is the same value as the name of a
    // part with a wrap, and `Edits::names` would rename it. It is never the first layout, the one taken here.
    let layout = |kit: Node| list.iter().copied().find(|i| is(i, LAYOUT) && text(*i, LAYOUT_KIT) == text(kit, &name));
    let (kit, layout) = kits.iter().find_map(|k| Some((*k, layout(*k)?))).with_context(|| format!("it has no layout for a kit of {donor}: pick another car to copy"))?;

    let mut e = Edits::default();
    let mut keep = vec![car, kit, layout];
    // the parts the car loses, and the one that gets a new name
    let (wraps, mut without, mut chassis) = (wraps(&list), Vec::new(), None);
    // the items with a wrap that it keeps, and their new names
    let (mut wrapped, mut names) = (Vec::new(), HashMap::new());
    let other = own.is_some_and(|o| o.other_shape);
    if let Some(own) = own {
        let [body, part] = own_body(&mut e, &list, layout, donor, new, own)?;
        keep.extend([list[body], list[part]]);
        if own.wraps {
            wrapped = reached(&list, &keep, keep.iter().flat_map(|i| texts(*i)).collect(), &wraps);
            names = own_names(&wrapped, new);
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
    let [loads, models, _] = if other { stock_parts(&list, &model_hex(donor), shared) } else { Default::default() };
    if other && child(layout, LAYOUT_LOAD).is_some() {
        e.set(layout, LAYOUT_LOAD, NO_NAME)?;
    }
    let bare = own.is_some_and(|o| o.bare);
    // only the kit loses these
    let mut worn = Vec::new();
    if bare {
        worn.extend(list.iter().filter(|i| is(i, PART) && entries(**i, &tag("elements")).next().is_some()).map(|i| text(*i, &name)).filter(|n| !n.is_empty()));
    }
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
        if let Some(f) = i.descendants().find(|f| f.is_element() && f.text().is_some_and(|t| wraps.contains(t.trim()))) {
            bail!("the {} of {donor} names a wrap in {}, and it can't have a name of its own there: pick another car to copy", i.attribute("type").unwrap_or("item"), f.tag_name().name());
        }
    }
    // the handling and model names below the layout, and what the cut leaves in the file
    let mut bytes = cut.clone();
    rename(&mut bytes, donor, new);
    Ok(Info { bytes: put_back(&cut, bytes, &KEPT)?, class, pictures })
}

/// Gives `fields` of `d`, and everything in them, the text they have in `before`, the same file before `rename`.
#[doc(hidden)]
pub fn put_back(before: &[u8], d: Vec<u8>, fields: &[&str]) -> Result<Vec<u8>> {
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

/// A class file cut to the items of `donor`, under `new`'s name.
pub fn class(d: &[u8], donor: &str, new: &str) -> Result<Vec<u8>> {
    let x = xml(d)?;
    let doc = Document::parse(&x)?;
    let (name, own) = (tag("name"), model_hex(donor));
    let (mut e, mut kept) = (Edits::default(), Vec::new());
    for i in items(&doc, ITEMS)? {
        if text(i, &name) == own {
            e.set(i, &name, &model_hex(new))?;
            kept.push(i.attribute("type").unwrap_or(""));
        } else {
            e.delete(i);
        }
    }
    for t in CLASS_ITEMS {
        ensure!(kept.contains(&t), "it has no {t} of {donor}");
    }
    own_models(put(d, &e.apply(&x))?, donor, new)
}

/// One of the files the game loads and drops with a car, cut to the items under the car's own name and the pictures the
/// new car's wraps name, which get names of `new`. Any other item has a name the donor's own file also has, and the game
/// can keep the one of the two that is dropped first. Also returns the new names of the pictures, by their old ones.
#[doc(hidden)]
pub fn own_items(d: &[u8], donor: &str, new: &str, pictures: &HashSet<String>) -> Result<(Vec<u8>, HashMap<String, String>)> {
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
    let names = own_names(&shown, new);
    keep.extend(shown);
    keep.iter().for_each(|i| e.names(*i, &names));
    other.iter().filter(|i| !keep.contains(i)).for_each(|i| e.delete(*i));
    Ok((put(d, &e.apply(&x))?, names.into_iter().map(|(old, new)| (old.to_string(), new)).collect()))
}

/// Gives the wraps in a new car's file the new names of their pictures. A picture that isn't in the donor's own file keeps
/// its name.
#[doc(hidden)]
pub fn own_pictures(d: &[u8], names: &HashMap<String, String>) -> Result<Vec<u8>> {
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
#[doc(hidden)]
pub fn own_lights(d: &mut [u8], new: &str) -> Result<()> {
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
#[doc(hidden)]
pub fn model_list(car: &str) -> Vec<u8> {
    ["_hi", "_mid", ""].iter().flat_map(|part| name64(&format!("{car}{part}")).to_le_bytes()).collect()
}

/// The class item of `donor` lists the car's three models by name. With the donor's names left in it the game draws only
/// the far model of `new`, at every distance.
fn own_models(d: Vec<u8>, donor: &str, new: &str) -> Result<Vec<u8>> {
    let kind: Vec<u8> = d.iter().skip(8).take(8).copied().collect();
    let (virt, mut body) = write::resource_file(d);
    let old = model_list(donor);
    let at: Vec<usize> = (0..body.len()).step_by(8).filter(|o| body[*o..].starts_with(&old)).collect();
    ensure!(at.len() == 1, "it lists the near, middle and far model of {donor} {} times, not once", at.len());
    body[at[0]..at[0] + old.len()].copy_from_slice(&model_list(new));
    match virt {
        Some(v) => write::loose_resource(&kind, &body, Some(v)),
        None => {
            pso::checksum(&mut body);
            Ok(body)
        }
    }
}

/// The typed records of the handling item `i`.
#[doc(hidden)]
pub fn kids<'a, 'i>(i: Node<'a, 'i>) -> impl Iterator<Item = Node<'a, 'i>> {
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
#[doc(hidden)]
pub fn first_class<T>(name: &str, files: impl Iterator<Item = (T, String, Result<Vec<u8>>)>) -> Result<(T, Vec<u8>)> {
    let mut why = Vec::new();
    for (of, path, d) in files {
        let d = d?;
        match class(&d, name, name) {
            Ok(_) => return Ok((of, d)),
            Err(e) => why.push(format!("{path}: {e:#}")),
        }
    }
    let why = if why.is_empty() { String::new() } else { format!(" ({})", why.join("; ")) };
    bail!("no class file under {CLASSES} has {name} with its model{why}: pick another car to copy")
}

/// The lists in `NAMED_IN` that have `car`, each by its path in the content list `d`. The path finds the list by the
/// car's name in it, so it still fits after another mod adds or removes a list.
#[doc(hidden)]
pub fn named_in(d: &[u8], car: &str) -> Result<Vec<String>> {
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

