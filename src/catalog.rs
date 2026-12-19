//! `vicerpf catalog items <game>`: every item the game names, by kind (`items`); `catalog peds`: the peds' base
//! fragments by kind (`peds`).
//! `vicerpf catalog weapons <game>`: the game's weapons from their metadata, `<weapon>/weaponinfo.zmt` of packs.rpf's
//! `packs/base/data/weapons/weapon_metadata.rpf`: each one's display name and base model.
//!
//! weaponinfo.zmt is PSIN data whose field names are not known; these were found from the data (docs/FORMAT.md,
//! "Weapons"): 0xBA466B50 holds the label, a key of the text table `idb_weapon` (0x63701876 is "Duke 1922"), and
//! 0x873EF899 the joaat of a model's name, the weapon's base model (the shortest) and its parts' (grips, barrels,
//! magazines), all in data.rpf's `models/weapons.rpf`. A weapon whose data names no label is not one a player
//! holds (vehicle weapons, animals, damage kinds such as drowning) and is listed with that reason.

use crate::Ctx;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::Path;
use vicerpf_core::hash::joaat;

const LABEL: &str = "_0xBA466B50";
const MODEL: &str = "_0x873EF899";

/// One weapon of the catalog.
pub struct Weapon {
    /// Its folder in weapon_metadata.rpf (weapon_pistol_service).
    pub id: String,
    pub label: Option<String>,
    /// Its base model's name (w_pi_duke_01), a `.zdr` or `.zft` in models/weapons.rpf (with _hi and _mid after it).
    pub model: Option<String>,
    /// That model's entry in models/weapons.rpf: the `_hi` one where there is one.
    pub entry: Option<String>,
}

/// The hex values (`0x` and 8 digits) of the elements named `tag` in `xml`, in order.
fn values(xml: &str, tag: &str) -> Vec<u32> {
    let open = format!("<{tag}>0x");
    xml.match_indices(&open).filter_map(|(i, _)| u32::from_str_radix(xml.get(i + open.len()..i + open.len() + 8)?, 16).ok()).collect()
}

/// The display name and base model of a weapon, from its weaponinfo XML.
fn weapon(id: &str, xml: &str, labels: &HashMap<u32, String>, models: &HashMap<u32, String>) -> Weapon {
    let label = values(xml, LABEL).into_iter().find_map(|h| labels.get(&h).cloned());
    let model = values(xml, MODEL).into_iter().filter_map(|h| models.get(&h)).min_by_key(|m| (m.len(), m.as_str())).cloned();
    Weapon { id: id.to_string(), label, model, entry: None }
}

/// The weapons of the game folder `game`, sorted by id.
pub fn weapons(ctx: &Ctx, exe: &Path, game: &Path) -> Result<Vec<Weapon>> {
    let at = |p: &str| format!("{}/{p}", game.display());
    let (table, e) = ctx.open(&at("data.rpf/data/lang/american_final.rpf/idb_weapon.zldbmt"))?;
    let labels: HashMap<u32, String> = crate::texttable::entries(&table.read(&ctx.exe, &e.context("idb_weapon is not an entry")?)?)?.context("idb_weapon is not a text table")?.into_iter().collect();
    let (ma, _) = ctx.open(&at("data.rpf/models/weapons.rpf"))?;
    // the models' names without the level of detail after them (w_pi_duke_01_hi.zft: w_pi_duke_01), which is the
    // name the metadata gives, and each one's entry (the _hi one before the others)
    let mut models: HashMap<u32, String> = HashMap::new();
    let mut entries: HashMap<String, String> = HashMap::new();
    for e in &ma.entries {
        let n = ctx.name(e);
        let Some(stem) = n.strip_suffix(".zft").or_else(|| n.strip_suffix(".zdr")) else { continue };
        let base = stem.trim_end_matches("_hi").trim_end_matches("_mid").to_string();
        if stem.ends_with("_hi") || !entries.contains_key(&base) {
            entries.insert(base.clone(), n.clone());
        }
        models.insert(joaat(&base), base);
    }
    let (meta, _) = ctx.open(&at("packs.rpf/packs/base/data/weapons/weapon_metadata.rpf"))?;
    let names = crate::convert::joaat_names(exe)?;
    let lookup = |h: u32| names.get(&h).cloned();
    let dict = crate::psin::Dict(&lookup);
    let mut out = Vec::new();
    for e in &meta.entries {
        let name = ctx.name(e);
        let Some(id) = name.strip_suffix("/weaponinfo.zmt") else { continue };
        let xml = crate::convert::psin_xml(&meta.read(&ctx.exe, e)?, &dict).with_context(|| format!("{name}"))?;
        let mut w = weapon(id, &xml, &labels, &models);
        w.entry = w.model.as_ref().and_then(|m| entries.get(m).cloned());
        out.push(w);
    }
    out.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(out)
}

/// `vicerpf catalog weapons`: a line a weapon (JSON with --json), then the counts; with `glb`, each named weapon's
/// model converted into that folder as `<id>.glb` (its textures in it), to make its picture from.
pub fn run(ctx: &Ctx, exe: &Path, game: &Path, glb: Option<&Path>) -> Result<()> {
    let ws = weapons(ctx, exe, game)?;
    if let Some(dir) = glb {
        let tmp = dir.join(".convert");
        for w in ws.iter().filter(|w| w.label.is_some()) {
            let Some(entry) = &w.entry else { continue };
            crate::convert::run(ctx, exe, &format!("{}/data.rpf/models/weapons.rpf/{entry}", game.display()), &tmp, false, false, false, None)?;
            let made = tmp.join("data.rpf").join("models").join("weapons.rpf").join(format!("{entry}.glb"));
            std::fs::rename(&made, dir.join(format!("{}.glb", w.id))).with_context(|| format!("{}: no glb from {entry}", w.id))?;
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }
    for w in &ws {
        if ctx.json {
            println!("{}", serde_json::json!({ "id": w.id, "label": w.label, "model": w.model, "entry": w.entry, "reason": w.label.is_none().then_some("no label: not a weapon a player holds (a vehicle weapon, an animal or a kind of damage)") }));
        } else {
            match &w.label {
                Some(l) => println!("{}  {l}  {}", w.id, w.model.as_deref().unwrap_or("(no model named)")),
                None => println!("{}  (no label: not a weapon a player holds)", w.id),
            }
        }
    }
    let named = ws.iter().filter(|w| w.label.is_some()).count();
    let modelled = ws.iter().filter(|w| w.label.is_some() && w.model.is_some()).count();
    if ctx.json {
        println!("{}", serde_json::json!({ "weapons": ws.len(), "named": named, "with_model": modelled }));
    } else {
        println!("{} weapons: {named} with a name ({modelled} of them with a model), {} without (not held by a player)", ws.len(), ws.len() - named);
    }
    Ok(())
}

/// `vicerpf catalog items`: every item the game names, from the `idb_*` text tables of data.rpf's
/// `data/lang/american_final.rpf` (idb_weapon, idb_vehicle, idb_clothing, idb_shop_menu ...): the kind (the table's
/// name after idb_), the item's hash and its display name; then the count of each kind.
pub fn items(ctx: &Ctx, game: &Path) -> Result<()> {
    let (lang, _) = ctx.open(&format!("{}/data.rpf/data/lang/american_final.rpf", game.display()))?;
    let mut counts: Vec<(String, usize)> = Vec::new();
    let mut tables: Vec<(String, &vicerpf_core::rpf::Entry)> = lang.entries.iter().filter_map(|e| { let n = ctx.name(e); n.strip_prefix("idb_").and_then(|k| k.strip_suffix(".zldbmt")).map(|k| (k.to_string(), e)) }).collect();
    tables.sort_by(|a, b| a.0.cmp(&b.0));
    for (kind, e) in tables {
        let mut list = crate::texttable::entries(&lang.read(&ctx.exe, e)?)?.with_context(|| format!("idb_{kind} is not a text table"))?;
        list.sort_by(|a, b| a.1.cmp(&b.1));
        for (h, label) in &list {
            if ctx.json {
                println!("{}", serde_json::json!({ "kind": kind, "hash": format!("0x{h:08X}"), "label": label }));
            } else {
                println!("{kind}  0x{h:08X}  {label}");
            }
        }
        counts.push((kind, list.len()));
    }
    let total: usize = counts.iter().map(|c| c.1).sum();
    if ctx.json {
        println!("{}", serde_json::json!({ "items": total, "kinds": counts.iter().map(|(k, n)| (k.clone(), *n)).collect::<std::collections::BTreeMap<_, _>>() }));
    } else {
        println!("{total} items of {} kinds: {}", counts.len(), counts.iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(", "));
    }
    Ok(())
}

/// The kind of a ped by its fragment's name in metaped_fragments.rpf: the prefix the game's names follow.
fn ped_kind(name: &str) -> &'static str {
    const KINDS: [(&str, &str); 9] = [("crm_", "mammal"), ("crb_", "bird"), ("crf_", "fish"), ("crr_", "reptile"), ("cra_", "amphibian"), ("crc_", "crustacean"), ("cri_", "insect or spider"), ("a_c_", "animal"), ("ambient_", "human body")];
    KINDS.iter().find(|(p, _)| name.starts_with(p)).map_or("other", |k| k.1)
}

/// `vicerpf catalog peds`: the peds' base fragments of packs.rpf's `packs/base/models/metaped_fragments.rpf` (a ped
/// is one of them dressed with parts its kits list), each with its kind; with `glb`, each one converted into that
/// folder as `<name>.glb` to make its picture from.
pub fn peds(ctx: &Ctx, exe: &Path, game: &Path, glb: Option<&Path>) -> Result<()> {
    let arch = format!("{}/packs.rpf/packs/base/models/metaped_fragments.rpf", game.display());
    let (a, _) = ctx.open(&arch)?;
    let mut names: Vec<String> = a.entries.iter().map(|e| ctx.name(e)).filter(|n| n.ends_with(".zft")).collect();
    names.sort();
    let mut counts = std::collections::BTreeMap::<&str, usize>::new();
    for n in &names {
        let (stem, kind) = (n.trim_end_matches(".zft"), ped_kind(n));
        *counts.entry(kind).or_default() += 1;
        if ctx.json {
            println!("{}", serde_json::json!({ "name": stem, "kind": kind }));
        } else {
            println!("{stem}  {kind}");
        }
        if let Some(dir) = glb {
            let tmp = dir.join(".convert");
            crate::convert::run(ctx, exe, &format!("{arch}/{n}"), &tmp, false, false, false, None)?;
            let made = tmp.join("packs.rpf").join("packs").join("base").join("models").join("metaped_fragments.rpf").join(format!("{n}.glb"));
            std::fs::rename(&made, dir.join(format!("{stem}.glb"))).with_context(|| format!("no glb from {n}"))?;
        }
    }
    if let Some(dir) = glb {
        let _ = std::fs::remove_dir_all(dir.join(".convert"));
    }
    if ctx.json {
        println!("{}", serde_json::json!({ "peds": names.len(), "kinds": counts }));
    } else {
        println!("{} peds: {}", names.len(), counts.iter().map(|(k, n)| format!("{n} {k}")).collect::<Vec<_>>().join(", "));
    }
    Ok(())
}

/// The archives under levels.rpf's `levels/americas/<group>/` (props, interiors), nested ones included, as
/// (the folder after `<group>/`, the archive's file stem, the archive); `_metadata` archives (the archetypes) left out.
fn level_archives(ctx: &Ctx, game: &Path, group: &str) -> Result<Vec<(String, String, vicerpf_core::rpf::Archive)>> {
    let (top, _) = ctx.open(&format!("{}/levels.rpf", game.display()))?;
    let mut all = Vec::new();
    ctx.nested_all(top, &mut all);
    let key = format!("/levels/americas/{group}/");
    let mut out: Vec<_> = all
        .into_iter()
        .filter_map(|a| {
            let (folder, stem) = level_place(&a.label, &key)?;
            Some((folder, stem, a))
        })
        .collect();
    out.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    Ok(out)
}

/// An archive's (folder after `key`, file stem) when it lies directly in a folder under `key` and is not a `_metadata` one.
fn level_place(label: &str, key: &str) -> Option<(String, String)> {
    let (folder, file) = label.split_once(key)?.1.rsplit_once('/')?;
    let stem = file.strip_suffix(".rpf")?;
    (!stem.ends_with("_metadata") && !folder.contains(".rpf")).then(|| (folder.to_string(), stem.to_string()))
}

/// `vicerpf catalog props`: every prop model (`.zft` fragment or `.zdr` drawable) of the archives under levels.rpf's
/// `levels/americas/props/<category>/`, with its category and archive; with `glb`, each one converted into that folder
/// as `<name>.glb` to make its picture from.
pub fn props(ctx: &Ctx, exe: &Path, game: &Path, glb: Option<&Path>) -> Result<()> {
    let pf = ctx.exe.platform;
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let mut n = 0;
    for (category, archive, a) in level_archives(ctx, game, "props")? {
        let mut models: Vec<String> = a.entries.iter().map(|e| ctx.name(e)).filter(|m| m.ends_with(&pf.ext("ft")) || m.ends_with(&pf.ext("dr"))).collect();
        models.sort();
        for m in &models {
            let (stem, kind) = m.rsplit_once('.').map_or((m.as_str(), ""), |(s, x)| (s, if x == pf.ext("ft").trim_start_matches('.') { "fragment" } else { "drawable" }));
            if ctx.json {
                println!("{}", serde_json::json!({ "name": stem, "category": category, "archive": archive, "kind": kind }));
            } else {
                println!("{stem}  {category}  {archive}  {kind}");
            }
            if let Some(dir) = glb {
                let tmp = dir.join(".convert");
                crate::convert::run(ctx, exe, &format!("{}/{m}", a.label), &tmp, false, false, false, None)?;
                let made = crate::modpack::files(&tmp)?.into_iter().find(|(r, _)| r.ends_with(&format!("{m}.glb"))).with_context(|| format!("no glb from {m}"))?;
                std::fs::rename(&made.1, dir.join(format!("{stem}.glb")))?;
                let _ = std::fs::remove_dir_all(&tmp);
            }
        }
        *counts.entry(category).or_default() += models.len();
        n += models.len();
    }
    if ctx.json {
        println!("{}", serde_json::json!({ "props": n, "categories": counts }));
    } else {
        println!("{n} props in {} categories: {}", counts.len(), counts.iter().map(|(k, c)| format!("{c} {k}")).collect::<Vec<_>>().join(", "));
    }
    Ok(())
}

/// `vicerpf catalog interiors`: every interior, an archive under levels.rpf's `levels/americas/interiors/<kind>/`
/// (unique or instanced), with its count of models; with `glb`, all its models in one `<name>.glb` in that folder,
/// to make its picture from.
pub fn interiors(ctx: &Ctx, exe: &Path, game: &Path, glb: Option<&Path>) -> Result<()> {
    let pf = ctx.exe.platform;
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    let mut n = 0;
    for (kind, name, a) in level_archives(ctx, game, "interiors")? {
        let models = a.entries.iter().filter(|e| ctx.name(e).ends_with(&pf.ext("dr"))).count();
        if ctx.json {
            println!("{}", serde_json::json!({ "name": name, "kind": kind, "models": models }));
        } else {
            println!("{name}  {kind}  {models} models");
        }
        if let Some(dir) = glb {
            std::fs::create_dir_all(dir)?;
            if let Err(e) = crate::convert::all_models(ctx, exe, &a, &name, dir) {
                eprintln!("{name}: no picture: {e:#}");
            }
        }
        *counts.entry(kind).or_default() += 1;
        n += 1;
    }
    if ctx.json {
        println!("{}", serde_json::json!({ "interiors": n, "kinds": counts }));
    } else {
        println!("{n} interiors: {}", counts.iter().map(|(k, c)| format!("{c} {k}")).collect::<Vec<_>>().join(", "));
    }
    Ok(())
}

/// One entry of `catalog export`, in the form ViceHook's runtime catalogs (W18) use: `key` is the id the game takes
/// for it (8 hex digits for a joaat, 16 for a name64), `id` its internal name where known, `label` the joaat of its
/// text (8 hex digits) and `name` that text in English; a part's and a paint's `slot` is the joaat of its slot,
/// `models` the vehicles whose vehicleinfo names it (none for a common part) and `values` a step's sizes.
#[derive(Debug, PartialEq)]
pub struct Item {
    pub kind: &'static str,
    pub key: String,
    pub id: String,
    pub label: String,
    pub name: String,
    pub slot: String,
    pub models: Vec<String>,
    pub values: Vec<(String, f64)>,
}

/// The kinds `catalog export` writes, in order.
pub const KINDS: [&str; 8] = ["weapon", "vehicle", "ped", "clothing", "kit", "part", "paint", "shopitem"];

/// The member of a vehicle's metadata that holds its item key, and of a part record its label.
const VEHICLE_ITEM: &str = "_0x73B59518";

/// The groups of the item database (catalog_sp.zmt) the export takes, as the game reads them at runtime.
const GROUPS: [(u32, &str); 3] = [(0xE68A_4A98, "weapon"), (0xC228_6F01, "clothing"), (0xB9B4_0A57, "kit")];

/// `rest` inside the top archive `top` of `game` (`packs`, `data`): `top.rpf`, else the PS5 build's `top_concat.rpf`.
pub(crate) fn open_top(ctx: &Ctx, game: &Path, top: &str, rest: &str) -> Result<(vicerpf_core::rpf::Archive, Option<vicerpf_core::rpf::Entry>)> {
    ctx.open(&format!("{}/{top}.rpf/{rest}", game.display())).or_else(|first| ctx.open(&format!("{}/{top}_concat.rpf/{rest}", game.display())).map_err(|_| first))
}

/// The `idb_*` text tables of 1.0.2.1, found by their names' hashes so no name list is needed.
const IDB: [&str; 22] = ["ammo", "bundle", "clothing", "commodity", "consumable", "container", "core_item", "cosmetic", "currency", "document", "fee", "narration", "phone_mod", "shop_menu", "tool", "valuable", "vehicle", "vehicle_weaponspec", "vehiclemod", "weapon", "weapon_decoration", "weapon_mod"];

/// `idb_<table>` for the entry name hash of a table of IDB.
pub(crate) fn idb_name(hash: u64) -> Option<String> {
    IDB.iter().map(|t| format!("idb_{t}")).find(|n| vicerpf_core::hash::name64(n) == hash)
}

/// The vehicle folders of vehicle_metadata.rpf, so they are found with no name list (src/catalog_vehicles.txt).
const VEHICLES: &str = include_str!("catalog_vehicles.txt");

/// The `idb_*` text tables of american_final.rpf (data.rpf, or the PS5 build's data_concat.rpf) as (table, key -> text):
/// those of IDB and any other the name list names.
fn idbs(ctx: &Ctx, game: &Path) -> Result<Vec<(String, HashMap<u32, String>)>> {
    let (lang, _) = open_top(ctx, game, "data", "data/lang/american_final.rpf")?;
    let ext = ctx.exe.platform.ext("ldbmt");
    let known: HashMap<u64, &str> = IDB.iter().map(|t| (vicerpf_core::hash::name64(&format!("idb_{t}")), *t)).collect();
    let mut out = Vec::new();
    for e in &lang.entries {
        let n = ctx.name(e);
        let Some(table) = n.strip_prefix("idb_").and_then(|t| t.strip_suffix(&ext)).or_else(|| known.get(&e.name).copied()) else { continue };
        let list = crate::texttable::entries(&lang.read(&ctx.exe, e)?)?.with_context(|| format!("idb_{table} is not a text table"))?;
        out.push((table.to_string(), list.into_iter().collect()));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// The vehicles of vehicle_metadata.rpf (`meta`): each folder with a vehicleinfo and that entry, sorted by name, the
/// folder named by the name list or by VEHICLES.
pub(crate) fn vehicle_folders<'a>(ctx: &Ctx, meta: &'a vicerpf_core::rpf::Archive) -> Vec<(String, &'a vicerpf_core::rpf::Entry)> {
    let info = format!("/vehicleinfo{}", ctx.exe.platform.ext("mt"));
    let built_in: HashMap<u64, &str> = VEHICLES.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(|v| (vicerpf_core::hash::name64(&format!("{v}/vehicleinfo")), v)).collect();
    let mut vs: Vec<(String, &vicerpf_core::rpf::Entry)> = meta
        .entries
        .iter()
        .filter_map(|e| ctx.name(e).strip_suffix(&info).map(str::to_string).or_else(|| built_in.get(&e.name).map(|v| v.to_string())).map(|f| (f, e)))
        .collect();
    vs.sort_by(|a, b| a.0.cmp(&b.0));
    vs.dedup_by(|b, a| a.0 == b.0);
    vs
}

/// The (key, group) of each item of the item database's XML: a `<kEY hex="1">` of 8 hex digits (the key's bytes, low
/// first) with a `<Group hex="1">` after it in the same item.
fn catalog_items(xml: &str) -> Vec<(u32, u32)> {
    let le = |h: &str| u32::from_str_radix(h, 16).ok().map(u32::swap_bytes);
    let (key_tag, group_tag) = ("<kEY hex=\"1\">", "<Group hex=\"1\">");
    let mut out = Vec::new();
    for (i, _) in xml.match_indices(group_tag) {
        let Some(k) = xml[..i].rfind(key_tag) else { continue };
        // the key belongs to this item when no other item starts between them
        if xml[k..i].contains("<Item") {
            continue;
        }
        let (key, group) = (xml.get(k + key_tag.len()..k + key_tag.len() + 8), xml.get(i + group_tag.len()..i + group_tag.len() + 8));
        if let (Some(key), Some(group)) = (key.and_then(le), group.and_then(le)) {
            out.push((key, group));
        }
    }
    out
}

/// The part records of a vehicle part catalogue's XML (items of type 0x0CAEF606): (part id, slot, label), the label 0
/// where the record gives none.
fn part_records(xml: &str) -> Vec<(u32, u32, u32)> {
    // a value is `0x` and 8 hex digits, or the name the hash has when the dictionary knows it (`windows`)
    let first = |chunk: &str, tag: &str| -> Option<u32> {
        let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
        let i = chunk.find(&open)? + open.len();
        let v = &chunk[i..i + chunk[i..].find(&close)?];
        match v.strip_prefix("0x") {
            Some(h) => u32::from_str_radix(h, 16).ok(),
            None => Some(joaat(v)),
        }
    };
    let mut chunks = xml.split("<Item type=\"_0x0CAEF606\">");
    chunks.next();
    chunks
        .filter_map(|c| {
            let c = &c[..c.find("<Item type=").unwrap_or(c.len())];
            Some((first(c, "name")?, first(c, "slot")?, first(c, VEHICLE_ITEM).unwrap_or(0)))
        })
        .collect()
}

/// Every hex value (`0x` and 8 digits) of `xml` that is a value, not part of a member's name (`_0x51019114`).
fn hex_values(xml: &str) -> impl Iterator<Item = u32> + '_ {
    let b = xml.as_bytes();
    xml.match_indices("0x").filter_map(move |(i, _)| {
        let h = b.get(i + 2..i + 10)?;
        let ok = (i == 0 || b[i - 1] != b'_') && h.iter().all(u8::is_ascii_hexdigit) && !b.get(i + 10).is_some_and(u8::is_ascii_hexdigit);
        ok.then(|| u32::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok()).flatten()
    })
}

/// The steps of a vehicle metadata file's XML: each part record (0x0CAEF606) whose `_0x61E1E572` names a record of
/// type 0x9A172293 in the same file, with that record's numbers as (member, value), the member in lower case hex
/// (`3d37e0df`) or by its name (`width`).
fn step_records(xml: &str) -> Vec<(u32, Vec<(String, f64)>)> {
    let hex = |v: &str| v.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok());
    let mut steps = Vec::new();
    let mut records: HashMap<u32, Vec<(String, f64)>> = HashMap::new();
    for c in xml.split("<Item type=\"").skip(1) {
        let c = &c[..c.find("<Item type=").unwrap_or(c.len())];
        let Some(name) = c.find("<name>").and_then(|i| c[i + 6..].split('<').next()).and_then(hex) else { continue };
        if c.starts_with("_0x0CAEF606\"") {
            if let Some(r) = c.find("<_0x61E1E572 n=\"1\">").and_then(|i| c[i..].split("<Item>").nth(1)).and_then(|t| t.split('<').next()).and_then(hex) {
                steps.push((name, r));
            }
        } else if c.starts_with("_0x9A172293\"") {
            // `<member>number</member>`, one a line; a member with attributes (`hex="1"`) is bytes, not a number
            let v = c.lines().filter_map(|l| {
                let l = l.trim().strip_prefix('<')?;
                let (tag, rest) = l.split_once('>')?;
                let n: f64 = rest.split('<').next()?.parse().ok()?;
                (tag != "name" && !tag.contains(' ')).then(|| (tag.strip_prefix("_0x").map_or(tag.to_string(), str::to_ascii_lowercase), n))
            });
            records.insert(name, v.collect());
        }
    }
    steps.into_iter().filter_map(|(id, r)| Some((id, records.get(&r)?.clone()))).collect()
}

/// Every entry of the kinds `catalog export` writes (KINDS), from the files the game reads them from at runtime:
/// - weapon, clothing and kit: the items of those groups of the item database (`catalog_sp.zmt` of story000.rpf),
///   keyed by their item key, which is also their text's label, named from the `idb_*` tables where one has it;
/// - vehicle: each folder of vehicle_metadata.rpf with a vehicleinfo, keyed by the name64 of its name, labelled with
///   the item key its metadata holds;
/// - ped: each kit file of character_kits_streamed.rpf (the game's ped models), keyed by the name64 of its name;
/// - part and paint: the records of vehicle_metadata.rpf's common_vehicle and lights_and_vehicleinfo (the part
///   catalogue, 4709429e5ea758d5 at runtime), keyed by their part id, with their slot and label (also from data.rpf's
///   common_vehicle, which labels more of them); a paint is a part of a slot paint1_premix to paint5_premix;
/// - shopitem: idb_shop_menu.
pub fn export_items(ctx: &Ctx, exe: &Path, game: &Path) -> Result<Vec<Item>> {
    let hex8 = |h: u32| format!("{h:08x}");
    let item = |kind, key: String, id: String, label: String, name: String| Item { kind, key, id, label, name, slot: String::new(), models: Vec::new(), values: Vec::new() };
    let tables = idbs(ctx, game)?;
    let text = |h: u32| tables.iter().find_map(|(_, m)| m.get(&h).cloned()).unwrap_or_default();
    let mut out = Vec::new();
    let names = crate::convert::joaat_names(exe)?;
    let lookup = |h: u32| names.get(&h).cloned();
    let dict = crate::psin::Dict(&lookup);
    // weapons, clothing and kits: the item database, by group
    let path = format!("{}/pack/story000/story000.rpf/data/itemdatabase/catalog_sp.rpf/catalog_sp{}", game.display(), ctx.exe.platform.ext("mt"));
    let (a, e) = ctx.open(&path)?;
    let xml = crate::convert::psin_xml(&a.read(&ctx.exe, &e.with_context(|| format!("{path} is not an entry"))?)?, &dict).context("catalog_sp")?;
    let mut items = catalog_items(&xml);
    items.sort();
    items.dedup();
    for (g, kind) in GROUPS {
        out.extend(items.iter().filter(|i| i.1 == g).map(|&(k, _)| item(kind, hex8(k), String::new(), hex8(k), text(k))));
    }
    // vehicles: a folder of vehicle_metadata.rpf with a vehicleinfo each, labelled with the item key it holds
    let vehicles: HashMap<u32, String> = tables.iter().find(|t| t.0 == "vehicle").map(|t| t.1.clone()).unwrap_or_default();
    let (meta, _) = open_top(ctx, game, "packs", "packs/base/data/vehicles/vehicle_metadata.rpf")?;
    let mt = ctx.exe.platform.ext("mt");
    let xml_of = |a: &vicerpf_core::rpf::Archive, e: &vicerpf_core::rpf::Entry, what: &str| -> String {
        // a file that does not read is kept, without what it would give
        a.read(&ctx.exe, e).and_then(|d| crate::pso::to_xml(&d, e.virt, &dict)).map(Option::unwrap_or_default).unwrap_or_else(|err| {
            eprintln!("warning: {what}: {err:#}");
            String::new()
        })
    };
    // the models naming each hex value, for a part's `models`
    let mut named: HashMap<u32, Vec<String>> = HashMap::new();
    let folders = vehicle_folders(ctx, &meta);
    for (folder, e) in &folders {
        let (folder, xml) = (folder.clone(), xml_of(&meta, e, folder));
        for h in hex_values(&xml) {
            let v = named.entry(h).or_default();
            if v.last() != Some(&folder) {
                v.push(folder.clone());
            }
        }
        let key = values(&xml, VEHICLE_ITEM).into_iter().find(|h| vehicles.contains_key(h));
        let (label, name) = key.map_or((String::new(), String::new()), |h| (hex8(h), vehicles[&h].clone()));
        out.push(item("vehicle", format!("{:016x}", vicerpf_core::hash::name64(&folder)), folder, label, name));
    }
    // peds: the kit files, the game's ped models
    let (kits, _) = open_top(ctx, game, "packs", "packs/base/data/character_kits_streamed.rpf")?;
    let kit = ctx.exe.platform.ext("kit");
    // keyed by the entry's own name64, which is the model's, so a kit the name list does not name keeps its key
    let mut peds: Vec<(u64, String)> = kits.entries.iter().filter(|e| ctx.name(e).ends_with(&kit)).map(|e| {
        let n = ctx.name(e);
        let stem = n.strip_suffix(&kit).unwrap_or(&n);
        let named = !(stem.len() == 16 && stem.bytes().all(|b| b.is_ascii_hexdigit()));
        (e.name, if named { stem.to_string() } else { String::new() })
    }).collect();
    peds.sort();
    out.extend(peds.into_iter().map(|(h, p)| item("ped", format!("{h:016x}"), p, String::new(), String::new())));
    // parts and paints: the part catalogue
    let mut parts: std::collections::BTreeMap<u32, (u32, u32)> = std::collections::BTreeMap::new();
    for f in ["common_vehicle", "lights_and_vehicleinfo"] {
        // by its name's hash, so no name list is needed
        let e = meta.entries.iter().find(|e| e.name == vicerpf_core::hash::name64(f)).with_context(|| format!("vehicle_metadata.rpf has no {f}{mt}"))?;
        for (id, slot, label) in part_records(&xml_of(&meta, e, f)) {
            let p = parts.entry(id).or_insert((slot, label));
            if p.1 == 0 {
                p.1 = label;
            }
        }
    }
    if let Ok((d, Some(e))) = open_top(ctx, game, "data", &format!("data/vehicles/common_vehicle{mt}")) {
        for (id, _, label) in part_records(&xml_of(&d, &e, "data/vehicles/common_vehicle")) {
            if let Some(p) = parts.get_mut(&id).filter(|p| p.1 == 0) {
                p.1 = label;
            }
        }
    }
    // the step presets (wheel sizes, rim sizes, widths ...) of every other file of vehicle_metadata.rpf; a step keeps
    // the members that differ between the steps of its slot, which are its sizes
    let mut steps: HashMap<u32, Vec<(String, f64)>> = HashMap::new();
    for e in meta.entries.iter().filter(|e| !folders.iter().any(|f| std::ptr::eq(f.1, *e))) {
        if let Ok(Some(xml)) = meta.read(&ctx.exe, e).and_then(|d| crate::pso::to_xml(&d, e.virt, &dict)) {
            steps.extend(step_records(&xml));
        }
    }
    let mut by_slot: HashMap<u32, Vec<u32>> = HashMap::new();
    for id in steps.keys() {
        if let Some(p) = parts.get(id) {
            by_slot.entry(p.0).or_default().push(*id);
        }
    }
    for ids in by_slot.values() {
        let first = steps[&ids[0]].clone();
        let differ: Vec<String> = first.iter().filter(|(m, v)| ids.iter().any(|i| steps[i].iter().find(|s| &s.0 == m).map(|s| s.1) != Some(*v))).map(|(m, _)| m.clone()).collect();
        for i in ids {
            steps.get_mut(i).unwrap().retain(|m| differ.contains(&m.0));
        }
    }
    let paints: Vec<u32> = (1..=5).map(|i| joaat(&format!("paint{i}_premix"))).collect();
    for (id, (slot, label)) in parts {
        let kind = if paints.contains(&slot) { "paint" } else { "part" };
        let (label, name) = if label == 0 { (String::new(), String::new()) } else { (hex8(label), text(label)) };
        let (models, values) = (named.get(&id).cloned().unwrap_or_default(), if by_slot.contains_key(&slot) { steps.remove(&id).unwrap_or_default() } else { Vec::new() });
        out.push(Item { slot: hex8(slot), models, values, ..item(kind, hex8(id), String::new(), label, name) });
    }
    // shop items: idb_shop_menu
    if let Some((_, m)) = tables.iter().find(|t| t.0 == "shop_menu") {
        let mut v: Vec<(&u32, &String)> = m.iter().collect();
        v.sort();
        out.extend(v.into_iter().map(|(&h, t)| item("shopitem", hex8(h), String::new(), hex8(h), t.clone())));
    }
    Ok(out)
}

/// A CSV field: in quotes, with its quotes doubled, when it holds a comma, a quote or a line break.
fn csv_field(s: &str) -> String {
    if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
}

/// `vicerpf catalog export <game> --out DIR`: `<kind>.json` (a list of objects) and `<kind>.csv` for each kind, then
/// the counts.
pub fn export(ctx: &Ctx, exe: &Path, game: &Path, dir: &Path) -> Result<()> {
    let items = export_items(ctx, exe, game)?;
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    let mut counts = Vec::new();
    for kind in KINDS {
        let list: Vec<&Item> = items.iter().filter(|i| i.kind == kind).collect();
        let slots = matches!(kind, "part" | "paint");
        let json: Vec<serde_json::Value> = list
            .iter()
            .map(|i| {
                let mut j = serde_json::json!({ "kind": i.kind, "key": i.key, "id": i.id, "label": i.label, "name": i.name });
                if slots {
                    j["slot"] = i.slot.clone().into();
                    j["models"] = i.models.clone().into();
                    if !i.values.is_empty() {
                        j["values"] = i.values.iter().map(|(m, v)| (m.clone(), serde_json::json!(v))).collect::<serde_json::Map<_, _>>().into();
                    }
                }
                j
            })
            .collect();
        std::fs::write(dir.join(format!("{kind}.json")), serde_json::to_string_pretty(&json)? + "\n")?;
        let head = if slots { "kind,key,id,label,name,slot,models,values\n" } else { "kind,key,id,label,name\n" };
        // a part's models and values are each one field, `banshee;deviant` and `3d37e0df=0.7`
        let extra = |i: &Item| {
            let values: Vec<String> = i.values.iter().map(|(m, v)| format!("{m}={v}")).collect();
            format!(",{},{},{}", i.slot, i.models.join(";"), values.join(";"))
        };
        let csv: String = std::iter::once(head.to_string())
            .chain(list.iter().map(|i| format!("{},{},{},{},{}{}\n", i.kind, i.key, csv_field(&i.id), i.label, csv_field(&i.name), if slots { extra(i) } else { String::new() })))
            .collect();
        std::fs::write(dir.join(format!("{kind}.csv")), csv)?;
        counts.push(format!("{kind} {}", list.len()));
    }
    println!("{} entries into {}: {}", items.len(), dir.display(), counts.join(", "));
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_level_archive_gives_its_folder_and_name() {
        use super::level_place;
        let k = "/levels/americas/props/";
        assert_eq!(level_place("levels.rpf/levels/americas/props/furniture/am_ornaments.rpf", k), Some(("furniture".into(), "am_ornaments".into())));
        assert_eq!(level_place("levels.rpf/levels/americas/props/furniture/am_furniture_dining_metadata.rpf", k), None);
        assert_eq!(level_place("levels.rpf/levels/americas/props/furniture/a.rpf/b.rpf", k), None);
        assert_eq!(level_place("levels.rpf/levels/americas/vehicles/car.rpf", k), None);
    }

    #[test]
    fn the_item_database_gives_each_items_key_and_group() {
        let xml = r#"<Item type="_0x0C33237D"><kEY hex="1">4d05560000000000</kEY></Item>
            <Item type="_0x00000101"><_0x063FA3F2 type="_0x78A842AD"><kEY hex="1">d92db401</kEY>
            <_0x7A5C560D hex="1">244352e4</_0x7A5C560D><Group hex="1">984a8ae6</Group></_0x063FA3F2></Item>
            <Item type="_0x00000101"><kEY hex="1">aea10800</kEY><Item type="_0x1"/><Group hex="1">016f28c2</Group></Item>"#;
        // the second group's key is another item's, so it is not taken
        assert_eq!(super::catalog_items(xml), [(0x01B4_2DD9, 0xE68A_4A98)]);
    }

    #[test]
    fn a_part_record_gives_its_id_slot_and_label() {
        let xml = r#"<Item type="_0x77F2B89E"><name>0x1E1E7A56</name></Item>
            <Item type="_0x0CAEF606"><name>0x00022AE1</name><slot>0x45080836</slot><_0x73B59518>0x17B2EB72</_0x73B59518>
              <elements n="1"><Item>0x1E1E7A56</Item></elements></Item>
            <Item type="_0x0CAEF606"><name>0xB8F23806</name><slot>windows</slot><elements n="0" /></Item>"#;
        assert_eq!(super::part_records(xml), [(0x0002_2AE1, 0x4508_0836, 0x17B2_EB72), (0xB8F2_3806, super::joaat("windows"), 0)]);
    }

    #[test]
    fn a_steps_sizes_and_the_values_naming_parts_are_read() {
        let xml = r#"<_0xD25FFB01 type="_0xD25FFB01" block="6">
    <Item type="_0x0CAEF606">
      <name>0x3459B82D</name>
      <slot>0x39D5E253</slot>
      <_0x61E1E572 n="1">
        <Item>0xD53BADDE</Item>
      </_0x61E1E572>
    </Item>
    <Item type="_0x9A172293">
      <name>0xD53BADDE</name>
      <_0xBA434B0E hex="1">00000000</_0xBA434B0E>
      <_0x3D37E0DF>0.7</_0x3D37E0DF>
      <width>-0.18</width>
      <_0x0341FF8F>false</_0x0341FF8F>
    </Item>
    <Item type="_0x0CAEF606"><name>0x1C038781</name><slot>0x39D5E253</slot><elements n="0" /></Item>"#;
        assert_eq!(super::step_records(xml), [(0x3459_B82D, vec![("3d37e0df".to_string(), 0.7), ("width".to_string(), -0.18)])]);
        let found: Vec<u32> = super::hex_values(xml).collect();
        assert_eq!(found, [0x3459_B82D, 0x39D5_E253, 0xD53B_ADDE, 0xD53B_ADDE, 0x1C03_8781, 0x39D5_E253]);
    }

    /// The tables and vehicles vicerpf knows by itself are found by their hashes.
    #[test]
    fn known_tables_and_vehicles_are_found_by_hash() {
        use vicerpf_core::hash::name64;
        assert_eq!(super::idb_name(name64("idb_weapon")).as_deref(), Some("idb_weapon"));
        assert_eq!(super::idb_name(name64("global")), None);
        let vehicles: Vec<&str> = super::VEHICLES.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
        assert_eq!(vehicles.len(), 327);
        assert!(vehicles.contains(&"banshee") && vehicles.contains(&"deviant"));
    }

    #[test]
    fn a_csv_field_is_quoted_when_it_must_be() {
        assert_eq!(super::csv_field("'72 Deviant"), "'72 Deviant");
        assert_eq!(super::csv_field("Shirt, Blue"), "\"Shirt, Blue\"");
        assert_eq!(super::csv_field("12\" Rims"), "\"12\"\" Rims\"");
    }

    #[test]
    fn a_ped_kind_comes_from_its_name() {
        use super::ped_kind;
        assert_eq!([ped_kind("crm_deer_agh_f_00.zft"), ped_kind("crb_owl_barnamerican_m_00.zft"), ped_kind("ambient_femalebody.zft"), ped_kind("cra_toad_cane_m_00.zft")], ["mammal", "bird", "human body", "amphibian"]);
    }

    use super::*;

    /// A weaponinfo's label and base model are read from their fields, the shortest model name the base.
    #[test]
    fn a_weapon_gets_its_label_and_base_model() {
        let xml = "<Item><_0xBA466B50>0x00000001</_0xBA466B50><_0x873EF899>0x00000002</_0x873EF899><_0x873EF899>0x00000003</_0x873EF899></Item>";
        let labels = HashMap::from([(1, "Duke 1922".to_string())]);
        let models = HashMap::from([(2, "w_pi_duke_01_mag_01".to_string()), (3, "w_pi_duke_01".to_string())]);
        let w = weapon("weapon_pistol_service", xml, &labels, &models);
        assert_eq!((w.label.as_deref(), w.model.as_deref()), (Some("Duke 1922"), Some("w_pi_duke_01")));
        assert!(weapon("weapon_drowning", "<Item/>", &labels, &models).label.is_none());
    }
}
