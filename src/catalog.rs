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
