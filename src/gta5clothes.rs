//! A single piece of clothing of a GTA V mod (a top, trousers or shoes) in the place of a stock garment of GTA VI
//! (`vicerpf gta5 clothes`). A garment's own shaders name no picture of their own, the game puts its colours together. So
//! the files are not made from the garment's: they are made from the one piece a whole converted ped goes in (`newped`),
//! whose shader names one picture, and get the garment's names.

use crate::catalog;
use crate::model::{self, Bone, R};
use crate::newped::{FLAT_MASK, FLAT_NORMAL, LEVELS, SKELETONS};
use crate::ydd::{self, Part, Ped};
use crate::{carwrite, pedmod, pedpicture, ydr, Ctx};
use anyhow::{bail, ensure, Context, Result};
use serde_json::json;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use vicerpf_core::hash::{joaat, name64};

/// The piece the files are made from, with three files: the clothes of `cs_ricardo_diaz`, one mesh for a whole body.
const FROM: &str = "cs_ricky_diaz_legacypedcs_mr1_000_fullbody_ws00_full";
/// The parameter of a shader with the picture of the colours, DiffuseTex.
const DIFFUSE: u32 = 0xC8E8_C282;
/// What the players and the catalogue wear, by model: the kits of everything, and the kits of Lucia and of Jason, which have
/// copies of some of the same records. A change goes in every one of them, because either copy can be the one that is drawn.
const KITS: [&str; 3] = [
    "packs/base/data/character_kits_streamed.zmt",
    "packs/base/data/character_kits_streamed.rpf/player_story000_00.zkit",
    "packs/base/data/character_kits_streamed.rpf/player_story000_01.zkit",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Top,
    Trousers,
    Shoes,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Top => "a top",
            Kind::Trousers => "trousers",
            Kind::Shoes => "shoes",
        }
    }
}

/// The garments a piece replaces when none is named, for Jason and for Lucia: ones that few other peds wear.
const USUAL: [(Kind, [&str; 2]); 3] = [
    (Kind::Top, ["player_story000_01_tshirtsports_mr1_001_regular_cc_un_short", "player_story000_00_tshirtsports_fr1_000_regular_cc_un_short"]),
    (Kind::Trousers, ["player_story000_01_pantswork_mr1_000_regular_mw_long", "player_story000_00_pantsjeans_fr1_001_slim_hw_long"]),
    (Kind::Shoes, ["player_story000_01_bootschelsea_mr1_000_mid_fh", "player_story000_00_bootsankle_fr1_000_mid_mh"]),
];

/// What the garments of a kind are called.
const WORDS: [(Kind, &[&str]); 3] = [
    (Kind::Top, &["tshirt", "tanktop", "shirt", "sweatshirt", "hoodie", "jacket", "basetops"]),
    (Kind::Trousers, &["pants", "shorts", "basebottoms"]),
    (Kind::Shoes, &["shoes", "boots"]),
];

/// The kind of a stock garment, and whether it is a woman's. The body it is made for comes after its word: `mr1` for a man
/// like Jason, `fr1` for a woman like Lucia. The other bodies are children's, old people's and large people's.
fn garment(name: &str) -> Result<(Kind, bool)> {
    let words: Vec<&str> = name.split('_').collect();
    let at = words.windows(2).position(|w| matches!(w[1], "mr1" | "fr1")).with_context(|| format!("{name} is not made for the body of Jason or Lucia: take a garment with _mr1_ or _fr1_ in its name"))?;
    let kind = WORDS.iter().find(|k| k.1.iter().any(|w| words[at].starts_with(w)));
    Ok((kind.with_context(|| format!("{name} is not a top, trousers or shoes"))?.0, words[at + 1] == "fr1"))
}

/// The name of a garment without what tells its models and files apart, from any of their names.
fn set_of(name: &str) -> &str {
    let name = name.strip_suffix(".zdd").unwrap_or(name);
    let name = name.strip_suffix("+hi").or(name.strip_suffix("+lo")).unwrap_or(name);
    if let Some(set) = name.strip_suffix("_full") {
        return set;
    }
    match name.rsplit_once('_') {
        Some((set, n)) if n.len() == 2 && n.bytes().all(|b| b.is_ascii_digit()) => set.strip_suffix("_cull").or(set.strip_suffix("_alt")).unwrap_or(name),
        _ => name,
    }
}

/// The names the models of the garment `set` can have: the whole one, and those with less of it for under a jacket or in
/// trousers.
fn models_of(set: &str) -> Vec<String> {
    let mut out = vec![format!("{set}_full")];
    out.extend(["cull", "alt"].iter().flat_map(|w| (0..20).map(move |n| format!("{set}_{w}_{n:02}"))));
    out
}

/// What a `.ydd` is, when it is one piece this can do.
fn kind_of(ped: &Ped, file: &str) -> Result<Kind> {
    const NOT: &str = "only a top (jbib or uppr), trousers (lowr) and shoes (feet) are done";
    let words: BTreeSet<&str> = ped.parts.iter().filter_map(|p| Some(ydd::COMPONENTS[p.component?.0])).collect();
    ensure!(words.len() < 2, "{file} has the parts of a whole ped: use `gta5 addon-ped` for the ped, or name one piece of it with --piece, it has {}", clothes_in(ped));
    let what = match words.first().copied() {
        Some("jbib" | "uppr") => return Ok(Kind::Top),
        Some("lowr") => return Ok(Kind::Trousers),
        Some("feet") => return Ok(Kind::Shoes),
        Some("hair") => "hair",
        Some("head" | "teef") => "a head or what is worn on it",
        Some("berd") => "a mask or a beard",
        Some("hand") => "a bag or gloves",
        Some(_) => "an extra, such as a vest or a decal",
        None if file.starts_with("p_") => "a hat, glasses or another prop",
        None => bail!("{file} has no part with the name of a piece of clothing: {NOT}"),
    };
    bail!("{file} is {what}: {NOT}")
}

/// The parts of a ped with something in them. An empty one of GTA V has up to 2 triangles.
fn filled(ped: &Ped) -> impl Iterator<Item = &Part> {
    let nothing = if ped.parts.iter().any(|p| ydd::triangles(p) > 2) { 2 } else { 0 };
    ped.parts.iter().filter(move |p| ydd::triangles(p) > nothing)
}

/// The tops, trousers and shoes of a ped, for a sentence.
fn clothes_in(ped: &Ped) -> String {
    let of = |what: &str, words: &[&str]| {
        let names: Vec<&str> = filled(ped).filter(|p| p.component.is_some_and(|c| words.contains(&ydd::COMPONENTS[c.0]))).map(|p| p.name.as_str()).collect();
        (!names.is_empty()).then(|| format!("{what} ({})", names.join(", ")))
    };
    let all: Vec<String> = [of("tops", &["jbib", "uppr"]), of("trousers", &["lowr"]), of("shoes", &["feet"])].into_iter().flatten().collect();
    if all.is_empty() { "no top, trousers or shoes".into() } else { all.join(", ") }
}

/// The piece in the file `file`, its kind and what to call it: the whole file, or its part `piece`.
fn read(file: &str, ydds: &[(String, Vec<u8>)], yft: Option<&[u8]>, piece: Option<&str>) -> Result<(Ped, Kind, String)> {
    let mut ped = ydd::pieces(ydds, yft)?;
    let mut name = file.to_string();
    if let Some(piece) = piece {
        name = filled(&ped).find(|p| p.name.eq_ignore_ascii_case(piece)).with_context(|| format!("{file} has no piece {piece} to wear, it has {}", clothes_in(&ped)))?.name.clone();
        ped.parts.retain(|p| p.name == name);
    }
    let kind = kind_of(&ped, &name)?;
    Ok((ped, kind, name))
}

/// The file name of `path`, without the ped a streamed mod puts before a `^`: `mp_m_freemode_01^jbib_000_u.ydd`.
fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    name.rsplit('^').next().unwrap_or_default().to_string()
}

/// What to say when the name of the file `ydd` has the ped it is for (`mp_f_freemode_01^jbib_000_u.ydd`), and that one has
/// the other body than the garment.
fn other_body(ydd: &Path, woman: bool) -> Option<String> {
    let name = ydd.file_name()?.to_string_lossy().to_ascii_lowercase();
    let ped = name.rsplit_once('^')?.0;
    let hers = ped.starts_with("mp_f_");
    if hers == woman || !(hers || ped.starts_with("mp_m_")) {
        return None;
    }
    let (its, body, into) = if hers { ("woman", "man", "lucia") } else { ("man", "woman", "jason") };
    Some(format!("the fit: {name} is made for a {its}, and the garment is for a {body}: use --into {into}"))
}

/// The texture files beside `ydd` for its `parts`, by what they are called without the ped before the `^`.
fn beside(ydd: &Path, parts: &[&Part]) -> Result<Vec<PathBuf>> {
    let own = ydd.with_extension("ytd");
    if own.exists() {
        return Ok(vec![own]);
    }
    let dir = ydd.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    // of the ped before the `^`, when there is one: a folder can have the pieces of two
    let ped = |p: &Path| p.file_name().and_then(|n| n.to_string_lossy().to_ascii_lowercase().rsplit_once('^').map(|n| n.0.to_string()));
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).with_context(|| dir.display().to_string())?.filter_map(|e| Some(e.ok()?.path())).filter(|p| pedmod::stem(&p.to_string_lossy(), ".ytd").is_some() && ped(p) == ped(ydd)).collect();
    all.sort();
    let names: Vec<String> = all.iter().map(|p| file_name(p)).collect();
    let used = ydd::textures_of(parts, &names);
    Ok(all.into_iter().zip(&names).filter(|(_, n)| used.contains(n)).map(|(p, _)| p).collect())
}

/// The file `d` of the piece `old` as one of the model `new`, painted with the picture `picture`. A name that is longer
/// goes at the end of the first block.
fn renamed(d: &[u8], virt: usize, old: &str, new: &str, picture: u64) -> Result<(Vec<u8>, usize)> {
    let r = R { d, virt };
    let maps = model::maps(d, virt)?;
    let [from] = maps.iter().filter(|m| m.1.contains(&DIFFUSE)).map(|m| m.0).collect::<Vec<_>>()[..] else { bail!("{old} has not one picture of its colours") };
    let all = |what: &[u8], step: usize| (0..virt.saturating_sub(what.len())).step_by(step).filter(|&i| d[i..].starts_with(what)).collect::<Vec<_>>();
    let [painted] = all(&from.to_le_bytes(), 4)[..] else { bail!("{old} does not name its picture once") };
    let [text] = all(format!("{old}.#dr\0").as_bytes(), 1)[..] else { bail!("{old} does not have its name once") };
    let [pointer] = all(&(0x5000_0000 + text as u64).to_le_bytes(), 8)[..] else { bail!("{old} does not point at its name once") };
    let hash = r.v(0x20).context("it has no list of names")?;
    ensure!(r.u32(hash)? == joaat(old), "the piece is not {old}");
    let mut first = d[..virt].to_vec();
    first.resize(virt.next_multiple_of(16), 0);
    let at = first.len();
    first.extend(format!("{new}.#dr\0").bytes());
    first.resize(first.len().next_multiple_of(16), 0);
    first[pointer..pointer + 8].copy_from_slice(&(0x5000_0000 + at as u64).to_le_bytes());
    first[painted..painted + 8].copy_from_slice(&picture.to_le_bytes());
    first[hash..hash + 4].copy_from_slice(&joaat(new).to_le_bytes());
    let virt_now = first.len();
    first.extend(&d[virt..]);
    let read = model::locate(&first, virt_now)?;
    ensure!(read.len() == 1, "it does not read back");
    Ok((first, virt_now))
}

/// A name64 as a kit writes it: its bytes from the lowest.
fn swapped(h: u64) -> String {
    format!("{:016x}", h.swap_bytes())
}

/// Where the picture `ab` goes in a mod folder: the store of the peds' textures by the low 2 bits of its name64.
fn picture(ab: &str) -> String {
    format!("data/ttdb/peds/ttdb_peds_{}_3.ttpf/{ab}.png", name64(ab) & 3)
}

/// The change to the kits: every record of the `models` that the kits `xml` have draws the picture `ab`, with no bumps and
/// no shine of the stock garment.
fn kits_patch(xml: &str, models: &[String], ab: u64) -> Option<serde_json::Value> {
    let there = models.iter().map(|m| swapped(name64(m))).filter(|m| xml.contains(&format!("<_0x41ACF8EB hex=\"1\">{m}</_0x41ACF8EB>")));
    let patches: Vec<_> = there.flat_map(|m| [("_0xEAD733FC", ab), ("_0xD689B17F", FLAT_NORMAL), ("_0x9D1000D8", FLAT_MASK)].map(|(field, to)| json!({ "xpath": format!("//_0xE7CB9E1B[_0x41ACF8EB='{m}']/{field}"), "set": swapped(to) }))).collect();
    (!patches.is_empty()).then(|| json!({ "patches": patches }))
}

/// The files of KITS with their XML.
fn kits(ctx: &Ctx, game: &Path) -> Result<Vec<(&'static str, String)>> {
    let read = |file: &'static str| -> Result<(&'static str, String)> {
        let (archive, entry) = catalog::open_top(ctx, game, "packs", file)?;
        let entry = entry.context("the kits are an archive")?;
        let xml = crate::pso::to_xml(&archive.read(&ctx.exe, &entry)?, entry.virt, &crate::psin::Dict(&|_| None))?.context("the kits are not PSO data")?;
        Ok((file, xml))
    };
    KITS.into_iter().map(|file| read(file).with_context(|| file)).collect()
}

/// `kits_patch` for each of the `kits` (a file and its XML) with a record of the `models`, by the file of the patch.
fn kits_patches(kits: &[(&str, String)], models: &[String], ab: u64) -> Vec<(String, serde_json::Value)> {
    kits.iter().filter_map(|(file, xml)| Some((format!("{file}.patch.json"), kits_patch(xml, models, ab)?))).collect()
}

/// What `gta5 clothes` is asked for.
pub struct Clothes<'a> {
    pub ydd: &'a Path,
    pub game: &'a Path,
    /// `jason`, `lucia` or the name of a garment.
    pub into: &'a str,
    pub yft: Option<&'a Path>,
    pub ytd: Option<&'a Path>,
    /// The part to take when the `.ydd` is a whole ped.
    pub piece: Option<&'a str>,
    pub out: &'a Path,
}

/// `vicerpf gta5 clothes`: writes the piece as a mod folder.
pub fn print(ctx: &Ctx, a: &Clothes) -> Result<()> {
    let load = |p: &Path| std::fs::read(p).with_context(|| p.display().to_string());
    crate::mcp::out_allowed(a.game, a.out)?;
    ensure!(!a.out.exists(), "{} is there already: give another folder", a.out.display());
    let near = a.ydd.with_extension("yft");
    let yft = a.yft.map(Path::to_path_buf).or_else(|| near.exists().then_some(near)).map(|p| load(&p)).transpose()?;
    let file = file_name(a.ydd);
    let ydds = [(file.clone(), load(a.ydd)?)];
    let (ped, kind, name) = read(&file, &ydds, yft.as_deref(), a.piece)?;

    let set = match (a.into.to_ascii_lowercase().as_str(), USUAL.iter().find(|u| u.0 == kind).map(|u| u.1)) {
        ("jason", Some([jason, _])) => jason.to_string(),
        ("lucia", Some([_, lucia])) => lucia.to_string(),
        (name, _) => set_of(name).to_string(),
    };
    let (its, woman) = garment(&set)?;
    ensure!(its == kind, "{name} is {}, and {set} is {}: name a garment of the same kind", kind.name(), its.name());
    let whole = format!("{set}_full");
    let path = catalog::metaped_paths(ctx, a.game, &[name64(&whole)]).ok().and_then(|p| p.into_iter().next()).with_context(|| format!("the game has no garment {set}"))?;
    let folder = path.rsplit_once('/').context("no folder")?.0;
    let inside = folder.strip_prefix(&format!("{}/", a.game.display())).context("the garment is not in the game folder")?;
    let top = inside.split('/').next().context("no archive")?;
    let (models, _) = ctx.open(folder)?;
    let end = ctx.exe.platform.ext("dd");

    let (parts, left) = ydd::pick(&ped, &[], &[])?;
    let ytds = match a.ytd {
        Some(y) => vec![y.to_path_buf()],
        None => beside(a.ydd, &parts)?,
    };
    ensure!(!ytds.is_empty() || parts.iter().any(|p| !p.inside.names.is_empty()), "no .ytd with the textures of {file} is beside it: give it with --ytd");
    let bytes: Vec<Vec<u8>> = ytds.iter().map(|p| load(p)).collect::<Result<_>>()?;
    let (geometries, image, mut wrong) = ydd::one_picture(&parts, &bytes, &ydds)?;
    let skeleton = format!("{SKELETONS}/ambient_{}body{}", if woman { "female" } else { "male" }, ctx.exe.platform.ext("ft"));
    let (archive, entry) = catalog::open_top(ctx, a.game, "packs", &skeleton)?;
    let entry = entry.context("the skeleton is an archive")?;
    let to: Vec<Bone> = ydd::theirs(&carwrite::to_sized(&archive.read(&ctx.exe, &entry)?, entry.virt as usize)).with_context(|| skeleton.clone())?;
    let (mesh, textures) = ydd::worn(&ped, &parts, Some(&geometries), &to)?;
    let (mesh, rougher) = ydd::fitted(mesh);
    wrong.extend(ydd::no_yft(yft.as_deref()));
    wrong.extend(other_body(a.ydd, woman));
    if parts.iter().any(|p| p.name.starts_with("uppr")) {
        wrong.push("maybe the arms: an uppr has skin of its own, and that comes on top of the skin the ped has".into());
    }

    // the three files with the shape, before they have a name
    let ab = format!("{set}_c0_000_ab");
    let from = catalog::metaped_paths(ctx, a.game, &[name64(FROM)])?.pop().context("no piece to make it from")?;
    let (pieces, _) = ctx.open(from.rsplit_once('/').context("no folder")?.0)?;
    let mut done = Vec::new();
    for (level, meshes) in LEVELS.iter().zip(ydd::by_distance(mesh)) {
        let e = pieces.entries.iter().find(|e| e.name == name64(&format!("{FROM}{level}"))).with_context(|| format!("the game has no {FROM}{level}"))?;
        let piece = carwrite::to_sized(&pieces.read(&ctx.exe, e)?, e.virt as usize);
        done.push((level, ydd::fill(&piece, &meshes).with_context(|| file.clone())?));
    }
    let names = models_of(&set);
    let (mut files, mut written) = (Vec::new(), Vec::new());
    for name in &names {
        for (level, d) in &done {
            let Some(e) = models.entries.iter().find(|e| e.name == name64(&format!("{name}{level}"))) else { continue };
            let (virt, blocks) = ydd::blocks_of(&d.file)?;
            let (blocks, virt) = renamed(&blocks, virt, FROM, name, name64(&ab)).with_context(|| name.clone())?;
            files.push((a.out.join(inside).join(format!("{name}{level}{end}")), carwrite::to_sized(&blocks, virt)));
            if level.is_empty() {
                written.push((name.clone(), e.clone()));
            }
        }
    }
    let (_, first) = written.first().filter(|w| w.0 == whole).with_context(|| format!("the game has no model {whole}"))?;
    let stock = model::drawables(&models.read(&ctx.exe, first)?, first.virt as usize)?;
    let (was_low, was_high) = carwrite::bounds(stock.iter().flat_map(|d| &d.geometries).flat_map(|g| &g.positions).map(|p| p.map(f64::from)));

    let patches = kits_patches(&kits(ctx, a.game)?, &names, name64(&ab));
    ensure!(!patches.is_empty(), "no kit of the players has {set}: name another garment");
    for (file, patch) in patches {
        files.push((a.out.join(format!("{top}/{file}")), serde_json::to_vec_pretty(&patch)?));
    }
    files.push((a.out.join(picture(&ab)), pedpicture::png(&image)?));
    ydr::write_new(&files.iter().map(|(p, b)| (p.as_path(), b.clone())).collect::<Vec<_>>())?;

    let near = &done[1].1;
    let size = |low: [f64; 3], high: [f64; 3]| [0, 1, 2].map(|i| ((high[i] - low[i]) * 1000.0).round() / 10.0);
    let (new, was) = (size(near.low, near.high), size(was_low, was_high));
    if ctx.json {
        println!("{}", serde_json::to_string_pretty(&json!({
            "out": crate::shown(a.out), "into": set, "models": written.iter().map(|w| &w.0).collect::<Vec<_>>(), "files": files.len(),
            "parts": parts.iter().map(|p| &p.name).collect::<Vec<_>>(), "vertices": near.vertices, "triangles": near.triangles, "bones": near.bones,
            "size_cm": new, "stock_size_cm": was, "low": near.low, "high": near.high,
            "textures": textures.iter().map(|t| &t.1).collect::<Vec<_>>(), "texture_files": ytds.iter().map(|p| crate::shown(p)).collect::<Vec<_>>(),
            "will_look_wrong": wrong, "rougher": rougher, "left_out": left.iter().map(|(n, w)| json!({ "name": n, "why": w })).collect::<Vec<_>>(),
        }))?);
        return Ok(());
    }
    println!("{name} in the place of {set}, written in {}", a.out.display());
    println!("  {} vertices, {} triangles, {} bones", near.vertices, near.triangles, near.bones);
    println!("  {} x {} x {} cm, the stock garment is {} x {} x {} cm", new[0], new[1], new[2], was[0], was[1], was[2]);
    wrong.iter().for_each(|l| println!("will look wrong: {l}"));
    rougher.iter().for_each(|l| println!("{l}"));
    ydd::left_out(&left).iter().for_each(|l| println!("{l}"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::carwrite::{model_list, Place, Vertex};
    use crate::pedwrite::{self, Mesh};
    use rayon::prelude::*;
    use std::collections::BTreeMap;

    const OLD: &str = "one_piece_mr1_000_full";
    const NEW: &str = "player_story000_01_tshirtsports_mr1_001_regular_cc_un_short_full";
    const PAINT: u64 = 0x1122_3344_5566_7788;

    /// The part of `pedwrite` with the name `OLD` and a shader that draws the picture `PAINT`.
    fn template() -> (Vec<u8>, usize) {
        let part = crate::pedwrite::tests::part();
        let (mut d, rest) = (part[..crate::pedwrite::tests::VIRT].to_vec(), &part[crate::pedwrite::tests::VIRT..]);
        let drawable = model::locate(&part, d.len()).unwrap()[0].0;
        fn add(d: &mut Vec<u8>, b: &[u8]) -> usize {
            let at = d.len();
            d.extend(b);
            d.resize(d.len().next_multiple_of(16), 0);
            at
        }
        fn point(d: &mut [u8], at: usize, to: usize) {
            d[at..at + 8].copy_from_slice(&(0x5000_0000 + to as u64).to_le_bytes());
        }
        let hash = add(&mut d, &joaat(OLD).to_le_bytes());
        point(&mut d, 0x20, hash);
        let text = add(&mut d, format!("{OLD}.#dr\0").as_bytes());
        let name = add(&mut d, &[0; 16]);
        point(&mut d, name, text);
        let mut named = vec![0; 16];
        named[8..].copy_from_slice(&PAINT.to_le_bytes());
        let named = add(&mut d, &named);
        let [texture, list, params, shader, shaders, group] = [0x40, 16, 16, 0x40, 16, 0x20].map(|n| add(&mut d, &vec![0; n]));
        point(&mut d, texture + 0x30, named);
        point(&mut d, list, texture);
        d[params + 1] = 1;
        d[params + 8..params + 12].copy_from_slice(&DIFFUSE.to_le_bytes());
        point(&mut d, shader + 0x10, list);
        point(&mut d, shader + 0x20, params);
        point(&mut d, shaders, shader);
        point(&mut d, group + 0x10, shaders);
        d[group + 0x18] = 1;
        point(&mut d, drawable + 0x10, group);
        let virt = d.len();
        d.extend(rest);
        (d, virt)
    }

    /// A made-up top goes on the bones of the other game and into a piece, and the file has its triangles, bones, weights
    /// and texture coordinates, the garment's name and the garment's picture.
    #[test]
    fn a_top_is_written_with_the_name_and_the_picture_of_the_garment() {
        let ydd = ydd::tests::file(&["jbib_000_u*"]);
        let ped = ydd::pieces(&[("jbib_000_u.ydd".into(), ydd)], None).unwrap();
        assert_eq!(kind_of(&ped, "jbib_000_u.ydd").unwrap(), Kind::Top);
        let (parts, _) = ydd::pick(&ped, &[], &[]).unwrap();
        let to = crate::pedfit::tests::bones(&crate::pedfit::tests::person(true, 1.0, 0.3, 0.0));
        let (mesh, _) = ydd::worn(&ped, &parts, None, &to).unwrap();
        assert_eq!((mesh.shape.triangles.len(), mesh.shape.vertices.len()), (1, 3));
        assert!(mesh.bones.iter().all(|b| b.len() == 2), "{:?}", mesh.bones);
        let (d, virt) = template();
        for meshes in ydd::by_distance(mesh.clone()) {
            let done = ydd::fill(&carwrite::to_sized(&d, virt), &meshes).unwrap();
            let (v, blocks) = ydd::blocks_of(&done.file).unwrap();
            let (blocks, v) = renamed(&blocks, v, OLD, NEW, name64("own_ab")).unwrap();
            let read = own_meshes(&blocks, v).unwrap();
            same(&meshes[0], &read[0].1).unwrap();
            assert_eq!(model::maps(&blocks, v).unwrap(), [(name64("own_ab"), vec![DIFFUSE])]);
            let r = R { d: &blocks, virt: v };
            assert_eq!(r.u32(r.v(0x20).unwrap()).unwrap(), joaat(NEW));
            // the old name's pointer is the only one that leads to the new name
            let text = format!("{NEW}.#dr\0");
            assert!((0..v - 8).step_by(8).any(|i| r.v(i).is_some_and(|t| blocks[t..].starts_with(text.as_bytes()))));
        }
        let other = renamed(&d, virt, "another_full", NEW, 1).unwrap_err().to_string();
        assert_eq!(other, "another_full does not have its name once");
    }

    #[test]
    fn what_is_not_one_top_trousers_or_shoes_is_refused() {
        let of = |names: &[&str], file: &str| {
            let ped = ydd::pieces(&[(file.into(), ydd::tests::file(names))], None).unwrap();
            kind_of(&ped, file).map_err(|e| e.to_string())
        };
        assert_eq!(of(&["lowr_001_r*"], "lowr_001_r.ydd"), Ok(Kind::Trousers));
        assert_eq!(of(&["feet_001_u*"], "feet_001_u.ydd"), Ok(Kind::Shoes));
        assert_eq!(of(&["uppr_001_r*"], "uppr_001_r.ydd"), Ok(Kind::Top));
        for (name, what) in [("hair_001_u", "is hair"), ("head_001_r", "is a head"), ("berd_001_u", "is a mask"), ("hand_001_u", "is a bag"), ("accs_001_u", "is an extra"), ("p_head_001", "is a hat, glasses")] {
            let why = of(&[&format!("{name}*")], &format!("{name}.ydd")).unwrap_err();
            assert!(why.contains(what) && !why.contains('\n'), "{why}");
        }
        assert!(of(&["head_000_r*", "uppr_000_r*", "lowr_000_r*"], "man.ydd").unwrap_err().contains("whole ped: "));
    }

    #[test]
    fn one_piece_is_taken_out_of_a_whole_ped() {
        let all = ["head_000_r*", "uppr_000_r*", "lowr_000_r*", "lowr_001_u*", "hair_000_u*", "jbib_003_u*"];
        let ydds = [("man.ydd".to_string(), ydd::tests::file(&all))];
        let of = |piece| read("man.ydd", &ydds, None, piece);
        let list = "it has tops (uppr_000_r, jbib_003_u), trousers (lowr_000_r, lowr_001_u)";
        for (piece, why) in [(None, "man.ydd has the parts of a whole ped"), (Some("jbib_004_u"), "man.ydd has no piece jbib_004_u to wear")] {
            let e = of(piece).err().unwrap().to_string();
            assert!(e.starts_with(why) && e.ends_with(list), "{e}");
        }
        assert!(of(Some("hair_000_u")).err().unwrap().to_string().starts_with("hair_000_u is hair"));
        for (piece, kind, its) in [("JBIB_003_u", Kind::Top, "jbib_003_u"), ("lowr_001_u", Kind::Trousers, "lowr_001_u")] {
            let (ped, is, name) = of(Some(piece)).unwrap();
            assert_eq!((is, name.as_str()), (kind, its));
            // only its shape and its textures are used after this
            let (parts, left) = ydd::pick(&ped, &[], &[]).unwrap();
            assert_eq!((parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), left.len()), (vec![its], 0));
        }
        let hat = ydd::pieces(&[("man.ydd".into(), ydd::tests::file(&["head_000_r*", "hair_000_u*"]))], None).unwrap();
        assert_eq!(clothes_in(&hat), "no top, trousers or shoes");
    }

    #[test]
    fn a_garment_is_known_by_its_name() {
        for (kind, both) in USUAL {
            assert_eq!(both.map(|g| garment(g).unwrap()), [(kind, false), (kind, true)]);
        }
        assert!(garment("player_story000_01_hatcap_mr1_000").unwrap_err().to_string().contains("not a top, trousers or shoes"));
        assert!(garment("a_shirtcasual_mk1_000").unwrap_err().to_string().contains("body of Jason or Lucia"));
        for name in ["a_mr1_000_x_full", "a_mr1_000_x_cull_01", "a_mr1_000_x_alt_00", "a_mr1_000_x", "a_mr1_000_x_full+hi.zdd"] {
            assert_eq!(set_of(name), "a_mr1_000_x");
        }
        assert_eq!(file_name(Path::new("x/mp_m_freemode_01_x^jbib_000_u.YDD")), "jbib_000_u.ydd");
    }

    #[test]
    fn a_piece_for_the_other_body_is_told() {
        let of = |file: &str, woman| other_body(Path::new(file), woman);
        assert!(of("x/mp_f_freemode_01_x^jbib_000_u.ydd", false).unwrap().contains("--into lucia"));
        assert!(of("x/MP_M_freemode_01^lowr_000_r.ydd", true).unwrap().contains("--into jason"));
        assert_eq!(of("mp_f_freemode_01^jbib_000_u.ydd", true), None);
        assert_eq!(of("mp_m_freemode_01^jbib_000_u.ydd", false), None);
        // the name does not say it
        for file in ["mp_f_freemode_01/jbib_000_u.ydd", "shop^jbib_000_u.ydd", "jbib_000_u.ydd"] {
            assert_eq!((of(file, false), of(file, true)), (None, None));
        }
    }

    #[test]
    fn the_kits_draw_the_picture_of_the_piece() {
        let record = |m: &str| format!("<_0xE7CB9E1B><_0x41ACF8EB hex=\"1\">{}</_0x41ACF8EB></_0xE7CB9E1B>", swapped(name64(m)));
        let patch = kits_patch(&record("a_full"), &["a_full".into(), "a_cull_00".into()], 0x0102_0304_0506_0708).unwrap();
        let all = patch["patches"].as_array().unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[0]["xpath"], format!("//_0xE7CB9E1B[_0x41ACF8EB='{}']/_0xEAD733FC", swapped(name64("a_full"))));
        assert_eq!(all[0]["set"], "0807060504030201");
        assert!(kits_patch(&record("b_full"), &["a_full".into()], 1).is_none());
    }

    #[test]
    fn every_kit_file_with_the_garment_is_changed() {
        let xml = |m: &str| format!("<_0xE7CB9E1B><_0x41ACF8EB hex=\"1\">{}</_0x41ACF8EB></_0xE7CB9E1B>", swapped(name64(m)));
        let files = |has: [&str; 3]| {
            let kits: Vec<_> = KITS.into_iter().zip(has.map(xml)).collect();
            kits_patches(&kits, &["a_full".into(), "a_cull_00".into()], 1).into_iter().map(|p| p.0).collect::<Vec<_>>()
        };
        let kits = "packs/base/data/character_kits_streamed";
        let (all, lucia, jason) = (format!("{kits}.zmt.patch.json"), format!("{kits}.rpf/player_story000_00.zkit.patch.json"), format!("{kits}.rpf/player_story000_01.zkit.patch.json"));
        assert_eq!(files(["a_full", "a_cull_00", "b_full"]), [all.clone(), lucia]);
        assert_eq!(files(["a_full", "b_full", "a_full"]), [all.clone(), jason.clone()]);
        assert_eq!(files(["a_full", "b_full", "b_full"]), [all]);
        assert_eq!(files(["b_full", "b_full", "a_full"]), [jason]);
        assert!(files(["b_full"; 3]).is_empty());
    }

    /// With VICERPF_GAME_DIR: the kit files are read, and the garments --into takes without a name are in those they should be.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn stock_kits_have_the_usual_garments() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let kits = kits(&ctx, &dir).unwrap();
        for set in USUAL.iter().flat_map(|u| u.1) {
            let records = kits.iter().map(|(_, xml)| models_of(set).iter().map(|m| xml.matches(&swapped(name64(m))).count()).sum::<usize>()).collect::<Vec<_>>();
            println!("{set} {records:?}");
            assert!(records[0] > 0, "{set}");
            assert_eq!(kits_patches(&kits, &models_of(set), 1).len(), records.iter().filter(|r| **r > 0).count(), "{set}");
        }
    }

    #[test]
    fn the_picture_goes_in_a_store_of_the_game() {
        for (set, store) in [("player_story000_00_bootsankle_fr1_000_mid_mh", 0), ("player_story000_00_pantsjeans_fr1_001_slim_hw_long", 2), ("player_story000_01_bootschelsea_mr1_000_mid_fh", 3)] {
            let ab = format!("{set}_c0_000_ab");
            assert_eq!(picture(&ab), format!("data/ttdb/peds/ttdb_peds_{store}_3.ttpf/{ab}.png"));
        }
    }

    /// The meshes a part has, on every level, with the bones by the joaat of their names.
    fn own_meshes(d: &[u8], virt: usize) -> Result<Vec<(Place, Mesh)>> {
        let r = R { d, virt };
        let found = model::locate(d, virt)?;
        ensure!(found.len() == 1, "{} drawables", found.len());
        let mut out = Vec::new();
        for level in 0..4 {
            for (model, m) in model_list(&r, found[0].0, level)?.unwrap_or_default().into_iter().enumerate() {
                let bones = r.v(m + 0x28).context("no list of bones")?;
                let list = r.v(m + 8).context("model without geometries")?;
                for geometry in 0..r.u16(m + 0x36)? as usize {
                    let read = model::geometry(&r, r.v(list + 8 * geometry).context("geometry pointer")?, 0)?;
                    let mut mesh = Mesh::default();
                    for v in 0..read.positions.len() {
                        let uv = read.uvs.as_ref().map(|u| u[v].map(f64::from));
                        mesh.shape.vertices.push(Vertex { position: read.positions[v].map(f64::from), normal: read.normals.get(v).context("no normals")?.map(f64::from), tangent: [1.0, 0.0, 0.0, 1.0], uv: [uv, None, None, None], colours: [None; 2], like: None, bone: None });
                        let of = read.joints.get(v).context("no bones")?.iter().zip(read.weights[v]).filter(|w| w.1 != 0);
                        mesh.bones.push(of.map(|(&j, w)| Ok((r.u32(bones + 4 * j as usize)?, f64::from(w)))).collect::<Result<_>>()?);
                    }
                    mesh.shape.triangles = read.indices.chunks(3).map(|t| [t[0], t[1], t[2]]).collect();
                    out.push((Place { level, model, geometry }, mesh));
                }
            }
        }
        Ok(out)
    }

    /// The share of each bone in a vertex: a stock vertex can name a bone twice.
    fn shares(b: &[(u32, f64)]) -> BTreeMap<u32, f64> {
        let total: f64 = b.iter().map(|w| w.1).sum();
        b.iter().fold(BTreeMap::new(), |mut all, w| {
            *all.entry(w.0).or_default() += w.1 / total;
            all
        })
    }

    /// Whether two meshes have the same triangles, points, directions, texture coordinates and bones.
    fn same(a: &Mesh, b: &Mesh) -> Result<()> {
        ensure!(a.shape.vertices.len() == b.shape.vertices.len(), "the vertices differ");
        let corners = |m: &Mesh| {
            let mut all = m.shape.triangles.clone();
            all.iter_mut().for_each(|t| t.sort_unstable());
            all.sort_unstable();
            all
        };
        ensure!(corners(a) == corners(b), "the triangles differ");
        for (i, (v, w)) in a.shape.vertices.iter().zip(&b.shape.vertices).enumerate() {
            ensure!((0..3).all(|k| (v.position[k] - w.position[k]).abs() < 1e-4), "vertex {i} moved");
            ensure!((0..3).all(|k| (v.normal[k] - w.normal[k]).abs() < 0.02), "the normal of a vertex turned");
            let uvs = v.uv[0].unwrap_or_default().into_iter().zip(w.uv[0].unwrap_or_default());
            ensure!(uvs.into_iter().all(|(a, b)| (a - b).abs() < 1e-3), "a texture coordinate moved");
            let (old, new) = (shares(&a.bones[i]), shares(&b.bones[i]));
            ensure!(old.keys().chain(new.keys()).all(|k| (old.get(k).unwrap_or(&0.0) - new.get(k).unwrap_or(&0.0)).abs() < 0.005), "the weights of a vertex changed");
        }
        Ok(())
    }

    /// With VICERPF_GAME_DIR: every garment of the kinds this takes is read, written with its own meshes and read back.
    /// VICERPF_CLOTHES_TSV is a file for a line about each.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn stock_garments_keep_their_meshes() {
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        ctx.names = vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap();
        let (ctx, ext) = (&ctx, ctx.exe.platform.ext("dd"));
        let mut lines = Vec::new();
        for group in ["t", "p", "s", "player", "h", "j", "b"] {
            let (a, _) = crate::catalog::open_top(ctx, &dir, "packs", &format!("packs/base/models/metapeds_{group}.rpf")).unwrap();
            let all: Vec<_> = a.entries.iter().map(|e| (e, ctx.name(e))).filter(|e| e.1.ends_with(&ext)).collect();
            let entries = all.len();
            let all: Vec<_> = all.into_iter().filter(|e| garment(&e.1).is_ok()).collect();
            let read: Vec<(String, String)> = all.par_iter().map(|(e, name)| {
                let (d, virt) = (a.read(&ctx.exe, e).unwrap(), e.virt as usize);
                let about = (|| -> Result<String> {
                    let r = R { d: &d, virt };
                    let found = model::locate(&d, virt)?;
                    let o = found.first().context("no drawable")?.0;
                    let ds = model::drawables(&d, virt)?;
                    let own = r.v(o + 0x18).map_or(0, |s| model::skeleton(&r, s).map_or(0, |b| b.len()));
                    let shaders: Vec<String> = model::shader_names(&d, virt)?.first().map(|s| s.iter().map(|h| format!("{h:08x}")).collect()).unwrap_or_default();
                    let (lo, hi) = carwrite::bounds(ds[0].geometries.iter().flat_map(|g| g.positions.iter().map(|p| p.map(f64::from))));
                    let triangles: usize = ds[0].geometries.iter().map(|g| g.indices.len() / 3).sum();
                    let used: BTreeSet<u32> = ds[0].geometries.iter().flat_map(|g| g.joints.iter().zip(&g.weights).flat_map(|(j, w)| j.iter().zip(w).filter(|w| *w.1 != 0).map(|j| *j.0 as u32))).collect();
                    let hung = used.iter().filter(|j| ds[0].bones.get(**j as usize).is_some_and(|b| b.on != 0)).count();
                    let diffuse: Vec<String> = ds[0].diffuse.iter().map(|t| t.map_or("-".into(), |t| format!("{t:016x}"))).collect();
                    Ok(format!("{}\t{}\t{own}\t{}\t{hung}\t{}\t{}\t{triangles}\t{lo:.3?}\t{hi:.3?}", found.len(), ds[0].geometries.len(), used.len(), shaders.join(","), diffuse.join(",")))
                })().unwrap_or_else(|e| format!("unread: {e:#}"));
                let result = (|| {
                    let meshes = own_meshes(&d, virt)?;
                    let (out, new) = pedwrite::write(&d, virt, &meshes)?;
                    let again = own_meshes(&out, new).context("read back")?;
                    ensure!(meshes.len() == again.len(), "the geometries differ");
                    meshes.iter().zip(&again).try_for_each(|(a, b)| same(&a.1, &b.1))
                })();
                let result: String = result.map_or_else(|e| format!("{e:#}"), |_| "same".into());
                // one that has more in it than a mesh is refused in a sentence: the files here are made from another piece
                let refused = ["the pointer at ", " leads to a part of the physical block that is neither vertices nor meshlets"];
                let result = if result.starts_with(refused[0]) && result.ends_with(refused[1]) { "refused, it has more than vertices and meshlets".into() } else { result };
                (format!("{group}\t{name}\t{about}\t{result}"), result)
            }).collect();
            let mut sums = BTreeMap::<&str, usize>::new();
            read.iter().for_each(|r| *sums.entry(&r.1).or_default() += 1);
            println!("metapeds_{group}: {} read, {} skipped (other clothes or another body), {sums:#?}", read.len(), entries - read.len());
            assert!(sums.keys().all(|k| *k == "same" || k.starts_with("refused, ")), "metapeds_{group}: {sums:#?}");
            lines.extend(read.into_iter().map(|r| r.0));
        }
        if let Some(out) = std::env::var_os("VICERPF_CLOTHES_TSV") {
            std::fs::write(out, lines.join("\n")).unwrap();
        }
        assert!(!lines.is_empty());
    }
}
