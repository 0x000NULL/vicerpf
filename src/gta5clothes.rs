//! A single piece of clothing of a GTA V mod (a top, trousers or shoes) in the place of a stock garment of GTA VI
//! (`vicerpf gta5 clothes`). A garment's own shaders name no picture of their own, the game puts its colours together. So
//! the files are not made from the garment's: they are made from the one piece a whole converted ped goes in (`newped`),
//! whose shader names one picture, and get the garment's names.

use crate::catalog;
use crate::model::{self, Bone, R};
use crate::newped::{FLAT_MASK, FLAT_NORMAL, LEVELS, SKELETONS};
use crate::ydd::{self, Part, Ped};
use crate::{carwrite, gta5skin, pedmod, pedpicture, ydr, Ctx};
use anyhow::{bail, ensure, Context, Result};
use serde_json::json;
use rayon::prelude::*;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use vicerpf_core::hash::{joaat, name64};
use vicerpf_core::rpf::{Archive, Entry};

/// The piece the files are made from, with three files: the clothes of `cs_ricardo_diaz`, one mesh for a whole body.
const FROM: &str = "cs_ricky_diaz_legacypedcs_mr1_000_fullbody_ws00_full";
/// The parameter of a shader with the picture of the colours, DiffuseTex.
const DIFFUSE: u32 = 0xC8E8_C282;
/// The kits: what a ped wears, with the pictures of each model. The `.zmt` has those of the players and the catalogue.
const KITS: &str = "packs/base/data/character_kits_streamed.zmt";
/// More kits, a file for each: of Lucia and of Jason, with copies of some of the same records, and of the people on the
/// street. A change goes in every one of them, because either copy can be the one that is drawn.
const STREAMED: &str = "packs/base/data/character_kits_streamed.rpf";
/// The skin of a man like Jason and of a woman like Lucia: the torso with the arms, and the legs with the feet.
const SKIN: [[&str; 2]; 2] = [["hand_mr1_000_nude_cull", "feet_mr1_000_nude_cull"], ["hand_fr1_000_nude_cull", "feet_fr1_000_nude_cull"]];
/// The textures of a model in a kit that say which skin it hides, by their role: the one of tops and trousers, and a rougher
/// one that shoes have by itself.
const MASKS: [&str; 2] = ["0x1A271DE4", "0x1D543995"];
/// The names in STREAMED of the kits of Lucia and of Jason.
const PLAYERS: [&str; 2] = ["player_story000_00", "player_story000_01"];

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

/// The garments a piece replaces when none is named, for Jason and for Lucia: ones that few other peds wear and that have
/// a mask for the skin under them. No boots or shoes that only Lucia has come with one.
const USUAL: [(Kind, [&str; 2]); 3] = [
    (Kind::Top, ["player_story000_01_tshirtsports_mr1_001_regular_cc_un_short", "player_story000_00_tshirtsports_fr1_001_regular_oc_un_short"]),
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
    let known = || WORDS.iter().flat_map(|k| k.1).copied().collect::<Vec<_>>().join(", ");
    Ok((kind.with_context(|| format!("{name} is not one of the garments this replaces: {}", known()))?.0, words[at + 1] == "fr1"))
}

/// The name of a model without what tells its files apart.
fn model_name(name: &str) -> String {
    let name = name.to_ascii_lowercase();
    let name = name.strip_suffix(".zdd").unwrap_or(&name);
    name.strip_suffix("+hi").or(name.strip_suffix("+lo")).unwrap_or(name).to_string()
}

/// The garment a model is of: the longest start of its name that has a whole model, `_full`, among `there`.
fn owner<'a>(model: &'a str, there: &HashSet<u64>) -> Option<&'a str> {
    std::iter::successors(Some(model), |s| s.rsplit_once('_').map(|s| s.0)).find(|s| there.contains(&name64(&format!("{s}_full"))))
}

/// The models of a garment.
#[derive(Debug, Default, PartialEq)]
struct Models {
    /// The whole one first, then those with less of it, such as for under a jacket, in trousers or with a holster.
    names: Vec<String>,
    /// Those with armour over it.
    armour: Vec<String>,
    /// How many of all `entries` have a name that isn't known, so any of them could be one more.
    unnamed: usize,
}

/// The models of the garment `set` in the archive of `entries`. The usual endings are tried with no name list.
fn models_of(ctx: &Ctx, entries: &[Entry], set: &str) -> Models {
    let there: HashSet<u64> = entries.iter().map(|e| e.name).collect();
    let numbered = |w: &'static str| (0..20).map(move |n| format!("{w}{n:02}"));
    let ends = ["full".to_string()].into_iter().chain(numbered("cull_")).chain(numbered("alt_")).chain(["cull", "alt", "cull_base", "b01_non"].map(String::from));
    let ends = ends.chain(["holsterright_alt_", "harness_alt_", "a", "ws"].into_iter().flat_map(numbered));
    let own = |m: &String| there.contains(&name64(m)) && owner(m, &there) == Some(set);
    let mut out = Models { names: ends.map(|e| format!("{set}_{e}")).filter(own).collect(), ..Default::default() };
    let end = ctx.exe.platform.ext("dd");
    let files = || entries.iter().map(|e| (e, ctx.name(e))).filter(|e| e.1.ends_with(&end));
    let mut listed: Vec<String> = files().map(|e| e.1[..e.1.len() - end.len()].to_ascii_lowercase()).filter(|n| n.starts_with(set) && !n.contains('+') && !out.names.contains(n)).filter(own).collect();
    listed.sort();
    let whole = format!("{set}_full_");
    let (armour, more) = listed.into_iter().partition(|n| n.starts_with(&whole));
    out.names.extend(more);
    out.armour = armour;
    let known: HashSet<u64> = out.names.iter().flat_map(|n| LEVELS.map(|l| name64(&format!("{n}{l}")))).collect();
    out.unnamed = files().filter(|(e, _)| ctx.names.get(e.name).is_none() && !known.contains(&e.name)).count();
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
        let there = ped.parts.iter().find(|p| p.name.eq_ignore_ascii_case(piece)).with_context(|| format!("{file} has no piece {piece} to wear, it has {}", clothes_in(&ped)))?;
        name = there.name.clone();
        ensure!(filled(&ped).any(|p| p.name == name), "{name} is empty in {file}, it has {}", clothes_in(&ped));
        ped.parts.retain(|p| p.name == name);
    }
    let kind = kind_of(&ped, &name)?;
    ensure!(ped.parts.iter().any(|p| ydd::triangles(p) > 0), "{file} is empty: it has no triangles");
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

/// Where the textures come from.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Source {
    /// `--ytd`.
    Given,
    /// The `.ytd` with the name of the `.ydd`.
    Own,
    /// A folder with a `.ytd` for each texture, called what the texture is called.
    Folder,
}

/// The texture files beside `ydd`: its own one, or all of the same ped, by the part of their names before a `^`.
fn beside(ydd: &Path) -> Result<(Vec<PathBuf>, Source)> {
    let own = ydd.with_extension("ytd");
    if own.exists() {
        return Ok((vec![own], Source::Own));
    }
    let dir = ydd.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    // a folder can have the pieces of two peds
    let ped = |p: &Path| p.file_name().and_then(|n| n.to_string_lossy().to_ascii_lowercase().rsplit_once('^').map(|n| n.0.to_string()));
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir).with_context(|| dir.display().to_string())?.filter_map(|e| Some(e.ok()?.path())).filter(|p| pedmod::stem(&p.to_string_lossy(), ".ytd").is_some() && ped(p) == ped(ydd)).collect();
    all.sort();
    Ok((all, Source::Folder))
}

/// Which of the textures `there` the one a shader calls `used` is, for the piece `own` (a component and a number). A piece
/// that got another number can still ask for the texture of the old one, so the own number goes first.
fn texture_of(used: &str, own: Option<(usize, usize)>, there: &[String]) -> Option<usize> {
    let names = || there.iter().map(String::as_str);
    let of = |i: usize| ydd::kind(&there[i]).map(|k| k.0);
    let its = own.and_then(|(c, n)| {
        let (component, own) = (ydd::COMPONENTS[c], format!("{}_{n:03}", ydd::COMPONENTS[c]));
        let wanted = match ydd::kind(used) {
            Some((k, _)) if k == own || k.rsplit_once('_').is_none_or(|k| k.0 != component) => return None,
            Some((k, skin)) => format!("{component}_diff_{n:03}_{}_{skin}", used.to_ascii_lowercase()[k.len() + 6..].split('_').next()?),
            None if names().any(|t| t.eq_ignore_ascii_case(used)) => return None,
            None => format!("{component}_diff_{n:03}_a_uni"),
        };
        ydd::texture_like(names(), &wanted, None).filter(|&i| of(i).as_ref() == Some(&own))
    });
    its.or_else(|| ydd::texture_like(names(), used, None))
}

/// Whether a texture has bumps or shine by its name, and no colours.
fn no_colours(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let words: Vec<&str> = name.split('_').collect();
    !words.contains(&"diff") && words.iter().any(|w| ["normal", "nrm", "bump", "spec", "n", "s"].contains(w))
}

/// Gives the shaders of the parts `worn` the names of the textures they get out of `there`, for the piece `own`. A single
/// texture is for every shader. The textures that are used, and what may look wrong.
fn paint(ped: &mut Ped, worn: &[String], own: Option<(usize, usize)>, there: &[String], from: Source) -> (BTreeSet<usize>, Vec<String>) {
    let inside: HashSet<String> = ped.parts.iter().filter(|p| worn.contains(&p.name)).flat_map(|p| &p.inside.names).map(|n| n.to_ascii_lowercase()).collect();
    let mut shaders: Vec<&mut String> = Vec::new();
    for p in ped.parts.iter_mut().filter(|p| worn.contains(&p.name)) {
        let used: HashSet<usize> = p.geometries.iter().filter(|g| !g.indices.is_empty()).map(|g| g.shader).collect();
        shaders.extend(p.shaders.iter_mut().enumerate().filter(|s| used.contains(&s.0)).filter_map(|s| ydd::colours_mut(s.1)));
    }
    let names: BTreeSet<String> = shaders.iter().map(|s| s.to_ascii_lowercase()).collect();
    let own_name = own.map(|(c, n)| format!("{}_{n:03}", ydd::COMPONENTS[c]));
    let pictures: Vec<usize> = (0..there.len()).filter(|&i| !no_colours(&there[i])).collect();
    let single = match (from, &pictures[..]) {
        (Source::Given, &[one]) => Some(one),
        (Source::Own, &[one]) if names.len() == 1 || names.iter().all(|n| texture_of(n, own, there).is_none()) => Some(one),
        _ => None,
    };
    let all_inside = names.iter().all(|n| inside.contains(n));
    let (mut used, mut wrong) = (BTreeSet::new(), BTreeSet::new());
    for shader in shaders {
        let name = shader.to_ascii_lowercase();
        let embedded = inside.contains(&name);
        let another = |n: &str| ydd::kind(n).is_some_and(|k| own_name.as_ref().is_some_and(|o| *o != k.0 && o.split('_').next() == k.0.split('_').next()));
        let found = match single {
            Some(one) if !embedded || from == Source::Given && all_inside => Some(one),
            // a texture in the model is its own, whatever number it has
            _ if embedded && another(&name) => None,
            _ => texture_of(&name, own, there),
        };
        let Some(i) = found else { continue };
        if single.is_none() && another(&there[i]) {
            wrong.insert(format!("maybe the picture: the model asks for {name}, and no texture of {} is there: give its .ytd with --ytd", own_name.as_deref().unwrap_or_default()));
        }
        used.insert(i);
        shader.clone_from(&there[i]);
    }
    (used, wrong.into_iter().collect())
}

/// Texture files, their bytes, and what may look wrong.
type Textures = (Vec<PathBuf>, Vec<Vec<u8>>, Vec<String>);

/// The textures for the parts `worn` of a ped: the files, their bytes, and what may look wrong. The shaders get the names of
/// the textures.
fn textures(ped: &mut Ped, worn: &[String], own: Option<(usize, usize)>, ytds: Vec<PathBuf>, from: Source) -> Result<Textures> {
    let load = |p: &PathBuf| std::fs::read(p).with_context(|| p.display().to_string());
    if from != Source::Folder {
        let bytes: Vec<Vec<u8>> = ytds.iter().map(load).collect::<Result<_>>()?;
        let there: Vec<String> = bytes.iter().map(|b| ydd::textures_in(b)).collect::<Result<Vec<_>>>()?.concat();
        let (_, wrong) = paint(ped, worn, own, &there, from);
        return Ok((ytds, bytes, wrong));
    }
    let stems: Vec<String> = ytds.iter().map(|p| file_name(p).trim_end_matches(".ytd").to_string()).collect();
    let (used, wrong) = paint(ped, worn, own, &stems, from);
    let files: Vec<PathBuf> = used.iter().map(|&i| ytds[i].clone()).collect();
    let bytes: Vec<Vec<u8>> = files.iter().map(load).collect::<Result<_>>()?;
    for (&i, b) in used.iter().zip(&bytes) {
        // a file that got another name has the texture under the old one
        let inner = ydd::textures_in(b)?;
        let ([one], false) = (&inner[..], inner.iter().any(|n| n.eq_ignore_ascii_case(&stems[i]))) else { continue };
        let shaders = ped.parts.iter_mut().filter(|p| worn.contains(&p.name)).flat_map(|p| &mut p.shaders).filter_map(ydd::colours_mut);
        shaders.filter(|s| **s == stems[i]).for_each(|s| s.clone_from(one));
    }
    Ok((files, bytes, wrong))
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

/// What the mask of the piece in the place of `set` is called. It goes in the store that the picture `ab` is in, so that no
/// second store has to be copied.
fn mask_name(set: &str, ab: &str) -> String {
    (0..).map(|i| format!("{set}_skin_{i:02}")).find(|m| name64(m) & 3 == name64(ab) & 3).unwrap_or_default()
}

/// The textures a piece has in the kits, by name64.
#[derive(Clone, Copy)]
struct Look {
    ab: u64,
    mask: u64,
}

/// The change to the kits: every record of the `models` that the kits `xml` have draws the picture of the piece, with no bumps
/// and no shine of the stock garment, and its masks are the one of the piece. A record without a mask gets none: some forms of
/// a garment have an empty list there, and the game hides no skin under them either.
fn kits_patch(xml: &str, models: &[String], look: Look) -> Result<Option<serde_json::Value>> {
    let doc = roxmltree::Document::parse(xml).context("the kits' XML")?;
    let mut roles: HashMap<&str, BTreeSet<&str>> = HashMap::new();
    for record in doc.descendants().filter(|n| n.has_tag_name("_0xE7CB9E1B")) {
        let Some(model) = record.children().find(|c| c.has_tag_name("_0x41ACF8EB")).and_then(|m| m.text()) else { continue };
        let there = record.descendants().filter(|n| n.has_tag_name("_0x6098A50E")).filter_map(|n| n.text());
        roles.entry(model).or_default().extend(there);
    }
    let mut patches = Vec::new();
    for m in models.iter().map(|m| swapped(name64(m))) {
        let Some(roles) = roles.get(m.as_str()) else { continue };
        let fields = [("_0xEAD733FC".to_string(), look.ab), ("_0xD689B17F".into(), FLAT_NORMAL), ("_0x9D1000D8".into(), FLAT_MASK)];
        let masks = MASKS.iter().filter(|r| roles.contains(**r)).map(|r| (format!("_0xB70A22C1/Item[_0x6098A50E='{r}']/_0x063FA3F2/_0x7DEBA6F8"), look.mask));
        patches.extend(fields.into_iter().chain(masks).map(|(field, to)| json!({ "xpath": format!("//_0xE7CB9E1B[_0x41ACF8EB='{m}']/{field}"), "set": swapped(to) })));
    }
    Ok((!patches.is_empty()).then(|| json!({ "patches": patches })))
}

/// Whether a patch of `kits_patch` has a mask in it.
fn masked(patch: &serde_json::Value) -> bool {
    patch["patches"].as_array().is_some_and(|p| p.iter().any(|p| p["xpath"].as_str().is_some_and(|x| x.ends_with("/_0x7DEBA6F8"))))
}

/// The patches of the kit files, by where they go in the archive of all packs.
#[derive(Default)]
struct Kits {
    /// The file with the players' and the catalogue's kits, then those of Lucia and Jason.
    players: Vec<(String, serde_json::Value)>,
    /// Those of the people on the street.
    street: Vec<(String, serde_json::Value)>,
}

/// `kits_patch` for a kit file, when a record of the `models` is in it.
fn kit_patch(ctx: &Ctx, archive: &Archive, entry: &Entry, models: &[String], look: Look) -> Result<Option<serde_json::Value>> {
    let bytes = archive.read(&ctx.exe, entry)?;
    // most files have none of them, and a look for their names is much faster than the XML
    let names: Vec<u64> = models.iter().map(|m| name64(m)).collect();
    if !bytes.windows(8).any(|w| names.contains(&u64::from_le_bytes(w.try_into().unwrap()))) {
        return Ok(None);
    }
    let xml = crate::pso::to_xml(&bytes, entry.virt, &crate::psin::Dict(&|_| None))?.context("the kits are not PSO data")?;
    kits_patch(&xml, models, look)
}

/// The patches of every kit file with a record of the `models`, so that it draws the piece with its textures.
fn kits_patches(ctx: &Ctx, game: &Path, models: &[String], look: Look) -> Result<Kits> {
    let mut out = Kits::default();
    let (archive, entry) = catalog::open_top(ctx, game, "packs", KITS)?;
    let entry = entry.context("the kits are an archive")?;
    out.players.extend(kit_patch(ctx, &archive, &entry, models, look).context(KITS)?.map(|p| (format!("{KITS}.patch.json"), p)));
    let (archive, _) = catalog::open_top(ctx, game, "packs", STREAMED)?;
    let files: Vec<(&Entry, String)> = archive.entries.iter().map(|e| (e, ctx.name(e))).filter(|e| e.1.ends_with("kit")).collect();
    let found = files.par_iter().map(|(e, name)| Ok(kit_patch(ctx, &archive, e, models, look).with_context(|| format!("{STREAMED}/{name}"))?.map(|p| (*e, name, p)))).collect::<Result<Vec<_>>>()?;
    let mut found: Vec<_> = found.into_iter().flatten().map(|(e, name, p)| (PLAYERS.iter().position(|n| name64(n) == e.name), format!("{STREAMED}/{name}.patch.json"), p)).collect();
    found.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    for (player, file, patch) in found {
        if player.is_some() { &mut out.players } else { &mut out.street }.push((file, patch));
    }
    Ok(out)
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
    let (mut ped, kind, name) = read(&file, &ydds, yft.as_deref(), a.piece)?;

    let into = match (a.into.to_ascii_lowercase().as_str(), USUAL.iter().find(|u| u.0 == kind).map(|u| u.1)) {
        ("jason", Some([jason, _])) => jason.to_string(),
        ("lucia", Some([_, lucia])) => lucia.to_string(),
        (name, _) => model_name(name),
    };
    let (its, woman) = garment(&into)?;
    ensure!(its == kind, "{name} is {}, and {into} is {}: name a garment of the same kind", kind.name(), its.name());
    let path = |model: &str| catalog::metaped_paths(ctx, a.game, &[name64(model)]).ok().and_then(|p| p.into_iter().next());
    let path = path(&format!("{into}_full")).or_else(|| path(&into)).with_context(|| format!("the game has no garment {into}"))?;
    let folder = path.rsplit_once('/').context("no folder")?.0;
    let inside = folder.strip_prefix(&format!("{}/", a.game.display())).context("the garment is not in the game folder")?;
    let top = inside.split('/').next().context("no archive")?;
    let (archive, _) = ctx.open(folder)?;
    let set = owner(&into, &archive.entries.iter().map(|e| e.name).collect()).with_context(|| format!("{into} is a model of no garment: name one with a _full"))?.to_string();
    let (models, whole) = (models_of(ctx, &archive.entries, &set), format!("{set}_full"));
    let end = ctx.exe.platform.ext("dd");

    let worn: Vec<String> = ydd::pick(&ped, &[], &[])?.0.iter().map(|p| p.name.clone()).collect();
    let (ytds, from) = a.ytd.map_or_else(|| beside(a.ydd), |y| Ok((vec![y.to_path_buf()], Source::Given)))?;
    let own = ydd::component(name.strip_suffix(".ydd").unwrap_or(&name)).or_else(|| ped.parts.iter().find(|p| worn.contains(&p.name))?.component);
    let (ytds, bytes, unsure) = textures(&mut ped, &worn, own, ytds, from)?;
    let (parts, left) = ydd::pick(&ped, &[], &[])?;
    ensure!(!ytds.is_empty() || parts.iter().any(|p| !p.inside.names.is_empty()), "no .ytd with the textures of {file} is beside it: give it with --ytd");
    let (geometries, image, mut wrong) = ydd::one_picture(&parts, &bytes, &ydds)?;
    let skeleton = format!("{SKELETONS}/ambient_{}body{}", if woman { "female" } else { "male" }, ctx.exe.platform.ext("ft"));
    let (bodies, entry) = catalog::open_top(ctx, a.game, "packs", &skeleton)?;
    let entry = entry.context("the skeleton is an archive")?;
    let to: Vec<Bone> = ydd::theirs(&carwrite::to_sized(&bodies.read(&ctx.exe, &entry)?, entry.virt as usize)).with_context(|| skeleton.clone())?;
    let (mesh, textures) = ydd::worn(&ped, &parts, Some(&geometries), &to)?;
    let (mut mesh, rougher) = ydd::fitted(mesh);
    wrong.extend(unsure);
    if models.unnamed > 0 {
        wrong.push(format!("maybe its other models: {} files beside it have no name on this PC, so one of this garment can keep the stock shape. `vicerpf names build` makes the list of names", models.unnamed));
    }
    wrong.extend(ydd::no_yft(yft.as_deref()));
    wrong.extend(other_body(a.ydd, woman));
    if parts.iter().any(|p| p.name.starts_with("uppr")) {
        wrong.push("maybe the arms: an uppr has skin of its own, and that shows in the place of the ped's own".into());
    }

    // the skin under it: what the piece hides of it is another area than the stock garment's, and the piece moves with it
    let mut skin = Vec::new();
    for part in SKIN[usize::from(woman)] {
        let path = catalog::metaped_paths(ctx, a.game, &[name64(&format!("{part}+hi"))])?.pop().with_context(|| format!("the game has no {part}"))?;
        let (from, name) = path.rsplit_once('/').context("no folder")?;
        let (parts, _) = ctx.open(from)?;
        let e = parts.entries.iter().find(|e| ctx.name(e) == name).with_context(|| format!("no {name}"))?;
        skin.push(gta5skin::Skin::new(&model::drawables(&parts.read(&ctx.exe, e)?, e.virt as usize)?).with_context(|| part)?);
    }
    let (mask, hides) = gta5skin::mask(&mesh.shape, [&skin[0], &skin[1]]);
    gta5skin::follow(&mut mesh, [&skin[0], &skin[1]])?;

    // the three files with the shape, before they have a name
    let ab = format!("{set}_c0_000_ab");
    let mask_ab = mask_name(&set, &ab);
    let from = catalog::metaped_paths(ctx, a.game, &[name64(FROM)])?.pop().context("no piece to make it from")?;
    let (pieces, _) = ctx.open(from.rsplit_once('/').context("no folder")?.0)?;
    let mut done = Vec::new();
    for (level, meshes) in LEVELS.iter().zip(ydd::by_distance(mesh)) {
        let e = pieces.entries.iter().find(|e| e.name == name64(&format!("{FROM}{level}"))).with_context(|| format!("the game has no {FROM}{level}"))?;
        let piece = carwrite::to_sized(&pieces.read(&ctx.exe, e)?, e.virt as usize);
        done.push((level, ydd::fill(&piece, &meshes).with_context(|| file.clone())?));
    }
    let names = &models.names;
    let (mut files, mut written) = (Vec::new(), Vec::new());
    for name in names {
        for (level, d) in &done {
            let Some(e) = archive.entries.iter().find(|e| e.name == name64(&format!("{name}{level}"))) else { continue };
            let (virt, blocks) = ydd::blocks_of(&d.file)?;
            let (blocks, virt) = renamed(&blocks, virt, FROM, name, name64(&ab)).with_context(|| name.clone())?;
            files.push((a.out.join(inside).join(format!("{name}{level}{end}")), carwrite::to_sized(&blocks, virt)));
            if level.is_empty() {
                written.push((name.clone(), e.clone()));
            }
        }
    }
    let (_, first) = written.first().filter(|w| w.0 == whole).with_context(|| format!("the game has no model {whole}"))?;
    let stock = model::drawables(&archive.read(&ctx.exe, first)?, first.virt as usize)?;
    let (was_low, was_high) = carwrite::bounds(stock.iter().flat_map(|d| &d.geometries).flat_map(|g| &g.positions).map(|p| p.map(f64::from)));

    let kits = kits_patches(ctx, a.game, names, Look { ab: name64(&ab), mask: name64(&mask_ab) })?;
    ensure!(!kits.players.is_empty(), "no kit of the players has {set}: name another garment");
    if !kits.players.iter().any(|k| masked(&k.1)) {
        wrong.push(format!("the skin under it: {set} hides none in the game, so this hides none either"));
    }
    for (file, patch) in kits.players.iter().chain(&kits.street) {
        files.push((a.out.join(format!("{top}/{file}")), serde_json::to_vec_pretty(patch)?));
    }
    files.push((a.out.join(picture(&ab)), pedpicture::png(&image)?));
    files.push((a.out.join(picture(&mask_ab)), pedpicture::png(&mask)?));
    ydr::write_new(&files.iter().map(|(p, b)| (p.as_path(), b.clone())).collect::<Vec<_>>())?;

    let near = &done[1].1;
    let size = |low: [f64; 3], high: [f64; 3]| [0, 1, 2].map(|i| ((high[i] - low[i]) * 1000.0).round() / 10.0);
    let (new, was) = (size(near.low, near.high), size(was_low, was_high));
    if ctx.json {
        println!("{}", serde_json::to_string_pretty(&json!({
            "out": crate::shown(a.out), "into": set, "models": written.iter().map(|w| &w.0).collect::<Vec<_>>(), "files": files.len(),
            "kits": kits.players.len() + kits.street.len(), "street_kits": kits.street.len(), "stock_shape": models.armour,
            "parts": parts.iter().map(|p| &p.name).collect::<Vec<_>>(), "vertices": near.vertices, "triangles": near.triangles, "bones": near.bones,
            "size_cm": new, "stock_size_cm": was, "low": near.low, "high": near.high, "hides": { "torso_and_arms": hides[0], "legs_and_feet": hides[1] },
            "textures": textures.iter().map(|t| &t.1).collect::<Vec<_>>(), "texture_files": ytds.iter().map(crate::shown).collect::<Vec<_>>(),
            "will_look_wrong": wrong, "rougher": rougher, "left_out": left.iter().map(|(n, w)| json!({ "name": n, "why": w })).collect::<Vec<_>>(),
        }))?);
        return Ok(());
    }
    println!("{name} in the place of {set}, written in {}", a.out.display());
    println!("  {} vertices, {} triangles, {} bones", near.vertices, near.triangles, near.bones);
    println!("  {} x {} x {} cm, the stock garment is {} x {} x {} cm", new[0], new[1], new[2], was[0], was[1], was[2]);
    let names: BTreeSet<&str> = textures.iter().map(|t| t.1.as_str()).collect();
    println!("  its picture is made of {}", names.into_iter().collect::<Vec<_>>().join(", "));
    println!("  it hides {} points of the skin of the torso and arms and {} of the legs and feet", hides[0], hides[1]);
    println!("  {} kit files get the picture, {} of them of people on the street", kits.players.len() + kits.street.len(), kits.street.len());
    if !models.armour.is_empty() {
        println!("  with armour over it it keeps the stock shape: {}", models.armour.join(", "));
    }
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
    use std::collections::BTreeMap;
    use vicerpf_core::exe::Exe;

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
        let empty = ydd::pieces(&ydds, None).map(|mut p| { p.parts.iter_mut().for_each(|p| p.geometries.clear()); p }).unwrap();
        assert_eq!(filled(&empty).count(), 0);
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
        assert!(garment("player_story000_01_hatcap_mr1_000").unwrap_err().to_string().contains("not one of the garments this replaces: tshirt, "));
        assert!(garment("a_shirtcasual_mk1_000").unwrap_err().to_string().contains("body of Jason or Lucia"));
        for name in ["a_mr1_000_x_full", "a_mr1_000_x_full+hi.zdd", "A_mr1_000_x_full+lo"] {
            assert_eq!(model_name(name), "a_mr1_000_x_full");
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
        let look = Look { ab: 0x0102_0304_0506_0708, mask: 9 };
        let patch = kits_patch(&record("a_full"), &["a_full".into(), "a_cull_00".into()], look).unwrap().unwrap();
        // the picture, then a flat one for the bumps and one for the shine
        let all: Vec<_> = [("_0xEAD733FC", "0807060504030201".to_string()), ("_0xD689B17F", swapped(FLAT_NORMAL)), ("_0x9D1000D8", swapped(FLAT_MASK))].into_iter().map(|(field, to)| json!({ "xpath": format!("//_0xE7CB9E1B[_0x41ACF8EB='{}']/{field}", swapped(name64("a_full"))), "set": to })).collect();
        assert_eq!(patch, json!({ "patches": all }));
        assert!(kits_patch(&record("b_full"), &["a_full".into()], look).unwrap().is_none());
    }

    /// The records of one model do not all have the same textures: the masks there are become the one of the piece, and the rest
    /// stays.
    #[test]
    fn every_mask_is_the_one_of_the_piece() {
        const OTHER: &str = "0x46E1A048";
        let [mask, rough] = MASKS;
        let run = |lists: &[&[&str]]| {
            let item = |role: &&str| format!("<Item type=\"_0x00000101\"><_0x6098A50E>{role}</_0x6098A50E><_0x063FA3F2 type=\"_0x2513F6BA\"><_0x7DEBA6F8 hex=\"1\">aaaaaaaaaaaaaaaa</_0x7DEBA6F8></_0x063FA3F2></Item>");
            let record = |m: &str, l: &[&str]| format!("<_0xE7CB9E1B><_0x41ACF8EB hex=\"1\">{}</_0x41ACF8EB><_0xEAD733FC hex=\"1\">00</_0xEAD733FC><_0xD689B17F hex=\"1\">00</_0xD689B17F><_0x9D1000D8 hex=\"1\">00</_0x9D1000D8><_0xB70A22C1 n=\"{}\">{}</_0xB70A22C1></_0xE7CB9E1B>", swapped(name64(m)), l.len(), l.iter().map(item).collect::<String>());
            let xml = format!("<r>{}{}</r>", lists.iter().map(|l| record("a_full", l)).collect::<String>(), record("b_full", &[mask]));
            let patch = kits_patch(&xml, &["a_full".into()], Look { ab: 1, mask: 0xBB }).unwrap().unwrap();
            let out = crate::patch::applied(&xml, &patch);
            let doc = roxmltree::Document::parse(&out).unwrap();
            let text = |i: &roxmltree::Node, tag: &str| i.descendants().find(|n| n.has_tag_name(tag)).unwrap().text().unwrap().to_string();
            let mut all: Vec<Vec<(String, bool)>> = doc.descendants().filter(|n| n.has_tag_name("_0xB70A22C1")).map(|l| l.children().filter(|i| i.is_element()).map(|i| (text(&i, "_0x6098A50E"), text(&i, "_0x7DEBA6F8") == swapped(0xBB))).collect()).collect();
            assert_eq!(all.pop().unwrap(), [(mask.to_string(), false)], "another garment's mask changed");
            (all, masked(&patch))
        };
        let (new, old) = (|r: &str| (r.to_string(), true), |r: &str| (r.to_string(), false));
        assert_eq!(run(&[&[mask, OTHER], &[mask]]), (vec![vec![new(mask), old(OTHER)], vec![new(mask)]], true));
        // the boots of the game: one form of them has an empty list, where nothing can be added
        assert_eq!(run(&[&[rough], &[], &[mask, rough]]), (vec![vec![new(rough)], vec![], vec![new(mask), new(rough)]], true));
        assert_eq!(run(&[&[OTHER], &[]]), (vec![vec![old(OTHER)], vec![]], false));
    }

    /// A game folder with `files` (name, type, bytes) in the archives `packs/<archive>` of `packs.rpf`, or beside those.
    fn made_game(dir: &Path, archives: &[(&str, Vec<(&str, u8, Vec<u8>)>)], files: Vec<(&str, u8, Vec<u8>)>) -> (Ctx, PathBuf) {
        use crate::modpack::tests::archive;
        use vicerpf_core::rpf::{COL_LOC, COL_NAME};
        let mut ctx = Ctx { exe: Exe::with_exts(&["rpf", "zdd", "zmt", "zkit"]), ..crate::modpack::tests::ctx() };
        let game = dir.join("game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("appxmanifest.xml"), r#"<Package><Identity Name="x" Version="1.0.2.1" /></Package>"#).unwrap();
        let cols = [(COL_LOC, 24), (COL_NAME, 8)];
        let mut all: Vec<_> = files.into_iter().map(|(n, ty, b)| (n, Some(ty), b)).collect();
        for (name, inside) in archives {
            let file = dir.join("inner.rpf");
            archive(&ctx, &file, &cols, inside.iter().map(|(n, ty, b)| (*n, Some(*ty), b.clone())).collect());
            all.push((*name, Some(0), std::fs::read(&file).unwrap()));
        }
        all.iter().for_each(|f| _ = ctx.names.add(f.0));
        archive(&ctx, &game.join("packs.rpf"), &cols, all);
        (ctx, game)
    }

    /// A kit file with a record of each of the `models`, each one in an item of a list, as in the game's.
    fn kit(models: &[&str]) -> Vec<u8> {
        let record = |m: &&str| [name64(m).to_le_bytes(), [1; 8], [2; 8], [3; 8]].concat();
        let list = [&(models.len() as u32).to_le_bytes()[..], &(models.len() as u32).to_le_bytes(), &1u64.to_le_bytes()].concat();
        let fields = [(0x41AC_F8EB, 0, 79, 0, 0), (0xEAD7_33FC, 8, 79, 0, 0), (0xD689_B17F, 16, 79, 0, 0), (0x9D10_00D8, 24, 79, 0, 0)];
        crate::pso::tests::psin(&[(0xF1, models.iter().flat_map(record).collect()), (0xF2, list)], &[(0xE7CB_9E1B, 32, &fields), (0xF1, 32, &[(0xE7CB_9E1B, 0, 5, 0, 0xE7CB_9E1B)]), (0xF2, 16, &[(0x200, 0, 92, 1, 0), (0x100, 0, 5, 0, 0xF1)])], 2)
    }

    /// The kits of the players, and those of the people on the street too.
    #[test]
    fn every_kit_file_with_the_garment_is_changed() {
        let dir = std::env::temp_dir().join(format!("vicerpf-clothes-kits-{}", std::process::id()));
        let files = |[main, lucia, jason, street, other]: [&str; 5]| {
            let kits = vec![(PLAYERS[0], 3, kit(&["x_full", lucia])), (PLAYERS[1], 3, kit(&[jason])), ("street_b", 3, kit(&[street, "x_full"])), ("street_a", 3, kit(&[other]))];
            let (mut ctx, game) = made_game(&dir, &[("packs/base/data/character_kits_streamed", kits)], vec![("packs/base/data/character_kits_streamed", 2, kit(&["x_full", main]))]);
            [PLAYERS[0], PLAYERS[1], "street_a", "street_b"].iter().for_each(|n| _ = ctx.names.add(n));
            let kits = kits_patches(&ctx, &game, &["a_full".into(), "a_cull_00".into()], Look { ab: 1, mask: 2 }).unwrap();
            [kits.players, kits.street].map(|k| k.into_iter().map(|(file, patch)| (file, patch["patches"].as_array().unwrap().len())).collect::<Vec<_>>())
        };
        let file = |n: &str| (format!("{STREAMED}/{n}.zkit.patch.json"), 3);
        let main = (format!("{KITS}.patch.json"), 3);
        assert_eq!(files(["a_full", "a_cull_00", "b_full", "b_full", "b_full"]), [vec![main.clone(), file(PLAYERS[0])], vec![]]);
        assert_eq!(files(["a_full", "b_full", "a_full", "a_full", "a_cull_00"]), [vec![main, file(PLAYERS[1])], vec![file("street_a"), file("street_b")]]);
        assert_eq!(files(["b_full", "a_full", "a_full", "a_full", "b_full"]), [vec![file(PLAYERS[0]), file(PLAYERS[1])], vec![file("street_b")]]);
        assert_eq!(files(["b_full"; 5]), [vec![], vec![]]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Every model of the garment gets the new shape, whatever its name ends with, and none of another garment.
    #[test]
    fn every_model_of_the_garment_is_found() {
        let dir = std::env::temp_dir().join(format!("vicerpf-clothes-models-{}", std::process::id()));
        let own = ["a_x_full", "a_x_cull_00", "a_x_alt_03", "a_x_cull", "a_x_holsterright_alt_00", "a_x_a01", "a_x_ws01"];
        let more = ["a_x_newending_z", "a_x_full_armorws00"];
        let others = ["a_x_hood_full", "a_x_hood_cull_00", "a_x_hood_newending", "a_xy_full", "a_xy_cull", "a_full", "b_cull", "a_x_full+hi", "a_x_newending_z+lo"];
        let all: Vec<_> = own.iter().chain(&more).chain(&others).map(|n| (*n, 1, vec![0; 16])).collect();
        let (mut ctx, game) = made_game(&dir, &[], all);
        let entries = Archive::open(&ctx.exe, &game.join("packs.rpf")).unwrap().entries;
        let found = |ctx: &Ctx| models_of(ctx, &entries, "a_x");
        let mut sorted = found(&ctx);
        assert_eq!(sorted.names[..3], ["a_x_full", "a_x_cull_00", "a_x_alt_03"]);
        sorted.names.sort();
        let mut want: Vec<String> = own.iter().chain(&more[..1]).map(|n| n.to_string()).collect();
        want.sort();
        assert_eq!((sorted.names, sorted.armour, sorted.unnamed), (want, vec![more[1].to_string()], 0));
        // with no list of names the usual ones are found, and the others counted: 2 more of its own, 8 of other garments
        ctx.names = Default::default();
        let bare = found(&ctx);
        assert_eq!(bare.names.iter().map(String::as_str).collect::<BTreeSet<_>>(), own.into_iter().collect());
        assert_eq!((bare.armour.len(), bare.unnamed), (0, more.len() + others.len() - 1));
        let there = entries.iter().map(|e| e.name).collect();
        assert_eq!(["a_x_hood_cull_00", "a_x_cull", "a_y", "b_cull"].map(|m| owner(m, &there)), [Some("a_x_hood"), Some("a_x"), Some("a"), None]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A piece whose shaders ask for the textures `used`.
    fn asking(used: &[&str]) -> (Ped, Vec<String>) {
        let names: Vec<String> = (0..used.len()).map(|i| format!("jbib_{i:03}_u*")).collect();
        let file = crate::ydd::tests::file(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let mut ped = ydd::pieces(&[("jbib.ydd".into(), file)], None).unwrap();
        ped.parts.iter_mut().zip(used).for_each(|(p, u)| *ydd::colours_mut(&mut p.shaders[0]).unwrap() = u.to_string());
        let worn = ped.parts.iter().map(|p| p.name.clone()).collect();
        (ped, worn)
    }

    #[test]
    fn the_own_picture_goes_first() {
        let own = Some((11, 5));
        let of = |used: &[&str], there: &[&str], from: Source| {
            let (mut ped, worn) = asking(used);
            let there: Vec<String> = there.iter().map(|t| t.to_string()).collect();
            let (_, wrong) = paint(&mut ped, &worn, own, &there, from);
            (ped.parts.iter().map(|p| ydd::colours(&p.shaders[0]).unwrap().to_string()).collect::<Vec<_>>(), wrong.len())
        };
        let one = |used: &str, there: &[&str], from| { let (n, wrong) = of(&[used], there, from); (n[0].clone(), wrong) };
        let (old, new) = ("jbib_diff_000_a_uni", "jbib_diff_005_a_uni");
        // the one texture of --ytd is for everything, and so is the one of the file's own .ytd
        assert_eq!(one(old, &["my_shirt"], Source::Given), ("my_shirt".into(), 0));
        assert_eq!(one(old, &["my_shirt", "my_shirt_n"], Source::Given), ("my_shirt".into(), 0));
        assert_eq!(one(old, &["my_shirt"], Source::Own), ("my_shirt".into(), 0));
        assert_eq!(of(&[old, "logo"], &["my_shirt"], Source::Given).0, ["my_shirt"; 2]);
        // the file's own number goes before the one the shader asks for
        assert_eq!(one(old, &[old, new], Source::Folder), (new.into(), 0));
        assert_eq!(one(old, &["jbib_diff_000_b_uni", "jbib_diff_005_b_uni", old], Source::Folder), ("jbib_diff_005_b_uni".into(), 0));
        assert_eq!(one("shirt", &[old, new], Source::Folder), (new.into(), 0));
        // the one of another number is only taken with a word about it
        assert_eq!(one(old, &[old, "jbib_diff_003_a_uni"], Source::Folder), (old.into(), 1));
        assert_eq!(one(old, &[old], Source::Folder), (old.into(), 1));
        // what the shader names, when it is no piece's number
        assert_eq!(one("shirt", &["shirt", new], Source::Folder), ("shirt".into(), 0));
        assert_eq!(one(new, &[old, new], Source::Folder), (new.into(), 0));
        assert_eq!(one(new, &["lowr_diff_005_a_uni"], Source::Folder), (new.into(), 0));
    }

    /// The `.ytd` beside a `.ydd`: its own, else those of the same ped, and of them only the ones that are used.
    #[test]
    fn the_textures_beside_the_piece_are_found() {
        let dir = std::env::temp_dir().join(format!("vicerpf-clothes-beside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ytd = |name: &str| crate::ytd::tests::ytd(&[(name, 4, 4, &[21, 0, 0, 0], 1, [9, 9, 9, 255].repeat(16))]);
        let write = |file: &str, texture: &str| std::fs::write(dir.join(file), ytd(texture)).unwrap();
        write("a^jbib_diff_000_a_uni.ytd", "jbib_diff_000_a_uni");
        write("a^jbib_diff_005_a_uni.ytd", "jbib_diff_002_a_uni");
        write("b^jbib_diff_005_a_uni.ytd", "jbib_diff_005_a_uni");
        std::fs::write(dir.join("a^note.txt"), "x").unwrap();
        let ydd = dir.join("a^jbib_005_u.ydd");
        let names = |files: &[PathBuf]| files.iter().map(|p| file_name(p)).collect::<Vec<_>>();
        let (files, from) = beside(&ydd).unwrap();
        assert_eq!((names(&files), from), (vec!["jbib_diff_000_a_uni.ytd".into(), "jbib_diff_005_a_uni.ytd".into()], Source::Folder));
        assert!(files.iter().all(|f| f.to_string_lossy().contains("a^")));
        let (mut ped, worn) = asking(&["jbib_diff_000_a_uni"]);
        let (used, bytes, wrong) = textures(&mut ped, &worn, Some((11, 5)), files, from).unwrap();
        assert_eq!((names(&used), bytes.len(), wrong.len()), (vec!["jbib_diff_005_a_uni.ytd".into()], 1, 0));
        // the texture in it still has the name of its old number
        assert_eq!(ydd::colours(&ped.parts[0].shaders[0]), Some("jbib_diff_002_a_uni"));
        write("a^jbib_005_u.ytd", "x");
        assert_eq!(beside(&ydd).unwrap(), (vec![dir.join("a^jbib_005_u.ytd")], Source::Own));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// With VICERPF_GAME_DIR: the kit files are read, and the garments --into takes without a name are in those they should be.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn stock_kits_have_the_usual_garments() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        for set in USUAL.iter().flat_map(|u| u.1) {
            let kits = kits_patches(&ctx, &dir, &[format!("{set}_full")], Look { ab: 1, mask: 2 }).unwrap();
            println!("{set} {:?} and {} of the street", kits.players.iter().map(|k| &k.0).collect::<Vec<_>>(), kits.street.len());
            assert_eq!(kits.players.first().map(|k| k.0.clone()), Some(format!("{KITS}.patch.json")), "{set}");
            let bare = set == "player_story000_00_bootsankle_fr1_000_mid_mh";
            assert_eq!(kits.players.iter().all(|k| masked(&k.1)), !bare, "{set}");
        }
    }

    /// With VICERPF_GAME_DIR: the command, with a piece made here, for garments with models of every kind of name. All of them
    /// are written, on every level the game has, and the kits, and the picture of the `.ytd`.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn the_command_writes_every_model() {
        let Some((game, ctx)) = crate::tests::game() else { return };
        let dir = std::env::temp_dir().join(format!("vicerpf-clothes-print-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (piece, set, ends) in [
            ("jbib", "player_story000_01_tshirtcrewneck_mr1_001_slim_cc_un_short", &["full", "cull", "cull_00", "alt_00"][..]),
            ("lowr", "player_story000_01_pantsjeans_mr1_002_regular_mw_long", &["full", "holsterright_alt_00"]),
            ("lowr", "pantsleggings_fr1_008_compression_hw_long", &["full", "cull_00", "a01"]),
            ("feet", "bootscowboy_mr1_001_calf_fh", &["full", "ws01"]),
        ] {
            let ydd = dir.join(format!("{piece}_000_u.ydd"));
            std::fs::write(&ydd, crate::ydd::tests::file(&[&format!("{piece}_000_u*")])).unwrap();
            std::fs::write(ydd.with_extension("ytd"), crate::ytd::tests::ytd(&[("any", 4, 4, &[21, 0, 0, 0], 1, [0, 0, 200, 255].repeat(16))])).unwrap();
            let out = dir.join(set);
            print(&ctx, &Clothes { ydd: &ydd, game: &game, into: set, yft: None, ytd: None, piece: None, out: &out }).unwrap();
            let files: BTreeSet<String> = walk(&out).iter().map(|p| p.strip_prefix(&out).unwrap().to_string_lossy().replace('\\', "/")).collect();
            let models = files.iter().filter(|f| f.ends_with(".zdd")).map(|f| f.rsplit('/').next().unwrap().trim_end_matches(".zdd").trim_end_matches("+hi").trim_end_matches("+lo").to_string()).collect::<BTreeSet<_>>();
            assert_eq!(models, ends.iter().map(|e| format!("{set}_{e}")).collect(), "{set}");
            for file in files.iter().filter(|f| f.ends_with(".zdd")) {
                let d = std::fs::read(out.join(file)).unwrap();
                assert!(d.windows(8).any(|w| w == name64(&format!("{set}_c0_000_ab")).to_le_bytes()), "{file}");
            }
            assert!(files.iter().any(|f| f.ends_with(&format!("{KITS}.patch.json"))), "{set}");
            assert!(files.iter().filter(|f| f.ends_with(".zkit.patch.json")).count() > PLAYERS.len(), "{set}: no kit of the street");
            let (ab, pictures) = (format!("{set}_c0_000_ab"), files.iter().filter(|f| f.ends_with(".png")).count());
            assert!(files.contains(&picture(&ab)) && files.contains(&picture(&mask_name(set, &ab))) && pictures == 2, "{set}");
            assert_eq!(files.iter().filter(|f| f.ends_with(".png")).map(|f| f.rsplit_once('/').unwrap().0).collect::<BTreeSet<_>>().len(), 1, "{set}: the mask is in another store");
            println!("{set}: {} files, {} models", files.len(), models.len());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).flat_map(|p| if p.is_dir() { walk(&p) } else { vec![p] }).collect()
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
