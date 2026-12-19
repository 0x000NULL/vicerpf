//! `vicerpf diff <old> <new> --things`: what two builds hold, compared, instead of their entries. Each thing has a
//! kind, a key (lower-case hex: 8 digits for a joaat, 16 for a name64 or a native's id), an id and a name:
//!
//! - `vehicle`: a folder of packs.rpf's `packs/base/data/vehicles/vehicle_metadata.rpf`, keyed by the name64 of its
//!   name (the model name spawning takes).
//! - `weapon`, `clothing` and `item`: the entries of the `idb_*` text tables of data.rpf's
//!   `data/lang/american_final.rpf`, keyed by the item key the table gives (a weapon's is the joaat of its
//!   WEAPONSPEC_ name), named by its text; `item` also says the table (`vehicle`, `shop_menu` ...).
//! - `label`: every text of american_final.rpf's tables, keyed by its label's joaat; its text changing is a change.
//! - `native`: each native handler the executable has (`natives::scan`), keyed by its id, named from VICERPF_NATIVES
//!   (ViceHook's native table) where set. Handlers move between builds, so only added and removed ones count.
//!
//! Xbox against PS5 compares two platforms: each side reads its own extensions and executable, and the PS5 build's
//! packs_concat.rpf and data_concat.rpf for packs.rpf and data.rpf. Vehicles and the item tables are found by their
//! names, so the name list (`names build`) is needed; without it a warning says how many vehicles are left out.

use crate::Ctx;
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub kind: &'static str,
    pub key: String,
    pub id: String,
    pub name: String,
    /// The handler's offset in the executable's image, for a native.
    pub at: Option<u32>,
}

fn thing(kind: &'static str, key: String, id: impl Into<String>, name: impl Into<String>) -> Thing {
    Thing { kind, key, id: id.into(), name: name.into(), at: None }
}

/// Everything the build at `game` holds (its executable at `exe`), keyed by (kind, key, id).
pub fn things(ctx: &Ctx, exe: &Path, game: &Path) -> Result<BTreeMap<(&'static str, String, String), Thing>> {
    let pf = ctx.exe.platform;
    let mut out = Vec::new();
    let (veh, _) = crate::catalog::open_top(ctx, game, "packs", "packs/base/data/vehicles/vehicle_metadata.rpf")?;
    let shown: Vec<String> = veh.entries.iter().map(|e| ctx.name(e)).collect();
    let mut folders: Vec<String> = shown.iter().filter_map(|n| n.split_once('/').map(|(f, _)| f.to_string())).collect();
    folders.sort();
    folders.dedup();
    let unnamed = shown.len() - shown.iter().filter(|n| n.contains('/')).count();
    if unnamed > 0 {
        eprintln!("warning: {}: {unnamed} of vehicle_metadata.rpf's {} entries have no name, so their vehicles are left out: `vicerpf names build <game>` makes the name list", game.display(), shown.len());
    }
    for f in folders {
        out.push(thing("vehicle", format!("{:016x}", vicerpf_core::hash::name64(&f)), f, ""));
    }
    let (lang, _) = crate::catalog::open_top(ctx, game, "data", "data/lang/american_final.rpf")?;
    let ext = pf.ext("ldbmt");
    for e in &lang.entries {
        let n = ctx.name(e);
        // a table with no name in the list is still compared, by its hash
        let Some(table) = n.strip_suffix(&ext).or_else(|| (n.len() == 16 && n.bytes().all(|b| b.is_ascii_hexdigit())).then_some(n.as_str())) else { continue };
        let Some(list) = crate::texttable::entries(&lang.read(&ctx.exe, e)?)? else { continue };
        for (h, text) in list {
            let key = format!("{h:08x}");
            out.push(thing("label", key.clone(), table, text.clone()));
            match table.strip_prefix("idb_") {
                Some("weapon") => out.push(thing("weapon", key, "", text)),
                Some("clothing") => out.push(thing("clothing", key, "", text)),
                Some(t) => out.push(thing("item", key, t, text)),
                None => {}
            }
        }
    }
    let names = match std::env::var_os("VICERPF_NATIVES") {
        Some(p) => crate::natives::names(&std::fs::read(&p).with_context(|| format!("reading VICERPF_NATIVES ({})", Path::new(&p).display()))?)?,
        None => Default::default(),
    };
    let (_, img) = vicerpf_core::exe::image(exe)?;
    for (id, off) in crate::natives::scan(&img) {
        out.push(Thing { at: Some(off), ..thing("native", format!("{id:016x}"), names.get(&id).cloned().unwrap_or_default(), "") });
    }
    Ok(out.into_iter().map(|t| ((t.kind, t.key.clone(), t.id.clone()), t)).collect())
}

/// What changed from `old` to `new`: ("added" | "removed" | "changed", the old thing for a change, the thing).
pub fn compare(old: &BTreeMap<(&'static str, String, String), Thing>, new: &BTreeMap<(&'static str, String, String), Thing>) -> Vec<(&'static str, Option<Thing>, Thing)> {
    let mut d = Vec::new();
    for (k, o) in old {
        match new.get(k) {
            None => d.push(("removed", None, o.clone())),
            // a native's handler moves with every build; a text that differs is a change
            Some(n) if n.name != o.name => d.push(("changed", Some(o.clone()), n.clone())),
            Some(_) => {}
        }
    }
    d.extend(new.iter().filter(|(k, _)| !old.contains_key(*k)).map(|(_, n)| ("added", None, n.clone())));
    d.sort_by(|a, b| (a.2.kind, a.0, &a.2.key).cmp(&(b.2.kind, b.0, &b.2.key)));
    d
}

/// `diff --things`: a line a change (JSON lines with --json), then the counts by kind.
pub fn run(old_ctx: &Ctx, old_exe: &Path, old: &Path, new_ctx: &Ctx, new_exe: &Path, new: &Path) -> Result<()> {
    let (mut a, mut b) = (things(old_ctx, old_exe, old)?, things(new_ctx, new_exe, new)?);
    // an executable with no native found has a handler shape the scan does not know: its natives are not compared
    let has = |m: &BTreeMap<(&'static str, String, String), Thing>| m.keys().any(|k| k.0 == "native");
    let (ha, hb) = (has(&a), has(&b));
    for (h, exe) in [(ha, old_exe), (hb, new_exe)] {
        if !h && (ha || hb) {
            eprintln!("warning: no native handler found in {}: natives are not compared", exe.display());
        }
    }
    if !ha || !hb {
        a.retain(|k, _| k.0 != "native");
        b.retain(|k, _| k.0 != "native");
    }
    let d = compare(&a, &b);
    let out = &mut std::io::stdout().lock();
    let mut counts: BTreeMap<&str, [usize; 3]> = BTreeMap::new();
    for (change, was, t) in &d {
        counts.entry(t.kind).or_default()[match *change { "added" => 0, "removed" => 1, _ => 2 }] += 1;
        if old_ctx.json {
            let mut j = serde_json::json!({ "change": change, "kind": t.kind, "key": t.key, "id": t.id, "name": t.name });
            if let Some(w) = was {
                j["old_name"] = w.name.clone().into();
            }
            writeln!(out, "{j}")?;
        } else {
            let sign = match *change { "added" => '+', "removed" => '-', _ => '~' };
            let was = was.as_ref().map_or(String::new(), |w| format!("  (was: {})", w.name));
            writeln!(out, "{sign} {} {} {} {}{was}", t.kind, t.key, t.id, t.name)?;
        }
    }
    let held = |m: &BTreeMap<(&'static str, String, String), Thing>, k: &str| m.keys().filter(|x| x.0 == k).count();
    let kinds = ["vehicle", "weapon", "clothing", "item", "label", "native"];
    if old_ctx.json {
        let s: BTreeMap<&str, serde_json::Value> = kinds.iter().map(|k| {
            let c = counts.get(k).copied().unwrap_or_default();
            (*k, serde_json::json!({ "old": held(&a, k), "new": held(&b, k), "added": c[0], "removed": c[1], "changed": c[2] }))
        }).collect();
        writeln!(out, "{}", serde_json::json!({ "things": s }))?;
    } else {
        for k in kinds {
            let c = counts.get(k).copied().unwrap_or_default();
            writeln!(out, "{k}: {} -> {}, {} added, {} removed, {} changed", held(&a, k), held(&b, k), c[0], c[1], c[2])?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn things_added_removed_and_relabelled_are_listed() {
        let map = |v: Vec<Thing>| v.into_iter().map(|t| ((t.kind, t.key.clone(), t.id.clone()), t)).collect::<BTreeMap<_, _>>();
        let old = map(vec![
            thing("vehicle", "00000000000000aa".into(), "banshee", ""),
            thing("label", "63701876".into(), "idb_weapon", "Duke 1922"),
            Thing { at: Some(0x10), ..thing("native", "45d148872feffa2d".into(), "", "") },
        ]);
        let new = map(vec![
            thing("vehicle", "00000000000000bb".into(), "buffalo", ""),
            thing("label", "63701876".into(), "idb_weapon", "Duke 1922 Pistol"),
            // the same native at another address is not a change
            Thing { at: Some(0x20), ..thing("native", "45d148872feffa2d".into(), "", "") },
        ]);
        let d: Vec<(&str, &str, String)> = compare(&old, &new).into_iter().map(|(c, _, t)| (c, t.kind, t.id)).collect();
        assert_eq!(d, [("changed", "label", "idb_weapon".to_string()), ("added", "vehicle", "buffalo".into()), ("removed", "vehicle", "banshee".into())]);
        assert_eq!(compare(&old, &new)[0].1.as_ref().unwrap().name, "Duke 1922");
    }
}
