//! Audio settings (`.dat166.rel` and its kind): what the game's sounds, music, mixers and sound tables are made of. A
//! file is a run of items, an index of their names and lists of the places in them that name something else. The layout
//! is in docs/FORMAT.md ("Audio settings"). `edits` and `apply` write an edited JSON back.

use crate::clip::{f32_at, u32_at};
use crate::psin::Dict;
use anyhow::{bail, ensure, Context, Result};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use vicerpf_core::hash::{joaat, name64};

/// The first word of the items of every file.
const ITEMS: u32 = 0x045A_88EA;
/// A place in a list is the offset in the items and this.
const PLACE: usize = 8;

/// The types: number, name and version. The version says which lists a file has; the file itself does not hold it.
const TYPES: [(u32, &str, u32); 9] = [
    (18, "Speech", 3),
    (20, "ModularSynth", 7),
    (25, "Curves", 4),
    (26, "AudioConfig", 7),
    (41, "Categories", 7),
    (61, "DynamicMixer", 8),
    (86, "Music", 7),
    (166, "Sounds", 7),
    (581, "GameObjects", 8),
];
const AUDIO_CONFIG: u32 = 26;
const SOUNDS: u32 = 166;
const GAME_OBJECTS: u32 = 581;
/// The bits of a sound's id in its bank.
const SOUND_ID: u32 = 0x1FFF_FFFF;

/// What a name's flags say: the types that can hold the item it names.
const WHERE: [(u32, &str); 7] = [
    (0x1, "GameObjects"),
    (0x2, "Sounds"),
    (0x4, "Music"),
    (0x10, "ModularSynth"),
    (0x20, "AudioConfig"),
    (0x40, "DynamicMixer"),
    (0x100, "Curves"),
];

pub struct Item<'a> {
    pub hash: u32,
    /// Where it starts in the file.
    at: usize,
    pub data: &'a [u8],
    /// The names in it: offset in the item, name and flags.
    pub uses: Vec<(usize, u32, u32)>,
    /// The groups in it: offset in the item and number.
    pub groups: Vec<(usize, u32)>,
    /// The sound banks in it: offset in the item, the bank's hash (`awc::bank_hash`) and, in Sounds, the word after it, whose
    /// low 29 bits are the sound in that bank.
    pub banks: Vec<(usize, u32, Option<u32>)>,
}

pub struct Settings<'a> {
    pub number: u32,
    pub kind: &'static str,
    /// In the order they lie in the file.
    pub items: Vec<Item<'a>>,
    pub groups: Vec<Vec<u32>>,
    /// The parts that hold the groups and the names from other files, each from its count or size on.
    groups_at: Range<usize>,
    names_at: Range<usize>,
    names: Vec<(u32, u32)>,
    /// The offsets in the file of the hashes of sound banks (list B), and of the empty group places.
    kept: BTreeSet<usize>,
}

/// Whether `d` starts as audio settings do. Their entries often have no known name, so the bytes have to say it.
pub fn is(d: &[u8]) -> bool {
    let word = |o| u32_at(d, o).unwrap_or(0);
    TYPES.iter().any(|t| t.0 == word(0)) && word(8) == ITEMS && (word(4) as usize) < d.len()
}

/// The next `n` bytes.
fn take<'a>(left: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    let (part, rest) = left.split_at_checked(n).context("the file is cut short")?;
    *left = rest;
    Ok(part)
}

fn word(left: &mut &[u8]) -> Result<u32> {
    u32_at(take(left, 4)?, 0)
}

/// A part with its size in front.
fn part<'a>(left: &mut &'a [u8]) -> Result<&'a [u8]> {
    let n = word(left)? as usize;
    take(left, n)
}

/// A list of records of `size` bytes with its count in front.
fn records<'a>(left: &mut &'a [u8], size: usize) -> Result<&'a [u8]> {
    let n = word(left)? as usize;
    take(left, n.checked_mul(size).context("a list is too long")?)
}

fn words(d: &[u8]) -> Vec<u32> {
    d.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect()
}

fn read_groups(d: &[u8]) -> Result<Vec<Vec<u32>>> {
    let mut left = d;
    let ranges = words(records(&mut left, 8)?);
    ensure!(left.len() % 4 == 0, "the groups end inside a name");
    let hashes = words(left);
    let mut next = 0usize;
    let mut groups = Vec::with_capacity(ranges.len() / 2);
    for r in ranges.chunks_exact(2) {
        ensure!(r[0] as usize == next, "group {} starts at {} and not {next}", groups.len(), r[0]);
        let end = next.checked_add(r[1] as usize).context("a group is too long")?;
        groups.push(hashes.get(next..end).with_context(|| format!("group {} runs past the names", groups.len()))?.to_vec());
        next = end;
    }
    ensure!(next == hashes.len(), "{} names are in no group", hashes.len() - next);
    Ok(groups)
}

pub fn read(d: &[u8]) -> Result<Settings<'_>> {
    let mut left = d;
    let number = word(&mut left)?;
    let &(_, kind, version) = TYPES.iter().find(|t| t.0 == number).with_context(|| format!("audio settings of type {number} are not known"))?;
    let data = part(&mut left)?;
    ensure!(u32_at(data, 0)? == ITEMS, "the items start with {:08X}", u32_at(data, 0)?);
    let start = d.len() - left.len();
    let groups = read_groups(part(&mut left)?)?;
    let groups_at = start..d.len() - left.len();
    part(&mut left)?;

    // The index is in the order of the names' low bytes; the items lie one after another.
    let mut index: Vec<(usize, u32)> = words(records(&mut left, 8)?).chunks_exact(2).map(|r| (r[1] as usize, r[0])).collect();
    index.sort_unstable();
    ensure!(index.first().map_or(data.len(), |i| i.0) == 4, "the first item is not at the start");
    ensure!(index.windows(2).all(|w| w[0].0 < w[1].0), "two items at one place");
    ensure!(index.last().is_none_or(|i| i.0 < data.len()), "an item lies past the end");
    if version >= 8 {
        ensure!(records(&mut left, 12)?.len() / 12 == index.len(), "the two indexes differ in size");
    }
    let mut items: Vec<Item> = index
        .iter()
        .enumerate()
        .map(|(i, &(at, hash))| Item { hash, at: at + PLACE, data: &data[at..index.get(i + 1).map_or(data.len(), |n| n.0)], uses: vec![], groups: vec![], banks: vec![] })
        .collect();

    // Each place of a list: the item it is in, the offset there and the word it holds.
    let held = |place: u32| -> Result<(usize, usize, u32)> {
        let at = (place as usize).checked_sub(PLACE).with_context(|| format!("place {place} lies before the items"))?;
        let i = index.partition_point(|x| x.0 <= at).checked_sub(1).with_context(|| format!("place {place} is in no item"))?;
        ensure!(at + 4 <= index.get(i + 1).map_or(data.len(), |n| n.0), "place {place} runs past its item");
        Ok((i, at - index[i].0, u32_at(data, at)?))
    };
    let mut kept = BTreeSet::new();
    for list in 0..2 {
        for p in words(records(&mut left, 4)?) {
            let (i, at, bank) = held(p)?;
            if list == 1 {
                kept.insert(p as usize);
                items[i].banks.push((at, bank, None));
            }
        }
    }
    if version >= 4 {
        for p in words(records(&mut left, 4)?) {
            let (i, at, group) = held(p)?;
            if group != u32::MAX {
                ensure!((group as usize) < groups.len(), "item {i} uses group {group} of {}", groups.len());
                items[i].groups.push((at, group));
            } else {
                kept.insert(p as usize);
            }
        }
    }
    let (mut names, start) = (vec![], d.len() - left.len());
    let mut names_at = start..start;
    if version >= 7 {
        names = words(records(&mut left, 8)?).chunks_exact(2).map(|p| (p[0], p[1])).collect();
        names_at.end = d.len() - left.len();
        for p in words(records(&mut left, 4)?) {
            let (i, at, n) = held(p)?;
            let name = names.get(n as usize).with_context(|| format!("item {i} uses name {n} of {}", names.len()))?;
            items[i].uses.push((at, name.0, name.1));
        }
    }
    ensure!(left.is_empty(), "{} bytes after the end", left.len());
    for i in items.iter_mut().filter(|_| number == SOUNDS) {
        let mut taken: Vec<usize> = i.uses.iter().map(|u| u.0).chain(i.groups.iter().map(|g| g.0)).chain(i.banks.iter().map(|b| b.0)).collect();
        taken.extend(kept.range(i.at..i.at + i.data.len()).map(|p| p - i.at));
        for b in &mut i.banks {
            let at = b.0 + 4;
            b.2 = u32_at(i.data, at).ok().filter(|_| taken.iter().all(|t| t.abs_diff(at) >= 4));
        }
    }
    Ok(Settings { number, kind, items, groups, groups_at, names_at, names, kept })
}

/// Whether `d` is a name table: names of letters, digits and `_.-`, each with a 0 after it. An entry seldom has a known
/// name, so the bytes have to say it. A list of texts of another kind has other characters.
pub fn is_name_table(d: &[u8]) -> bool {
    d.len() > 64 && d.ends_with(b"\0") && d[0] != 0 && d.iter().all(|&b| b == 0 || b"_.-".contains(&b) || b.is_ascii_alphanumeric()) && !d.windows(2).any(|w| w == [0, 0])
}

/// The names of a name table (`.nametable`), which are in the order of its settings' items.
pub fn name_table(d: &[u8]) -> Result<Vec<&str>> {
    let text = std::str::from_utf8(d.strip_suffix(b"\0").context("the names do not end in a 0")?)?;
    Ok(text.split('\0').collect())
}

fn quoted(s: &str) -> String {
    Value::from(s).to_string()
}

fn named(names: &Dict, hash: u32) -> String {
    quoted(&(names.0)(hash).unwrap_or_else(|| format!("0x{hash:08X}")))
}

/// What a name's flags say, as texts.
fn holders(flags: u32) -> Vec<String> {
    let mut kinds: Vec<String> = WHERE.iter().filter(|w| flags & w.0 != 0).map(|w| w.1.to_string()).collect();
    let rest = WHERE.iter().fold(flags, |f, w| f & !w.0);
    if rest != 0 {
        kinds.push(format!("0x{rest:X}"));
    }
    kinds
}

/// The value of an AudioConfig item, for the kinds that are known: 0 and 1 a whole number, 2 a float, 3 a text.
fn value(d: &[u8]) -> Option<String> {
    Some(match (d.first()?, d.len()) {
        (0, 12) => (u32_at(d, 8).ok()? as i32).to_string(),
        (1, 12) => u32_at(d, 8).ok()?.to_string(),
        (2, 12) => Value::from(f32_at(d, 8).ok().filter(|v| v.is_finite())?).to_string(),
        (3, 72) => {
            let text = &d[8..];
            let end = text.iter().position(|&b| b == 0)?;
            quoted(std::str::from_utf8(&text[..end]).ok()?)
        }
        _ => return None,
    })
}

/// The sound banks of a game folder.
#[derive(Default)]
pub struct Banks {
    /// The names that are known, `<pack>/<bank>`, by their hash (`awc::bank_hash`).
    pub names: HashMap<u32, String>,
    /// The sounds of every bank, and where its file is if its name is not known.
    pub sounds: Vec<(Option<String>, Vec<u32>)>,
}

impl Banks {
    /// The files of the banks `s` names whose name is not known: the one bank of the game that has every sound `s` plays
    /// from it. None where several have them, and one sound alone has to be all the file holds: the settings also name banks
    /// that are not in the game, and among the 2,000 sounds of a large bank one can have the same number by chance.
    fn files(&self, s: &Settings) -> BTreeMap<u32, &str> {
        let mut plays: BTreeMap<u32, BTreeSet<u32>> = BTreeMap::new();
        for &(_, bank, sound) in s.items.iter().flat_map(|i| &i.banks).filter(|b| !self.names.contains_key(&b.1)) {
            // 0 is what the channels of a music file share, not a sound
            if let Some(sound) = sound.map(|x| x & SOUND_ID).filter(|x| *x != 0) {
                plays.entry(bank).or_default().insert(sound);
            }
        }
        let mut has: HashMap<u32, BTreeSet<usize>> = plays.values().flatten().map(|&sound| (sound, BTreeSet::new())).collect();
        for (n, (_, sounds)) in self.sounds.iter().enumerate() {
            for sound in sounds {
                if let Some(files) = has.get_mut(sound) {
                    files.insert(n);
                }
            }
        }
        let one = |sounds: &BTreeSet<u32>| {
            let all = sounds.iter().map(|x| has[x].clone()).reduce(|a, b| &a & &b)?;
            let first = all.first().filter(|_| all.len() == 1)?;
            let (file, has) = &self.sounds[*first];
            (sounds.len() > 1 || has.iter().filter(|x| **x != 0).count() == 1).then_some(file.as_deref())?
        };
        plays.iter().filter_map(|(&bank, sounds)| Some((bank, one(sounds)?))).collect()
    }
}

fn item_json(out: &mut String, i: &Item, number: u32, names: &Dict, banks: &Banks) {
    let find = |h: u32| banks.names.get(&h).cloned();
    let known = Dict(&find);
    *out += &format!("{{\"name\": {}, \"kind\": {}", named(names, i.hash), i.data[0]);
    if let Some(v) = value(i.data).filter(|_| number == AUDIO_CONFIG) {
        *out += &format!(", \"value\": {v}");
    }
    if !i.uses.is_empty() {
        let uses: Vec<String> = i
            .uses
            .iter()
            .map(|&(at, hash, flags)| {
                let kinds: Vec<String> = holders(flags).iter().map(|k| quoted(k)).collect();
                format!("{{\"at\": {at}, \"name\": {}, \"in\": [{}]}}", named(names, hash), kinds.join(", "))
            })
            .collect();
        *out += &format!(", \"uses\": [{}]", uses.join(", "));
    }
    if !i.groups.is_empty() {
        let groups: Vec<String> = i.groups.iter().map(|&(at, g)| format!("{{\"at\": {at}, \"group\": {g}}}")).collect();
        *out += &format!(", \"groups\": [{}]", groups.join(", "));
    }
    if !i.banks.is_empty() {
        let banks: Vec<String> = i
            .banks
            .iter()
            .map(|&(at, bank, sound)| {
                let sound = sound.map(|s| format!(", \"sound\": \"{:08x}\"", s & SOUND_ID)).unwrap_or_default();
                format!("{{\"at\": {at}, \"bank\": {}{sound}}}", named(&known, bank))
            })
            .collect();
        *out += &format!(", \"banks\": [{}]", banks.join(", "));
    }
    *out += ", \"data\": \"";
    for b in i.data {
        for d in [b >> 4, b & 15] {
            out.push(char::from_digit(d as u32, 16).unwrap());
        }
    }
    *out += "\"}";
}

pub fn to_json(d: &[u8], names: &Dict, banks: &Banks) -> Result<String> {
    let s = read(d)?;
    let mut out = format!("{{\n\"type\": {},\n\"number\": {},\n\"items\": [", quoted(s.kind), s.number);
    for (n, i) in s.items.iter().enumerate() {
        out += if n == 0 { "\n  " } else { ",\n  " };
        item_json(&mut out, i, s.number, names, banks);
    }
    out += "\n],\n\"groups\": [";
    for (n, g) in s.groups.iter().enumerate() {
        out += if n == 0 { "\n  " } else { ",\n  " };
        out += &format!("[{}]", g.iter().map(|&h| named(names, h)).collect::<Vec<_>>().join(", "));
    }
    out += "\n]";
    let files: Vec<String> = banks.files(&s).iter().map(|(bank, file)| format!("\n  {{\"bank\": \"0x{bank:08X}\", \"file\": {}}}", quoted(file))).collect();
    if !files.is_empty() {
        out += &format!(",\n\"unnamed\": [{}\n]", files.join(","));
    }
    out += "\n}\n";
    if s.items.is_empty() && s.groups.is_empty() {
        out = out.replace("[\n]", "[]");
    }
    Ok(out)
}

/// A change to audio settings. Offsets are in the file.
#[derive(Clone, Debug, PartialEq)]
pub enum Edit {
    /// The bytes of an item, but for the names and groups in it.
    Data { item: usize, to: Vec<u8> },
    /// The name at an offset. Its flags stay.
    Name { at: usize, to: u32 },
    /// The number of the group at an offset, one of the file's own.
    Group { at: usize, to: u32 },
    /// The same with a group the file does not have yet.
    NewGroup { at: usize, to: Vec<u32> },
    /// The sound bank at an offset, or the word after it that says which of its sounds.
    Sound { at: usize, to: u32 },
    /// The names a group is made of.
    Members { group: usize, to: Vec<u32> },
    /// An item the file does not have, which starts as a copy of the item `like`. Its own changes count from its start.
    New { new: New, edits: Vec<Edit> },
}

/// A new item: its name's two hashes and the number of the item it starts as.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct New {
    name: u32,
    name64: u64,
    like: usize,
}

impl Edit {
    /// The change of one item, with its offsets counted from `to` and not from `from`.
    fn moved(&self, number: usize, from: usize, to: usize) -> Edit {
        let mut e = self.clone();
        match &mut e {
            Edit::Data { item, .. } => *item = number,
            Edit::Name { at, .. } | Edit::Group { at, .. } | Edit::NewGroup { at, .. } | Edit::Sound { at, .. } => *at = *at - from + to,
            Edit::Members { .. } | Edit::New { .. } => {}
        }
        e
    }
}

/// The members of a JSON object that has to have these and no others.
pub fn members<'a>(v: &'a Value, keys: &[&str]) -> Result<&'a Map<String, Value>> {
    let o = v.as_object().context("this is not an object")?;
    if let Some(k) = o.keys().find(|k| !keys.contains(&k.as_str())) {
        bail!("{k:?} is not in the game's file");
    }
    if let Some(k) = keys.iter().find(|k| !o.contains_key(**k)) {
        bail!("{k:?} is missing");
    }
    Ok(o)
}

pub fn list<'a>(v: &'a Value, what: &str) -> Result<&'a Vec<Value>> {
    v.as_array().with_context(|| format!("{what} is not a list"))
}

/// The hash a name of the JSON stands for: `0x` and 8 digits is the hash itself.
pub fn hash(v: &Value) -> Result<u32> {
    let s = v.as_str().filter(|s| !s.is_empty()).with_context(|| format!("{v} is not a name"))?;
    match s.strip_prefix("0x") {
        Some(h) => u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 8).with_context(|| format!("{v} is not a hash of 8 digits")),
        None => Ok(joaat(s)),
    }
}

/// The hash of a sound bank, which the JSON gives as `<pack>/<bank>` or by the hash itself.
fn bank_hash(v: &Value) -> Result<u32> {
    match v.as_str().and_then(|s| s.split_once('/')) {
        Some((_, bank)) if bank.len() == 16 && bank.bytes().all(|b| b.is_ascii_hexdigit()) => bail!("{v} is a bank whose name is not known: write its hash, the one that \"unnamed\" has for this file"),
        Some((pack, bank)) if !pack.is_empty() && !bank.is_empty() && !bank.contains('/') => Ok(crate::awc::bank_hash(pack, bank)),
        _ if v.as_str().is_some_and(|s| s.starts_with("0x")) => hash(v),
        _ => bail!("{v} is not a sound bank: write it as `pack/bank`, like `core.resident/hud`"),
    }
}

pub fn bytes(v: &Value) -> Result<Vec<u8>> {
    let digits: Option<Vec<u8>> = v.as_str().and_then(|s| s.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect());
    let digits = digits.filter(|d| d.len() % 2 == 0).context("the data is not pairs of hex digits")?;
    Ok(digits.chunks_exact(2).map(|d| d[0] << 4 | d[1]).collect())
}

/// An AudioConfig item with this value.
fn with_value(d: &[u8], v: &Value) -> Result<Vec<u8>> {
    let mut out = d.to_vec();
    let to = match d[0] {
        0 => v.as_i64().and_then(|n| i32::try_from(n).ok()).map(i32::to_le_bytes).with_context(|| format!("{v} is not a whole number from {} to {}", i32::MIN, i32::MAX))?,
        1 => v.as_u64().and_then(|n| u32::try_from(n).ok()).map(u32::to_le_bytes).with_context(|| format!("{v} is not a whole number from 0 to {}", u32::MAX))?,
        2 => v.as_f64().map(|n| n as f32).filter(|n| n.is_finite()).map(f32::to_le_bytes).with_context(|| format!("{v} is not a number the file can hold"))?,
        _ => {
            let room = d.len() - 8;
            let s = v.as_str().filter(|s| s.len() < room && !s.contains('\0')).with_context(|| format!("{v} is not a text of up to {} bytes", room - 1))?;
            // what lies after the end of an unchanged text stays
            if value(d) != Some(quoted(s)) {
                out[8..].fill(0);
                out[8..8 + s.len()].copy_from_slice(s.as_bytes());
            }
            return Ok(out);
        }
    };
    out[8..12].copy_from_slice(&to);
    Ok(out)
}

/// What the JSON of audio settings changes in the file `d`.
pub fn edits(d: &[u8], text: &str) -> Result<Vec<Edit>> {
    let s = read(d)?;
    let new: Value = serde_json::from_str(text).context("not JSON")?;
    // where the banks with no known name are: for reading only
    let unnamed = new.get("unnamed").map(|_| "unnamed");
    let top = members(&new, &["type", "number", "items", "groups"].into_iter().chain(unnamed).collect::<Vec<_>>())?;
    ensure!(top["type"] == s.kind && top["number"] == s.number, "these are not {} settings, which are type {}", s.kind, s.number);
    let mut out = Vec::new();

    let same = |a: &[u32], b: &[u32]| a.len() == b.len() && { let (mut a, mut b) = (a.to_vec(), b.to_vec()); a.sort_unstable(); b.sort_unstable(); a == b };
    let longest = s.groups.iter().map(Vec::len).max().unwrap_or(0);
    let group = |g: &Value| -> Result<Vec<u32>> {
        let g: Vec<u32> = list(g, "a group")?.iter().map(hash).collect::<Result<_>>()?;
        ensure!((1..=longest).contains(&g.len()), "{} names, where the groups of this file have 1 to {longest}", g.len());
        Ok(g)
    };
    let groups = list(&top["groups"], "\"groups\"")?.iter().enumerate().map(|(n, g)| group(g).with_context(|| format!("groups/{n}"))).collect::<Result<Vec<_>>>()?;
    ensure!(groups.len() >= s.groups.len(), "groups: {} of them where the game's file has {}: none can be taken out", groups.len(), s.groups.len());
    for (n, (old, new)) in s.groups.iter().zip(&groups).enumerate() {
        if !same(old, new) {
            out.push(Edit::Members { group: n, to: new.clone() });
        }
    }

    let items = list(&top["items"], "\"items\"")?;
    ensure!(items.len() >= s.items.len(), "items: {} of them where the game's file has {}: none can be taken out", items.len(), s.items.len());
    let (items, new) = items.split_at(s.items.len());
    let mut used = BTreeSet::new();
    for (n, (old, new)) in s.items.iter().zip(items).enumerate() {
        let mut edit = || {
            ensure!(new.get("like").is_none(), "an item with \"like\" is a new one: it goes at the end of \"items\", after all of the file's own");
            item_edits(&s, n, new, &groups, &mut used, &mut out)
        };
        edit().with_context(|| format!("items/{n} ({})", new["name"].as_str().map_or(format!("0x{:08X}", old.hash), str::to_string)))?;
    }
    if !new.is_empty() {
        new_items(d, &s, new, &groups, &mut used, &mut out)?;
    }
    if let Some(n) = (s.groups.len()..groups.len()).find(|n| !used.contains(n)) {
        bail!("groups/{n}: no item uses this new group");
    }
    Ok(out)
}

/// The items the JSON has after the file's own. Each says in `like` which item it starts as; what else it says is a change to
/// that copy, by the rules of every item.
fn new_items(d: &[u8], s: &Settings, items: &[Value], groups: &[Vec<u32>], used: &mut BTreeSet<usize>, out: &mut Vec<Edit>) -> Result<()> {
    let place = |k: usize| format!("items/{} ({})", s.items.len() + k, items[k]["name"].as_str().unwrap_or("no name"));
    let mut new: Vec<New> = Vec::new();
    for (k, v) in items.iter().enumerate() {
        let one = || -> Result<New> {
            let like = v.get("like").context("the game's file does not have this item: a new one needs \"like\", the name of the item it starts as")?;
            // its name would have to be in the name table too
            ensure!(s.number != AUDIO_CONFIG, "{} settings cannot have a new item", s.kind);
            let name = hash(&v["name"])?;
            let text = v["name"].as_str().filter(|t| !t.starts_with("0x"));
            ensure!(text.is_some() || !has_name64(s.number), "a new item of {} needs its name, a hash is not enough", s.kind);
            ensure!(!s.items.iter().any(|i| i.hash == name) && !new.iter().any(|n| n.name == name), "there already is an item with this name");
            let from = hash(like)?;
            let mut found = s.items.iter().enumerate().filter(|i| i.1.hash == from).map(|i| i.0);
            let like = found.next().with_context(|| format!("\"like\": the file has no item {like}"))?;
            ensure!(found.next().is_none(), "\"like\": the file has two items of this name");
            Ok(New { name, name64: text.map_or(0, name64), like })
        };
        let one = one().with_context(|| place(k))?;
        new.push(one);
    }
    let (grown, names) = with_items(d, s, &new)?;
    let mut g = read(&grown)?;
    // the zeros in front of the next new item are not a part of this one
    for (i, n) in g.items[s.items.len()..].iter_mut().zip(&new) {
        i.data = &i.data[..s.items[n.like].data.len()];
    }
    for (k, v) in items.iter().enumerate() {
        let n = s.items.len() + k;
        let (from, i) = (&s.items[new[k].like], &g.items[n]);
        let mut text = String::new();
        item_json(&mut text, i, s.number, &Dict(&|_| None), &Banks::default());
        let mut whole: Value = serde_json::from_str(&text)?;
        let mut change = || -> Result<Vec<Edit>> {
            for (key, to) in v.as_object().context("this is not an object")?.iter().filter(|x| x.0 != "like") {
                whole[key] = to.clone();
            }
            if v.get("data").is_some() {
                // the item's own name is in it, and may still be that of the item it starts as
                let mut to = bytes(&v["data"])?;
                let name = &names[k];
                if to.len() == i.data.len() {
                    if name.iter().all(|&o| to[o] == from.data[o]) {
                        name.iter().for_each(|&o| to[o] = i.data[o]);
                    }
                    if let Some(o) = name.iter().find(|&&o| to[o] != i.data[o]) {
                        bail!("the data differs at byte {o}, where the item has its own name");
                    }
                }
                whole["data"] = to.iter().map(|b| format!("{b:02x}")).collect::<String>().into();
            }
            let mut own = Vec::new();
            item_edits(&g, n, &whole, groups, used, &mut own)?;
            Ok(own.iter().map(|e| e.moved(0, i.at, 0)).collect())
        };
        let edits = change().with_context(|| place(k))?;
        out.push(Edit::New { new: new[k], edits });
    }
    Ok(())
}

/// The bytes an item starts with that say its kind: two in GameObjects, one in the other types.
fn kind(number: u32, d: &[u8]) -> &[u8] {
    &d[..d.len().min(if number == GAME_OBJECTS { 2 } else { 1 })]
}

/// Whether files of this type have an index of name64 too.
fn has_name64(number: u32) -> bool {
    TYPES.iter().any(|t| t.0 == number && t.2 >= 8)
}

/// The file `d` with new items after its own, and for each new one the bytes of it that hold its own name. Everything else in
/// the file stays, but for the zeros that a new item may need before it.
fn with_items(d: &[u8], s: &Settings, new: &[New]) -> Result<(Vec<u8>, Vec<Vec<usize>>)> {
    let version = TYPES.iter().find(|t| t.0 == s.number).unwrap().2;
    let put = |out: &mut Vec<u8>, w: &[u32]| out.extend(w.iter().flat_map(|w| w.to_le_bytes()));
    let mut left = &d[4..];
    let mut data = part(&mut left)?.to_vec();
    let mut left = &d[s.groups_at.end..];
    let unread = part(&mut left)?;
    let mut index = words(records(&mut left, 8)?);
    let mut index64: Vec<(u64, u32)> = Vec::new();
    if has_name64(s.number) {
        index64 = records(&mut left, 12)?.chunks_exact(12).map(|r| (u64::from_le_bytes(r[..8].try_into().unwrap()), u32::from_le_bytes(r[8..].try_into().unwrap()))).collect();
    }
    let long: HashMap<usize, u64> = index64.iter().map(|r| (r.1 as usize + PLACE, r.0)).collect();

    // Many kinds have the hash of their own name in them. Another name can be the same hash, so it counts only where most
    // items of the kind have it. The id of a sound never counts.
    let like = |i: &Item| { let k = kind(s.number, i.data).to_vec(); s.items.iter().filter(move |o| kind(s.number, o.data) == k) };
    let own = |i: &Item, name: &dyn Fn(&Item) -> Vec<u8>| -> Vec<usize> {
        let kind: Vec<(&Item, Vec<u8>)> = like(i).map(|k| (k, name(k))).collect();
        let sound = |o: usize| i.banks.iter().any(|b| b.2.is_some() && o.abs_diff(b.0 + 4) < 4);
        let is = |k: &(&Item, Vec<u8>), o: usize| !k.1.is_empty() && k.0.data.get(o..o + k.1.len()) == Some(&k.1[..]);
        let me = (i, name(i));
        (0..i.data.len()).filter(|&o| is(&me, o) && !sound(o) && 2 * kind.iter().filter(|k| is(k, o)).count() > kind.len()).collect()
    };
    let mut starts = Vec::new();
    let mut names = Vec::new();
    for n in new {
        let i = &s.items[n.like];
        // some kinds lie at any place, the others at multiples of 4 or of 8
        let step = [8, 4].into_iter().find(|step| like(i).all(|k| k.at % step == 0)).unwrap_or(1);
        data.resize(data.len().next_multiple_of(step), 0);
        let at = data.len();
        data.extend(i.data);
        let mut name = Vec::new();
        for o in own(i, &|k| k.hash.to_le_bytes().to_vec()) {
            data[at + o..at + o + 4].copy_from_slice(&n.name.to_le_bytes());
            name.extend(o..o + 4);
        }
        for o in own(i, &|k| long.get(&k.at).map(|h| h.to_le_bytes().to_vec()).unwrap_or_default()) {
            data[at + o..at + o + 8].copy_from_slice(&n.name64.to_le_bytes());
            name.extend(o..o + 8);
        }
        names.push(name);
        index.extend([n.name, u32::try_from(at)?]);
        index64.push((n.name64, at as u32));
        starts.push((i, at + PLACE));
    }

    let mut out = d[..4].to_vec();
    put(&mut out, &[u32::try_from(data.len())?]);
    out.extend(&data);
    out.extend(&d[s.groups_at.clone()]);
    put(&mut out, &[unread.len() as u32]);
    out.extend(unread);
    let mut rows: Vec<(u32, u32)> = index.chunks_exact(2).map(|r| (r[0], r[1])).collect();
    rows.sort_by_key(|r| (r.0 as u8, r.0));
    put(&mut out, &[rows.len() as u32]);
    rows.iter().for_each(|r| put(&mut out, &[r.0, r.1]));
    if has_name64(s.number) {
        index64.sort_by_key(|r| (r.0 as u8, r.0));
        put(&mut out, &[index64.len() as u32]);
        for r in &index64 {
            out.extend(r.0.to_le_bytes());
            put(&mut out, &[r.1]);
        }
    }
    // The places in the item it starts as, moved to the new one. That lies after all others, so the lists stay sorted.
    let list = |out: &mut Vec<u8>, left: &mut &[u8]| -> Result<()> {
        let mut places = words(records(left, 4)?);
        for (i, to) in &starts {
            let first = places.partition_point(|&p| (p as usize) < i.at);
            let more: Vec<u32> = places[first..].iter().take_while(|&&p| (p as usize) < i.at + i.data.len()).map(|&p| (p as usize - i.at + to) as u32).collect();
            places.extend(more);
        }
        put(out, &[places.len() as u32]);
        put(out, &places);
        Ok(())
    };
    list(&mut out, &mut left)?;
    list(&mut out, &mut left)?;
    if version >= 4 {
        list(&mut out, &mut left)?;
    }
    if version >= 7 {
        out.extend(&d[s.names_at.clone()]);
        records(&mut left, 8)?;
        list(&mut out, &mut left)?;
    }
    ensure!(left.is_empty(), "{} bytes after the end", left.len());
    Ok((out, names))
}

/// A file of its own for new items, each a copy of an item of `d`: pairs of the new name and the name it starts as. It has
/// only the groups and the names those use, so the game can load it beside `d` and nothing in `d` has to change.
pub fn own_file(d: &[u8], new: &[(String, String)]) -> Result<Vec<u8>> {
    ensure!(!new.is_empty(), "a file needs at least one item");
    let s = read(d)?;
    let at: HashMap<u32, usize> = s.items.iter().enumerate().map(|(n, i)| (i.hash, n)).collect();
    let mut seen = HashMap::new();
    let mut items = Vec::new();
    for (name, like) in new {
        let hash = joaat(name);
        ensure!(!at.contains_key(&hash), "the game has settings for {name} already");
        if let Some(other) = seen.insert(hash, name) {
            bail!("{other} and {name} are the same name to the game");
        }
        items.push(New { name: hash, name64: name64(name), like: *at.get(&joaat(like)).with_context(|| format!("the game has no settings for {like}"))? });
    }
    only_last(&with_items(d, &s, &items)?.0, items.len())
}

/// The file `d` with only the last `count` of its items.
fn only_last(d: &[u8], count: usize) -> Result<Vec<u8>> {
    let s = read(d)?;
    let version = TYPES.iter().find(|t| t.0 == s.number).unwrap().2;
    let put = |out: &mut Vec<u8>, w: &[u32]| out.extend(w.iter().flat_map(|w| w.to_le_bytes()));
    let items = &s.items[s.items.len().checked_sub(count).context("there are not that many items")?..];
    // where each item starts in `d` and in the new file, both as a place in a list has it
    let mut data = ITEMS.to_le_bytes().to_vec();
    let mut to = Vec::new();
    for i in items {
        data.resize(data.len().next_multiple_of(4), 0);
        to.push(data.len() + PLACE);
        data.extend(i.data);
    }
    let moved = |p: usize| -> Option<usize> {
        let n = items.partition_point(|i| i.at <= p).checked_sub(1)?;
        (p < items[n].at + items[n].data.len()).then(|| p - items[n].at + to[n])
    };

    let mut left = &d[s.groups_at.end..];
    let unread = part(&mut left)?;
    // what this part says is not known, so only the one that says nothing can go along
    ensure!(unread.iter().all(|b| *b == 0), "the part after the groups is not empty");
    let index: Vec<(u32, u32)> = words(records(&mut left, 8)?).chunks_exact(2).filter_map(|r| Some((r[0], (moved(r[1] as usize + PLACE)? - PLACE) as u32))).collect();
    let mut index64 = Vec::new();
    if has_name64(s.number) {
        for r in words(records(&mut left, 12)?).chunks_exact(3) {
            if let Some(at) = moved(r[2] as usize + PLACE) {
                index64.extend([r[0], r[1], (at - PLACE) as u32]);
            }
        }
    }
    let list = |left: &mut &[u8]| -> Result<Vec<u32>> { Ok(words(records(left, 4)?).into_iter().filter_map(|p| moved(p as usize)).map(|p| p as u32).collect()) };
    // the number a place holds, in the order of the places, gets the next number of the new file
    let number = |data: &mut [u8], places: &[u32], empty: Option<u32>| -> Result<Vec<u32>> {
        let mut used: Vec<u32> = Vec::new();
        for p in places {
            let at = *p as usize - PLACE;
            let old = u32_at(data, at)?;
            if Some(old) != empty {
                let n = used.iter().position(|u| *u == old).unwrap_or_else(|| { used.push(old); used.len() - 1 });
                data[at..at + 4].copy_from_slice(&(n as u32).to_le_bytes());
            }
        }
        Ok(used)
    };
    let (a, b) = (list(&mut left)?, list(&mut left)?);
    let c = if version >= 4 { list(&mut left)? } else { Vec::new() };
    let groups = number(&mut data, &c, Some(u32::MAX))?;
    let (mut names, mut uses) = (Vec::new(), Vec::new());
    if version >= 7 {
        records(&mut left, 8)?;
        uses = list(&mut left)?;
        names = number(&mut data, &uses, None)?;
    }

    let mut out = d[..4].to_vec();
    put(&mut out, &[u32::try_from(data.len())?]);
    out.extend(&data);
    let mut part = vec![groups.len() as u32];
    let mut next = 0;
    for g in &groups {
        let len = s.groups[*g as usize].len() as u32;
        part.extend([next, len]);
        next += len;
    }
    part.extend(groups.iter().flat_map(|g| &s.groups[*g as usize]));
    put(&mut out, &[4 * part.len() as u32]);
    put(&mut out, &part);
    put(&mut out, &[unread.len() as u32]);
    out.extend(unread);
    put(&mut out, &[index.len() as u32]);
    index.iter().for_each(|r| put(&mut out, &[r.0, r.1]));
    if has_name64(s.number) {
        put(&mut out, &[index64.len() as u32 / 3]);
        put(&mut out, &index64);
    }
    for l in [&a, &b].into_iter().chain((version >= 4).then_some(&c)) {
        put(&mut out, &[l.len() as u32]);
        put(&mut out, l);
    }
    if version >= 7 {
        put(&mut out, &[names.len() as u32]);
        names.iter().map(|n| s.names[*n as usize]).for_each(|n| put(&mut out, &[n.0, n.1]));
        put(&mut out, &[uses.len() as u32]);
        put(&mut out, &uses);
    }
    let new = read(&out)?;
    ensure!(new.items.len() == count, "the new file has {} items and not {count}", new.items.len());
    Ok(out)
}

fn item_edits(s: &Settings, n: usize, new: &Value, groups: &[Vec<u32>], used: &mut BTreeSet<usize>, out: &mut Vec<Edit>) -> Result<()> {
    let old = &s.items[n];
    let known = value(old.data).filter(|_| s.number == AUDIO_CONFIG);
    let mut keys = vec!["name", "kind", "data"];
    keys.extend(known.is_some().then_some("value"));
    keys.extend((!old.uses.is_empty()).then_some("uses"));
    keys.extend((!old.groups.is_empty()).then_some("groups"));
    // the JSON of vicerpf up to 0.17.0 does not have them
    let banks = new.get("banks").filter(|_| !old.banks.is_empty());
    keys.extend(banks.is_some().then_some("banks"));
    let new = members(new, &keys)?;
    ensure!(hash(&new["name"])? == old.hash, "the name cannot be changed, and the items stay in their order");
    ensure!(new["kind"] == old.data[0], "the kind cannot be changed");

    let mut to = bytes(&new["data"])?;
    ensure!(to.len() == old.data.len(), "the data has {} bytes where the game's has {}", to.len(), old.data.len());
    if known.is_some() {
        let with = with_value(old.data, &new["value"])?;
        if to == old.data {
            to = with;
        } else if with != old.data {
            ensure!(value(&to) == value(&with), "the value and the data say two different things: change one of them");
        }
    }
    if to != old.data {
        let differ = |r: Range<usize>| to[r.clone()] != old.data[r];
        // the place of the name in the name table is a part of the head of an AudioConfig item
        ensure!(!differ(0..if s.number == AUDIO_CONFIG { 4.min(to.len()) } else { kind(s.number, old.data).len() }), "the first bytes of the data say what the item is and cannot be changed");
        ensure!(!(s.number == AUDIO_CONFIG && to[0] == 7 && to.len() >= 12 && differ(8..12)), "the length of a list cannot be changed");
        for (at, what) in old.uses.iter().map(|u| (u.0, "\"uses\"")).chain(old.groups.iter().map(|g| (g.0, "\"groups\""))) {
            ensure!(!differ(at..at + 4), "the data differs at byte {at}, where the item uses another: change it in {what}");
        }
        if let Some(at) = s.kept.range(old.at..old.at + to.len()).map(|p| p - old.at).find(|&at| differ(at..at + 4)) {
            ensure!(!old.banks.iter().any(|b| b.0 == at), "the data differs at byte {at}, where the item names a sound bank: change it in \"banks\"");
            bail!("the 4 bytes of the data from byte {at} on cannot be changed: they say that there is no group");
        }
        out.push(Edit::Data { item: n, to: to.clone() });
    }
    if let Some(banks) = banks {
        let banks = list(banks, "\"banks\"")?;
        ensure!(banks.len() == old.banks.len(), "it names {} sound banks where the game's item names {}", banks.len(), old.banks.len());
        for (b, (&(at, bank, sound), new)) in old.banks.iter().zip(banks).enumerate() {
            let mut change = || -> Result<()> {
                let new = members(new, if sound.is_some() { &["at", "bank", "sound"] } else { &["at", "bank"] })?;
                ensure!(new["at"] == at, "\"at\" cannot be changed");
                let to_bank = bank_hash(&new["bank"])?;
                if to_bank != bank {
                    out.push(Edit::Sound { at: old.at + at, to: to_bank });
                }
                let Some(sound) = sound else { return Ok(()) };
                let name = new["sound"].as_str().filter(|s| !s.is_empty()).with_context(|| format!("{} is not a sound", new["sound"]))?;
                let id = crate::awc::stream_hash(name);
                if id != sound & SOUND_ID {
                    let (id, data) = (sound & !SOUND_ID | id, u32_at(&to, at + 4)?);
                    ensure!(data == sound || data == id, "\"sound\" and the data say two different things: change one of them");
                    out.push(Edit::Sound { at: old.at + at + 4, to: id });
                }
                Ok(())
            };
            change().with_context(|| format!("banks/{b}"))?;
        }
    }

    if !old.uses.is_empty() {
        let uses = list(&new["uses"], "\"uses\"")?;
        ensure!(uses.len() == old.uses.len(), "it uses {} names where the game's item uses {}", uses.len(), old.uses.len());
        for (u, (&(at, name, flags), new)) in old.uses.iter().zip(uses).enumerate() {
            let change = || -> Result<u32> {
                let new = members(new, &["at", "name", "in"])?;
                ensure!(new["at"] == at, "\"at\" cannot be changed");
                ensure!(new["in"] == Value::from(holders(flags)), "\"in\" cannot be changed");
                hash(&new["name"])
            };
            let to = change().with_context(|| format!("uses/{u}"))?;
            if to != name {
                out.push(Edit::Name { at: old.at + at, to });
            }
        }
    }
    if !old.groups.is_empty() {
        let uses = list(&new["groups"], "\"groups\"")?;
        ensure!(uses.len() == old.groups.len(), "it uses {} groups where the game's item uses {}", uses.len(), old.groups.len());
        for (u, (&(at, group), new)) in old.groups.iter().zip(uses).enumerate() {
            let change = || -> Result<usize> {
                let new = members(new, &["at", "group"])?;
                ensure!(new["at"] == at, "\"at\" cannot be changed");
                let to = &new["group"];
                to.as_u64().map(|g| g as usize).filter(|g| *g < groups.len()).with_context(|| format!("{to} is not one of the {} groups", groups.len()))
            };
            let to = change().with_context(|| format!("groups/{u}"))?;
            used.insert(to);
            if to >= s.groups.len() {
                out.push(Edit::NewGroup { at: old.at + at, to: groups[to].clone() });
            } else if to != group as usize {
                out.push(Edit::Group { at: old.at + at, to: to as u32 });
            }
        }
    }
    Ok(())
}

/// The file `d` with these edits. A name or a group that is not in the file yet goes after the ones that are, so the numbers of
/// those stay. The names of a changed group are sorted, as they are in all of the game's files.
pub fn apply(d: &[u8], edits: &[Edit]) -> Result<Vec<u8>> {
    let s = read(d)?;
    let mut new: Vec<New> = Vec::new();
    for e in edits {
        if let Edit::New { new: n, .. } = e {
            match new.iter().find(|o| o.name == n.name) {
                Some(o) => ensure!(o.like == n.like, "the new item 0x{:08X} is there twice, and each starts as another item", n.name),
                None => new.push(*n),
            }
        }
    }
    if !new.is_empty() {
        // first the copies, then the changes to them with all the others: the offsets of the file's own items stay
        let (grown, _) = with_items(d, &s, &new)?;
        let g = read(&grown)?;
        let mut all = Vec::new();
        for e in edits {
            match e {
                Edit::New { new: n, edits } => {
                    let i = s.items.len() + new.iter().position(|o| o.name == n.name).unwrap();
                    all.extend(edits.iter().map(|e| e.moved(i, 0, g.items[i].at)));
                }
                e => all.push(e.clone()),
            }
        }
        return apply(&grown, &all);
    }
    let (mut head, mut names, mut groups) = (d[..s.groups_at.start].to_vec(), s.names.clone(), s.groups.clone());
    let mut numbers = HashMap::new();
    for (n, p) in names.iter().enumerate() {
        numbers.entry(*p).or_insert(n as u32);
    }
    let put = |d: &mut [u8], at: usize, n: u32| d[at..at + 4].copy_from_slice(&n.to_le_bytes());
    for e in edits {
        if let Edit::Members { group, to } = e {
            groups[*group] = to.clone();
            groups[*group].sort_unstable();
        }
    }
    for e in edits {
        match e {
            // the sounds go in last: the bytes of another mod's change to the item have the game's own there
            Edit::Members { .. } | Edit::Sound { .. } | Edit::New { .. } => {}
            Edit::Data { item, to } => {
                let i = &s.items[*item];
                let others: Vec<usize> = i.uses.iter().map(|u| u.0).chain(i.groups.iter().map(|g| g.0)).collect();
                for (o, b) in to.iter().enumerate().filter(|(o, _)| !others.iter().any(|a| (*a..a + 4).contains(o))) {
                    head[i.at + o] = *b;
                }
            }
            Edit::Name { at, to } => {
                let flags = s.names[u32_at(d, *at)? as usize].1;
                let n = *numbers.entry((*to, flags)).or_insert_with(|| { names.push((*to, flags)); names.len() as u32 - 1 });
                put(&mut head, *at, n);
            }
            Edit::Group { at, to } => put(&mut head, *at, *to),
            Edit::NewGroup { at, to } => {
                let mut to = to.clone();
                to.sort_unstable();
                let own = s.groups.len();
                let n = groups[own..].iter().position(|g| *g == to).map_or_else(|| { groups.push(to); groups.len() - 1 }, |n| own + n);
                put(&mut head, *at, n as u32);
            }
        }
    }
    for e in edits {
        if let Edit::Sound { at, to } = e {
            put(&mut head, *at, *to);
        }
    }
    // the game takes 20 bits of a name's number
    ensure!(names.len() <= 1 << 20, "{} names from other files are more than the game takes", names.len());
    let mut out = head;
    let mut lists = vec![groups.len() as u32];
    let mut next = 0;
    for g in &groups {
        lists.extend([next, g.len() as u32]);
        next += g.len() as u32;
    }
    lists.extend(groups.iter().flatten());
    lists.insert(0, 4 * lists.len() as u32);
    out.extend(lists.iter().flat_map(|w| w.to_le_bytes()));
    out.extend_from_slice(&d[s.groups_at.end..s.names_at.start]);
    if !s.names_at.is_empty() {
        out.extend((names.len() as u32).to_le_bytes());
        out.extend(names.iter().flat_map(|p| [p.0, p.1]).flat_map(u32::to_le_bytes));
    }
    out.extend_from_slice(&d[s.names_at.end..]);
    read(&out)?;
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn list(out: &mut Vec<u8>, size: usize, w: &[u32]) {
        out.extend(((w.len() * 4 / size) as u32).to_le_bytes());
        w.iter().for_each(|v| out.extend(v.to_le_bytes()));
    }

    fn sized(out: &mut Vec<u8>, w: &[u32]) {
        out.extend(((w.len() * 4) as u32).to_le_bytes());
        w.iter().for_each(|v| out.extend(v.to_le_bytes()));
    }

    /// A made-up AudioConfig: a whole number, a float, and an item of kind 8 that names a sound and a group.
    fn made() -> Vec<u8> {
        let mut d = AUDIO_CONFIG.to_le_bytes().to_vec();
        sized(&mut d, &[ITEMS, 0, 7, (-5i32) as u32, 2, 0, 1.5f32.to_bits(), 8, 1, 0, u32::MAX]);
        sized(&mut d, &[2, 0, 1, 1, 2, joaat("one"), joaat("two"), 0x1234]);
        sized(&mut d, &[0]);
        // The index is not in the items' order.
        list(&mut d, 8, &[joaat("a_float"), 16, joaat("a_slot"), 28, joaat("a_number"), 4]);
        list(&mut d, 4, &[]);
        list(&mut d, 4, &[]);
        list(&mut d, 4, &[32 + 8, 40 + 8]);
        list(&mut d, 8, &[joaat("a_sound"), 0x82]);
        list(&mut d, 4, &[36 + 8]);
        d
    }

    #[test]
    fn audio_settings_read() {
        let d = made();
        assert!(is(&d));
        let s = read(&d).unwrap();
        assert_eq!((s.kind, s.items.len(), s.groups.len()), ("AudioConfig", 3, 2));
        assert_eq!(s.groups[1], [joaat("two"), 0x1234]);
        assert_eq!((s.items[2].uses.clone(), s.items[2].groups.clone()), (vec![(8, joaat("a_sound"), 0x82)], vec![(4, 1)]));
        let known = ["one", "two", "a_float", "a_slot", "a_number", "a_sound"];
        let find = |h: u32| known.iter().find(|n| joaat(n) == h).map(|n| n.to_string());
        let v: Value = serde_json::from_str(&to_json(&d, &Dict(&find), &Banks::default()).unwrap()).unwrap();
        assert_eq!(v["items"][0]["name"], "a_number");
        assert_eq!(v["items"][0]["value"], -5);
        assert_eq!(v["items"][1]["value"], 1.5);
        assert_eq!(v["items"][2]["uses"][0], serde_json::json!({"at": 8, "name": "a_sound", "in": ["Sounds", "0x80"]}));
        assert_eq!(v["groups"][1][1], "0x00001234");
        assert_eq!(name_table(b"one\0two\0").unwrap(), ["one", "two"]);
        assert!(name_table(b"one").is_err());
    }

    /// The made-up file with one change to its JSON.
    fn edited(change: impl Fn(&mut Value)) -> Result<(Vec<Edit>, Vec<u8>)> {
        let d = made();
        let mut v: Value = serde_json::from_str(&to_json(&d, &Dict(&|_| None), &Banks::default())?)?;
        change(&mut v);
        let e = edits(&d, &v.to_string())?;
        let out = apply(&d, &e)?;
        Ok((e, out))
    }

    #[test]
    fn audio_settings_write_back() {
        let d = made();
        let known = ["one", "two", "a_float", "a_slot", "a_number", "a_sound"];
        let find = |h: u32| known.iter().find(|n| joaat(n) == h).map(|n| n.to_string());
        // with names or without, an unedited one is the same file
        for names in [Dict(&|_| None), Dict(&find)] {
            let e = edits(&d, &to_json(&d, &names, &Banks::default()).unwrap()).unwrap();
            assert_eq!((e.len(), apply(&d, &e).unwrap()), (0, d.clone()));
        }

        // values and bytes: the same size, and nothing else differs
        let (e, out) = edited(|v| { v["items"][0]["value"] = 9.into(); v["items"][1]["value"] = 0.25.into(); }).unwrap();
        assert_eq!((e.len(), out.len()), (2, d.len()));
        let s = read(&out).unwrap();
        assert_eq!((value(s.items[0].data).unwrap(), value(s.items[1].data).unwrap()), ("9".into(), "0.25".into()));
        assert_eq!((0..d.len()).filter(|&i| d[i] != out[i]).all(|i| (20..24).contains(&i) || (32..36).contains(&i)), true);
        let (_, by_data) = edited(|v| v["items"][0]["data"] = "000000000700000009000000".into()).unwrap();
        assert_eq!(value(read(&by_data).unwrap().items[0].data).unwrap(), "9");

        // another name goes after the ones the file has, with the same flags
        let (e, out) = edited(|v| v["items"][2]["uses"][0]["name"] = "b_sound".into()).unwrap();
        assert_eq!(e, [Edit::Name { at: 44, to: joaat("b_sound") }]);
        let s = read(&out).unwrap();
        assert_eq!((out.len(), s.names.clone()), (d.len() + 8, vec![(joaat("a_sound"), 0x82), (joaat("b_sound"), 0x82)]));
        assert_eq!((s.items[2].uses.clone(), s.items[2].groups.clone()), (vec![(8, joaat("b_sound"), 0x82)], vec![(4, 1)]));

        // groups: the names of one, another one, and a new one that is there once for two mods
        let (_, out) = edited(|v| v["groups"][1] = serde_json::json!(["two", "one"])).unwrap();
        let mut both = [joaat("one"), joaat("two")];
        both.sort_unstable();
        assert_eq!(read(&out).unwrap().groups, [vec![joaat("one")], both.to_vec()]);
        assert_eq!(edited(|v| v["groups"][1] = serde_json::json!(["0x00001234", "two"])).unwrap().0, [], "the order says nothing");
        let (_, out) = edited(|v| v["items"][2]["groups"][0]["group"] = 0.into()).unwrap();
        assert_eq!(read(&out).unwrap().items[2].groups, [(4, 0)]);
        let new = |v: &mut Value| { v["groups"].as_array_mut().unwrap().push(serde_json::json!(["three"])); v["items"][2]["groups"][0]["group"] = 2.into(); };
        let (e, out) = edited(new).unwrap();
        let s = read(&out).unwrap();
        assert_eq!((s.groups.len(), s.groups[2].clone(), s.items[2].groups.clone()), (3, vec![joaat("three")], vec![(4, 2)]));
        assert_eq!(apply(&d, &[e.clone(), e].concat()).unwrap(), out);
    }

    /// Two mods that change one item: the bytes of one and the name of the other are both there.
    #[test]
    fn audio_settings_of_two_mods() {
        let d = made();
        let (name, _) = edited(|v| v["items"][2]["uses"][0]["name"] = "b_sound".into()).unwrap();
        let data = Edit::Data { item: 2, to: [8u32, 1, 0, u32::MAX].iter().enumerate().flat_map(|(i, w)| if i == 0 { 0x0508u32 } else { *w }.to_le_bytes()).collect() };
        for both in [[name[0].clone(), data.clone()], [data, name[0].clone()]] {
            let out = apply(&d, &both).unwrap();
            let s = read(&out).unwrap();
            assert_eq!((s.items[2].data[1], s.items[2].uses[0].1, s.items[2].groups[0]), (5, joaat("b_sound"), (4, 1)));
        }
    }

    /// A made-up Sounds file with these sounds of a bank (kind 12), which use a name.
    fn sounds_of(all: &[(&str, u32)]) -> Vec<u8> {
        let mut items = ITEMS.to_le_bytes().to_vec();
        let starts: Vec<u32> = (0..all.len() as u32).map(|n| 4 + 17 * n).collect();
        for (_, id) in all {
            items.extend([12, 0]);
            items.extend(crate::awc::bank_hash("core.test", "hud").to_le_bytes());
            items.extend(id.to_le_bytes());
            items.extend([0, 0, 1, 0, 0, 0, 0]);
        }
        let mut d = SOUNDS.to_le_bytes().to_vec();
        d.extend((items.len() as u32).to_le_bytes());
        d.extend(&items);
        sized(&mut d, &[0]);
        sized(&mut d, &[0]);
        let mut index: Vec<[u32; 2]> = all.iter().zip(&starts).map(|(s, at)| [joaat(s.0), *at]).collect();
        index.sort_by_key(|r| (r[0] as u8, r[0]));
        list(&mut d, 8, &index.concat());
        list(&mut d, 4, &[]);
        list(&mut d, 4, &starts.iter().map(|at| at + 2 + 8).collect::<Vec<_>>());
        list(&mut d, 4, &[]);
        list(&mut d, 8, &[joaat("a_curve"), 0x100]);
        list(&mut d, 4, &starts.iter().map(|at| at + 13 + 8).collect::<Vec<_>>());
        d
    }

    fn one_sound() -> Vec<u8> {
        sounds_of(&[("a_beep", 0x6123_4567)])
    }

    /// The bank and the sound an item plays are in the JSON, and can be others.
    #[test]
    fn a_sound_names_its_bank() {
        let d = one_sound();
        let hud = crate::awc::bank_hash("core.test.rpf", "hud.awc");
        let named = Banks { names: HashMap::from([(hud, "core.test/hud".to_string())]), ..Banks::default() };
        let json = |banks: &Banks| -> Value { serde_json::from_str(&to_json(&d, &Dict(&|_| None), banks).unwrap()).unwrap() };
        let v = json(&named);
        assert_eq!(v["items"][0]["banks"], serde_json::json!([{"at": 2, "bank": "core.test/hud", "sound": "01234567"}]));
        assert_eq!(json(&Banks::default())["items"][0]["banks"][0]["bank"], format!("0x{hud:08X}"));
        let change = |f: &dyn Fn(&mut Value)| { let mut v = v.clone(); f(&mut v["items"][0]); edits(&d, &v.to_string()) };

        // unedited, with the bank's hash, and as vicerpf up to 0.17.0 wrote it: the same file
        assert_eq!(change(&|_| ()).unwrap(), []);
        assert_eq!(edits(&d, &json(&Banks::default()).to_string()).unwrap(), []);
        assert_eq!(change(&|i| { i.as_object_mut().unwrap().remove("banks"); }).unwrap(), []);

        // another bank and sound: the upper bits stay, and only those 8 bytes differ
        let e = change(&|i| { i["banks"][0]["bank"] = "core.other/beeps".into(); i["banks"][0]["sound"] = "my_beep".into(); }).unwrap();
        let out = apply(&d, &e).unwrap();
        let to = (crate::awc::bank_hash("core.other", "beeps"), crate::awc::stream_hash("my_beep") | 0x6000_0000);
        assert_eq!(read(&out).unwrap().items[0].banks, [(2, to.0, Some(to.1))]);
        assert_eq!((out.len(), (0..d.len()).filter(|&i| d[i] != out[i]).all(|i| (14..22).contains(&i))), (d.len(), true));

        // with another mod's bytes of the same item, in either order
        let mut data = d[12..29].to_vec();
        data[1] = 7;
        let data = Edit::Data { item: 0, to: data };
        for both in [[vec![data.clone()], e.clone()].concat(), [e.clone(), vec![data]].concat()] {
            let out = apply(&d, &both).unwrap();
            let s = read(&out).unwrap();
            assert_eq!((s.items[0].data[1], s.items[0].banks.clone()), (7, vec![(2, to.0, Some(to.1))]));
        }

        // the sound by the bytes, as before
        let bytes = |at: usize| v["items"][0]["data"].as_str().unwrap().char_indices().map(|(i, c)| if i == 2 * at + 1 { if c == '1' { '2' } else { '1' } } else { c }).collect::<String>();
        let out = apply(&d, &change(&|i| i["data"] = bytes(6).into()).unwrap()).unwrap();
        assert_ne!(read(&out).unwrap().items[0].banks[0].2, Some(0x6123_4567));
        type Change<'a> = &'a dyn Fn(&mut Value);
        let cases: [(Change, &str); 8] = [
            (&|i| i["banks"][0]["bank"] = "core.test.rpf/00112233445566ff".into(), "write its hash"),
            (&|i| i["data"] = bytes(2).into(), "change it in \"banks\""),
            (&|i| { i["data"] = bytes(6).into(); i["banks"][0]["sound"] = "my_beep".into(); }, "two different things"),
            (&|i| i["banks"][0]["bank"] = "hud".into(), "write it as `pack/bank`"),
            (&|i| i["banks"][0]["sound"] = "".into(), "is not a sound"),
            (&|i| i["banks"][0]["at"] = 3.into(), "\"at\" cannot be changed"),
            (&|i| { i["banks"][0].as_object_mut().unwrap().remove("sound"); }, "\"sound\" is missing"),
            (&|i| i["banks"] = serde_json::json!([]), "names 0 sound banks"),
        ];
        for (n, (f, says)) in cases.iter().enumerate() {
            let e = format!("{:#}", change(f).expect_err(&format!("case {n}")));
            assert!(e.contains(says), "case {n}: {e}");
        }
    }

    /// A bank whose name is not known is found by its sounds, if only one file has them.
    #[test]
    fn a_bank_without_a_name_is_found_by_its_sounds() {
        let d = one_sound();
        let hud = crate::awc::bank_hash("core.test", "hud");
        let json = |names: &[(u32, &str)], files: &[(Option<&str>, &[u32])]| -> Value {
            let banks = Banks {
                names: names.iter().map(|n| (n.0, n.1.to_string())).collect(),
                sounds: files.iter().map(|f| (f.0.map(str::to_string), f.1.to_vec())).collect(),
            };
            let text = to_json(&d, &Dict(&|_| None), &banks).unwrap();
            assert_eq!(edits(&d, &text).unwrap(), []);
            serde_json::from_str(&text).unwrap()
        };
        let (ours, other) = ((Some("core.test.rpf/00112233445566ff"), &[0, 0x0123_4567][..]), (Some("core.test.rpf/aa"), &[5, 6][..]));
        let large = (ours.0, &[0, 0x0123_4567, 6][..]);
        let v = json(&[], &[other, ours]);
        assert_eq!(v["unnamed"], serde_json::json!([{"bank": format!("0x{hud:08X}"), "file": "core.test.rpf/00112233445566ff"}]));
        // no file has it, it is one sound of a larger file, two have it, one of them with a name, only one with a name, and
        // the bank's own name is known
        for (n, v) in [json(&[], &[other]), json(&[], &[large]), json(&[], &[ours, ours]), json(&[], &[(None, ours.1), ours]), json(&[], &[(None, ours.1)]), json(&[(hud, "core.test/hud")], &[ours])].iter().enumerate() {
            assert!(v.get("unnamed").is_none(), "case {n}");
        }
        // two sounds of the larger file are enough, but 0 is not one, and both have to be in it
        let mut s = read(&d).unwrap();
        let banks = Banks { names: HashMap::new(), sounds: vec![(large.0.map(str::to_string), large.1.to_vec())] };
        s.items[0].banks.push((0, hud, Some(0x6000_0000)));
        assert_eq!(banks.files(&s), BTreeMap::new());
        s.items[0].banks.push((0, hud, Some(6)));
        assert_eq!(banks.files(&s), BTreeMap::from([(hud, "core.test.rpf/00112233445566ff")]));
        s.items[0].banks.push((0, hud, Some(7)));
        assert_eq!(banks.files(&s), BTreeMap::new());
    }

    /// A text keeps what lies after it when it stays, and has only zeros after it when it does not.
    #[test]
    fn audio_settings_text() {
        let mut item = vec![3, 0, 0, 0, 0, 0, 0, 0];
        item.extend(b"old\0left");
        item.resize(72, 0);
        assert_eq!(with_value(&item, &"old".into()).unwrap(), item);
        let out = with_value(&item, &"new text".into()).unwrap();
        assert_eq!((out.len(), &out[8..17], out[17..].iter().all(|b| *b == 0)), (72, &b"new text\0"[..], true));
        assert!(with_value(&item, &"x".repeat(63).into()).is_ok());
        assert!(with_value(&item, &"x".repeat(64).into()).is_err());
        assert!(with_value(&item, &"a\0b".into()).is_err());
    }

    #[test]
    fn audio_settings_refused() {
        type Change = fn(&mut Value);
        let cases: [(Change, &str); 24] = [
            (|v| v["type"] = "Sounds".into(), "not AudioConfig settings"),
            (|v| v["extra"] = 1.into(), "\"extra\" is not in the game's file"),
            (|v| { v["items"].as_array_mut().unwrap().pop(); }, "none can be taken out"),
            (|v| v["items"].as_array_mut().unwrap().push(serde_json::json!({"name": "b_slot"})), "items/3 (b_slot): the game's file does not have this item: a new one needs \"like\""),
            (|v| v["items"].as_array_mut().unwrap().push(serde_json::json!({"name": "b_slot", "like": "a_slot"})), "AudioConfig settings cannot have a new item"),
            (|v| v["items"][0]["like"] = "a_slot".into(), "items/0 (0x58548691): an item with \"like\" is a new one"),
            (|v| v["items"].as_array_mut().unwrap().insert(1, serde_json::json!({"name": "b_slot", "like": "a_slot"})), "items/1 (b_slot): an item with \"like\" is a new one: it goes at the end"),
            (|v| { v["groups"].as_array_mut().unwrap().pop(); }, "none can be taken out"),
            (|v| v["groups"].as_array_mut().unwrap().push(serde_json::json!(["three"])), "groups/2: no item uses this new group"),
            (|v| v["groups"][0] = serde_json::json!([]), "groups/0: 0 names"),
            (|v| v["groups"][0] = serde_json::json!(["a", "b", "c"]), "groups/0: 3 names"),
            (|v| v["groups"][0] = serde_json::json!(["0x12"]), "not a hash of 8 digits"),
            (|v| v["items"][0]["name"] = "other".into(), "items/0 (other): the name cannot be changed"),
            (|v| v["items"][0]["kind"] = 1.into(), "the kind cannot be changed"),
            (|v| v["items"][0]["value"] = 1.5.into(), "not a whole number"),
            (|v| v["items"][1]["value"] = 1e39.into(), "not a number the file can hold"),
            (|v| { v["items"][0].as_object_mut().unwrap().remove("value"); }, "\"value\" is missing"),
            (|v| { v["items"][0]["value"] = 1.into(); v["items"][0]["data"] = "000000000700000009000000".into(); }, "two different things"),
            (|v| v["items"][0]["data"] = "00000000".into(), "the data has 4 bytes where the game's has 12"),
            (|v| v["items"][0]["data"] = "010000000700000009000000".into(), "cannot be changed"),
            (|v| v["items"][2]["data"] = "08000000000000000000000000000000".into(), "change it in \"groups\""),
            (|v| v["items"][2]["data"] = "080000000100000000000000fffffff0".into(), "the 4 bytes of the data from byte 12 on cannot be changed: they say that there is no group"),
            (|v| v["items"][2]["uses"][0]["in"] = serde_json::json!(["Music"]), "uses/0: \"in\" cannot be changed"),
            (|v| v["items"][2]["groups"][0]["group"] = 2.into(), "groups/0: 2 is not one of the 2 groups"),
        ];
        for (n, (change, says)) in cases.iter().enumerate() {
            let e = format!("{:#}", edited(change).expect_err(&format!("case {n}")));
            assert!(e.contains(says), "case {n}: {e}");
        }
    }

    #[test]
    fn audio_settings_cut_short() {
        let d = made();
        for n in 0..d.len() {
            assert!(read(&d[..n]).is_err(), "cut at {n}");
        }
        for at in 0..d.len() {
            for v in [0, 1, 0x7F, 0xFF] {
                let mut b = d.clone();
                b[at] = v;
                if read(&b).is_ok() {
                    to_json(&b, &Dict(&|_| None), &Banks::default()).unwrap();
                }
            }
        }
    }

    /// A made-up GameObjects file: two cars of kind 9 with their own hash at 8, two names, a group and a place without one,
    /// and an item of kind 1 between them that ends at an odd place and has its own name64.
    pub(crate) fn cars() -> Vec<u8> {
        let car = |name: &str, parts: [u32; 2], group: u32| -> Vec<u8> { [9, 0xAAAA_AA80, joaat(name), parts[0], group, u32::MAX, parts[1]].iter().flat_map(|w: &u32| w.to_le_bytes()).collect() };
        let short = [&[1, 0][..], &name64("a_thing").to_le_bytes(), &[5; 3]].concat();
        objects(&[("a_car", car("a_car", [0, 1], 0)), ("a_van", car("a_van", [1, 1], 1)), ("a_thing", short)], &[12 + 16, 12 + 20, 40 + 16, 40 + 20], &[12 + 12, 12 + 24, 40 + 12, 40 + 24])
    }

    /// Where the part after the groups of the settings `d` says something, when its one byte does.
    pub(crate) fn after_groups(d: &[u8]) -> usize {
        read(d).unwrap().groups_at.end + 4
    }

    /// A GameObjects file with these items, and the places in them of groups and of names.
    fn objects(items: &[(&str, Vec<u8>)], groups: &[u32], names: &[u32]) -> Vec<u8> {
        let mut data = ITEMS.to_le_bytes().to_vec();
        let mut rows = Vec::new();
        for (name, d) in items {
            rows.push((*name, data.len() as u32));
            data.extend(d);
        }
        let mut d = GAME_OBJECTS.to_le_bytes().to_vec();
        d.extend((data.len() as u32).to_le_bytes());
        d.extend(&data);
        sized(&mut d, &[2, 0, 1, 1, 1, joaat("one"), joaat("two")]);
        sized(&mut d, &[7]);
        rows.sort_by_key(|r| (joaat(r.0) as u8, joaat(r.0)));
        list(&mut d, 8, &rows.iter().flat_map(|r| [joaat(r.0), r.1]).collect::<Vec<_>>());
        rows.sort_by_key(|r| (name64(r.0) as u8, name64(r.0)));
        list(&mut d, 12, &rows.iter().flat_map(|r| [name64(r.0) as u32, (name64(r.0) >> 32) as u32, r.1]).collect::<Vec<_>>());
        list(&mut d, 4, &[]);
        list(&mut d, 4, &[]);
        list(&mut d, 4, groups);
        list(&mut d, 8, &[joaat("engine"), 1, joaat("horn"), 2]);
        list(&mut d, 4, names);
        d
    }

    /// Both indexes of a file are in the game's order and lead to the same places. The name64 of each item, by its place.
    fn indexes(d: &[u8], s: &Settings) -> HashMap<usize, u64> {
        let mut left = &d[s.groups_at.end..];
        part(&mut left).unwrap();
        let rows: Vec<(u32, u32)> = words(records(&mut left, 8).unwrap()).chunks_exact(2).map(|r| (r[0], r[1])).collect();
        assert!(rows.windows(2).all(|w| (w[0].0 as u8, w[0].0) <= (w[1].0 as u8, w[1].0)));
        if !has_name64(s.number) {
            return HashMap::new();
        }
        let long: Vec<(u64, u32)> = words(records(&mut left, 12).unwrap()).chunks_exact(3).map(|r| (r[0] as u64 | (r[1] as u64) << 32, r[2])).collect();
        assert!(long.windows(2).all(|w| (w[0].0 as u8, w[0].0) < (w[1].0 as u8, w[1].0)));
        let places = |mut p: Vec<u32>| { p.sort_unstable(); p };
        assert_eq!(places(rows.iter().map(|r| r.1).collect()), places(long.iter().map(|r| r.1).collect()));
        long.iter().map(|r| (r.1 as usize + PLACE, r.0)).collect()
    }

    /// A file of only new items: each is the item it starts as, with its own name, and it has no more groups and names than those use.
    #[test]
    fn a_file_of_its_own_for_new_items() {
        let odd = cars();
        let mut d = odd.clone();
        let at = read(&odd).unwrap().groups_at.end + 4;
        d[at] = 0;
        let s = read(&d).unwrap();
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        let out = own_file(&d, &[pair("My_Van", "a_van")]).unwrap();
        let g = read(&out).unwrap();
        let (van, new) = (&s.items[1], &g.items[0]);
        assert_eq!((g.items.len(), new.hash, new.at, &new.uses), (1, joaat("my_van"), 4 + PLACE, &van.uses));
        // the van's group is the second of the game's file and the first here, and it names one thing twice
        assert_eq!((&van.groups, &new.groups, &g.groups), (&vec![(16, 1)], &vec![(16, 0)], &vec![s.groups[1].clone()]));
        assert_eq!(g.names, [(joaat("horn"), 2)]);
        assert!(g.kept.contains(&(new.at + 20)), "the place without a group");
        assert_eq!(new.data[8..12], joaat("my_van").to_le_bytes());
        assert_eq!(indexes(&out, &g), HashMap::from([(new.at, name64("my_van"))]));

        // three, of two kinds, and the one that ends at an odd place is not the last
        let out = own_file(&d, &[pair("z_thing", "a_thing"), pair("my_van", "a_van"), pair("my_car", "a_car")]).unwrap();
        let g = read(&out).unwrap();
        assert_eq!(g.items.iter().map(|i| (i.hash, i.at % 4)).collect::<Vec<_>>(), ["z_thing", "my_van", "my_car"].map(|n| (joaat(n), 0)));
        assert_eq!((g.items[0].data[2..10].to_vec(), g.groups.len(), g.names.len()), (name64("z_thing").to_le_bytes().to_vec(), 2, 2));
        assert_eq!((&g.items[1].uses, &g.items[2].uses), (&s.items[1].uses, &s.items[0].uses));
        for (new, old) in [(1, 1), (2, 0)] {
            let names = |s: &Settings, i: usize| s.items[i].groups.iter().map(|g| s.groups[g.1 as usize].clone()).collect::<Vec<_>>();
            assert_eq!(names(&g, new), names(&s, old));
        }
        assert_eq!(indexes(&out, &g).len(), 3);

        for (new, why) in [(vec![], "at least one"), (vec![pair("a_van", "a_car")], "already"), (vec![pair("x", "nothing")], "no settings for nothing"), (vec![pair("x", "a_car"), pair("X", "a_van")], "the same name")] {
            let e = own_file(&d, &new).unwrap_err().to_string();
            assert!(e.contains(why), "{e}");
        }
        // a kind that lies at any place in the game's file starts at a multiple of 4 here too
        let short = |name: &str| (name.to_string(), [&[1, 0][..], &name64(name).to_le_bytes(), &[5; 3]].concat());
        let (a, b) = (short("a_thing"), short("b_thing"));
        let mut any = objects(&[(&a.0, a.1), (&b.0, b.1)], &[], &[]);
        let at = after_groups(&any);
        any[at] = 0;
        assert_eq!(read(&any).unwrap().items.iter().map(|i| i.at % 4).collect::<Vec<_>>(), [0, 1]);
        let out = own_file(&any, &[pair("y_thing", "a_thing"), pair("z_thing", "b_thing")]).unwrap();
        assert_eq!(read(&out).unwrap().items.iter().map(|i| (i.hash, i.at % 4)).collect::<Vec<_>>(), [(joaat("y_thing"), 0), (joaat("z_thing"), 0)]);
        // what is not known does not go along
        assert!(own_file(&odd, &[pair("x", "a_car")]).unwrap_err().to_string().contains("not empty"));
    }

    /// Every vehicle of the game's own file, alone and all together. VICERPF_AUDIO_581 is that file.
    #[test]
    #[ignore = "needs the game's settings of its vehicles (VICERPF_AUDIO_581)"]
    fn own_files_of_the_games_vehicles() {
        let Ok(path) = std::env::var("VICERPF_AUDIO_581") else { return };
        let d = std::fs::read(path).unwrap();
        let s = read(&d).unwrap();
        let names = |s: &Settings, i: &Item| i.groups.iter().map(|g| s.groups[g.1 as usize].clone()).collect::<Vec<_>>();
        let all: Vec<&Item> = s.items.iter().filter(|i| [9u16, 14, 21, 66, 72, 73].contains(&u16::from_le_bytes([i.data[0], i.data[1]]))).collect();
        assert!(all.len() > 300, "{}", all.len());
        let new: Vec<New> = all.iter().enumerate().map(|(n, i)| {
            let name = format!("own_car_{n}");
            New { name: joaat(&name), name64: name64(&name), like: s.items.iter().position(|o| o.at == i.at).unwrap() }
        }).collect();
        for part in new.chunks(60).chain([&new[..1], &new[..]]) {
            let out = only_last(&with_items(&d, &s, part).unwrap().0, part.len()).unwrap();
            let g = read(&out).unwrap();
            assert_eq!(indexes(&out, &g).len(), part.len());
            for (new, n) in g.items.iter().zip(part) {
                let old = &s.items[n.like];
                assert_eq!((new.hash, new.data.len(), &new.uses, names(&g, new)), (n.name, old.data.len(), &old.uses, names(&s, old)));
                // the own name, and nothing else but the numbers of names and groups, differs
                let places: Vec<usize> = new.uses.iter().map(|u| u.0).chain(new.groups.iter().map(|g| g.0)).collect();
                let differ: Vec<usize> = (0..old.data.len()).step_by(4).filter(|o| !places.contains(o) && new.data[*o..*o + 4] != old.data[*o..*o + 4]).collect();
                assert_eq!(differ, [8], "{:08X}", old.hash);
            }
            println!("{} vehicles: {} bytes, {} groups, {} names", part.len(), out.len(), g.groups.len(), g.names.len());
        }
        // five cars have only the name of another item, and so has a copy of them
        for (n, like) in ["airmule", "train", "metrotrain2", "metromule", "traincar2"].into_iter().enumerate() {
            let out = own_file(&d, &[("own_car".to_string(), like.to_string())]).unwrap();
            let (g, old) = (read(&out).unwrap(), s.items.iter().find(|i| i.hash == joaat(like)).unwrap());
            let new = &g.items[0];
            assert_eq!((g.items.len(), new.hash, new.data.len(), &new.uses), (1, joaat("own_car"), 8, &old.uses), "{like}");
            assert_eq!((&new.data[..4], new.uses.len(), g.names.len()), (&[218, 0, 0, 0][..], 1, 1), "{like}");
            println!("{n} {like}: {:08X}", new.uses[0].1);
        }
    }

    /// A new item starts as a copy of another: its data, names, groups and places, with its own name in it and in both indexes.
    #[test]
    fn a_new_item_starts_as_another() {
        let d = cars();
        let s = read(&d).unwrap();
        let json: Value = serde_json::from_str(&to_json(&d, &Dict(&|_| None), &Banks::default()).unwrap()).unwrap();
        let add = |new: &[Value], groups: &[Value]| {
            let mut v = json.clone();
            v["items"].as_array_mut().unwrap().extend(new.iter().cloned());
            v["groups"].as_array_mut().unwrap().extend(groups.iter().cloned());
            edits(&d, &v.to_string())
        };
        let mine = serde_json::json!({"name": "My_Car", "like": "a_car"});
        let e = add(&[mine.clone()], &[]).unwrap();
        let out = apply(&d, &e).unwrap();
        let g = read(&out).unwrap();
        // the last item of the file ends at an odd place, so it gets zeros after it; the rest is as it was
        assert_eq!((g.items.len(), g.items[2].data), (4, &[s.items[2].data, &[0, 0, 0]].concat()[..]));
        for n in 0..2 {
            assert_eq!((g.items[n].hash, g.items[n].at, g.items[n].data, &g.items[n].uses, &g.items[n].groups), (s.items[n].hash, s.items[n].at, s.items[n].data, &s.items[n].uses, &s.items[n].groups));
        }
        assert_eq!((&g.groups, &g.names, g.kept.len()), (&s.groups, &s.names, 3));
        let (car, new) = (&s.items[0], &g.items[3]);
        assert_eq!((new.hash, new.at % 4, &new.uses, &new.groups), (joaat("my_car"), 0, &car.uses, &car.groups));
        assert!(g.kept.contains(&(new.at + 20)), "the place without a group");
        let mut data = car.data.to_vec();
        data[8..12].copy_from_slice(&joaat("my_car").to_le_bytes());
        assert_eq!(new.data, data);
        assert_eq!(indexes(&out, &g), indexes(&d, &s).into_iter().chain([(new.at, name64("my_car"))]).collect());
        // the file it makes writes back too, and the name64 in an item is its own
        assert_eq!(edits(&out, &to_json(&out, &Dict(&|_| None), &Banks::default()).unwrap()).unwrap(), []);
        let out = apply(&d, &add(&[serde_json::json!({"name": "b_thing", "like": "a_thing"})], &[]).unwrap()).unwrap();
        assert_eq!(read(&out).unwrap().items[3].data, [&[1, 0][..], &name64("b_thing").to_le_bytes(), &[5; 3]].concat());

        // with changes: another name, no other of the file's, a new group, and bytes that still have the first item's name
        let mut data = car.data.to_vec();
        data[4] = 0x81;
        let changed = serde_json::json!({"name": "my_car", "like": "a_car", "data": data.iter().map(|b| format!("{b:02x}")).collect::<String>(),
            "uses": [{"at": 12, "name": "my_engine", "in": ["GameObjects"]}, {"at": 24, "name": "horn", "in": ["Sounds"]}], "groups": [{"at": 16, "group": 2}]});
        let other = serde_json::json!({"name": "my_van", "like": "a_van"});
        let e = add(&[other, changed.clone()], &[serde_json::json!(["three"])]).unwrap();
        let out = apply(&d, &e).unwrap();
        let g = read(&out).unwrap();
        let new = &g.items[4];
        data[8..12].copy_from_slice(&joaat("my_car").to_le_bytes());
        assert_eq!((new.data[..12].to_vec(), new.uses.clone(), new.groups.clone()), (data[..12].to_vec(), vec![(12, joaat("my_engine"), 1), (24, joaat("horn"), 2)], vec![(16, 2)]));
        assert_eq!((g.groups[2].clone(), g.items[3].uses.clone(), g.items[0].uses.clone()), (vec![joaat("three")], s.items[1].uses.clone(), car.uses.clone()));
        indexes(&out, &g);

        // two mods: one new item each, or the same one with a change each, beside a change to the item it starts as
        let first = add(&[mine], &[]).unwrap();
        assert_eq!(read(&apply(&d, &[first.clone(), add(&[serde_json::json!({"name": "her_car", "like": "a_car"})], &[]).unwrap()].concat()).unwrap()).unwrap().items.len(), 5);
        let stock = vec![Edit::Name { at: s.items[0].at + 12, to: joaat("other") }];
        for all in [[first.clone(), e.clone(), stock.clone()].concat(), [stock, e, first].concat()] {
            let out = apply(&d, &all).unwrap();
            let g = read(&out).unwrap();
            assert_eq!((g.items.len(), g.items[0].uses[0].1), (5, joaat("other")));
            let new = g.items.iter().find(|i| i.hash == joaat("my_car")).unwrap();
            assert_eq!((new.uses[0].1, new.data[4]), (joaat("my_engine"), 0x81));
        }
        let clash = add(&[serde_json::json!({"name": "my_car", "like": "a_van"})], &[]).unwrap();
        let clash = [clash, add(&[changed], &[serde_json::json!(["three"])]).unwrap()].concat();
        assert!(format!("{:#}", apply(&d, &clash).unwrap_err()).contains("is there twice"));

        let cases = [
            (serde_json::json!({"name": "a_van", "like": "a_car"}), "there already is an item with this name"),
            (serde_json::json!({"name": "my_car", "like": "no_car"}), "\"like\": the file has no item \"no_car\""),
            (serde_json::json!({"name": "0x12345678", "like": "a_car"}), "a hash is not enough"),
            (serde_json::json!({"like": "a_car"}), "is not a name"),
            (serde_json::json!({"name": "my_car", "like": "a_car", "kind": 8}), "the kind cannot be changed"),
            (serde_json::json!({"name": "my_car", "like": "a_car", "extra": 8}), "\"extra\" is not in the game's file"),
            (serde_json::json!({"name": "my_car", "like": "a_car", "data": "09"}), "the data has 1 bytes"),
            (serde_json::json!({"name": "my_car", "like": "a_car", "data": "090000008"}), "pairs of hex digits"),
        ];
        for (n, (new, says)) in cases.into_iter().enumerate() {
            let e = format!("{:#}", add(&[new], &[]).expect_err(&format!("case {n}")));
            assert!(e.contains(says) && e.contains("items/3"), "case {n}: {e}");
        }
        let mut data = car.data.to_vec();
        data[8] ^= 1;
        let e = add(&[serde_json::json!({"name": "my_car", "like": "a_car", "data": data.iter().map(|b| format!("{b:02x}")).collect::<String>()})], &[]).unwrap_err();
        assert!(format!("{e:#}").contains("where the item has its own name"), "{e:#}");
        // a byte of the name that both items share is a part of it too: a_car and car_1729 end in 0x90
        let same = serde_json::json!({"name": "car_1729", "like": "a_car"});
        assert_eq!(joaat("a_car") >> 24, joaat("car_1729") >> 24);
        for (at, good) in [(8, false), (11, false), (5, true)] {
            let mut data = car.data.to_vec();
            data[at] ^= 1;
            let mut new = same.clone();
            new["data"] = data.iter().map(|b| format!("{b:02x}")).collect::<String>().into();
            assert_eq!(add(&[new], &[]).is_ok(), good, "byte {at}");
        }
    }

    /// Zeros in front of a new item are no part of the one before it, which can have its own `data`. In one mod or in two.
    #[test]
    fn a_new_item_after_a_short_one() {
        let d = cars();
        let s = read(&d).unwrap();
        let json: Value = serde_json::from_str(&to_json(&d, &Dict(&|_| None), &Banks::default()).unwrap()).unwrap();
        let add = |new: &[&Value]| {
            let mut v = json.clone();
            v["items"].as_array_mut().unwrap().extend(new.iter().map(|n| (*n).clone()));
            edits(&d, &v.to_string()).unwrap()
        };
        let mut data = s.items[2].data.to_vec();
        data[12] = 6;
        let thing = serde_json::json!({"name": "b_thing", "like": "a_thing", "data": data.iter().map(|b| format!("{b:02x}")).collect::<String>()});
        let car = serde_json::json!({"name": "my_car", "like": "a_car"});
        data[2..10].copy_from_slice(&name64("b_thing").to_le_bytes());
        for all in [add(&[&thing, &car]), add(&[&car, &thing]), [add(&[&thing]), add(&[&car])].concat(), [add(&[&car]), add(&[&thing])].concat()] {
            let out = apply(&d, &all).unwrap();
            let g = read(&out).unwrap();
            let find = |name: &str| g.items.iter().find(|i| i.hash == joaat(name)).unwrap();
            let (thing, car) = (find("b_thing"), find("my_car"));
            assert!(g.items.len() == 5 && thing.data.starts_with(&data) && thing.data[data.len()..].iter().all(|b| *b == 0), "{:?}", thing.data);
            assert_eq!((car.at % 4, car.data.len(), &car.uses), (0, 28, &s.items[0].uses));
            indexes(&out, &g);
        }
    }

    /// The kind of a GameObjects item is two bytes. A kind that always lies at multiples of 8 does so in a copy too.
    #[test]
    fn a_new_item_is_of_two_bytes_kind() {
        let item = |kind: u32, words: &[u32]| -> Vec<u8> { [&[kind, 7][..], words].concat().iter().flat_map(|w| w.to_le_bytes()).collect() };
        let d = objects(&[("a_boat", item(0x15, &[joaat("a_boat")])), ("a_zone", item(0xE6, &[1, 2])), ("a_one", item(0x115, &[1])), ("a_two", item(0x115, &[2])), ("a_three", item(0x115, &[3]))], &[], &[]);
        let s = read(&d).unwrap();
        let mut v: Value = serde_json::from_str(&to_json(&d, &Dict(&|_| None), &Banks::default()).unwrap()).unwrap();
        for (name, like) in [("my_zone", "a_zone"), ("my_boat", "a_boat"), ("her_zone", "a_zone")] {
            v["items"].as_array_mut().unwrap().push(serde_json::json!({"name": name, "like": like}));
        }
        let out = apply(&d, &edits(&d, &v.to_string()).unwrap()).unwrap();
        let g = read(&out).unwrap();
        assert_eq!((s.items[1].at, g.items.len()), (24, 8));
        assert_eq!((g.items[5].at % 8, g.items[6].at % 4, g.items[7].at % 8), (0, 0, 0));
        assert_eq!((g.items[5].data, g.items[7].data), (s.items[1].data, s.items[1].data));
        assert_eq!(g.items[6].data[..12], item(0x15, &[joaat("my_boat")])[..]);
        // one of the other kind with the same first byte is no way to change it
        v["items"][6]["data"] = item(0x115, &[joaat("my_boat")]).iter().map(|b| format!("{b:02x}")).collect::<String>().into();
        let e = format!("{:#}", edits(&d, &v.to_string()).unwrap_err());
        assert!(e.contains("items/6 (my_boat)") && e.contains("say what the item is"), "{e}");
    }

    /// An item can hold the hash of its own name by chance. A copy gets its new one only where most items of the kind have theirs.
    #[test]
    fn a_new_item_keeps_a_chance_hash() {
        let item = |kind: u32, word: u32| -> Vec<u8> { [kind, word].iter().flat_map(|w| w.to_le_bytes()).collect() };
        let d = objects(&[
            ("a_door", item(0x20, joaat("a_door"))), ("b_door", item(0x20, 1)), ("c_door", item(0x20, 2)),
            ("a_lamp", item(0x21, joaat("a_lamp"))), ("b_lamp", item(0x21, joaat("b_lamp"))), ("c_lamp", item(0x21, 3)),
        ], &[], &[]);
        let mut v: Value = serde_json::from_str(&to_json(&d, &Dict(&|_| None), &Banks::default()).unwrap()).unwrap();
        v["items"].as_array_mut().unwrap().extend([serde_json::json!({"name": "my_door", "like": "a_door"}), serde_json::json!({"name": "my_lamp", "like": "a_lamp"})]);
        let out = apply(&d, &edits(&d, &v.to_string()).unwrap()).unwrap();
        let g = read(&out).unwrap();
        assert_eq!((g.items[6].hash, g.items[6].data), (joaat("my_door"), &item(0x20, joaat("a_door"))[..]));
        assert_eq!((g.items[7].hash, g.items[7].data), (joaat("my_lamp"), &item(0x21, joaat("my_lamp"))[..]));
    }

    /// The id of a sound in its bank can be the hash of the item's name. A new item still plays the same sound.
    #[test]
    fn a_new_sound_plays_the_same_one() {
        for rest in [[5, 6], [joaat("b_beep"), joaat("c_beep")]] {
            new_sound(&sounds_of(&[("a_beep", joaat("a_beep")), ("b_beep", rest[0]), ("c_beep", rest[1])]));
        }
    }

    fn new_sound(d: &[u8]) {
        let mut v: Value = serde_json::from_str(&to_json(d, &Dict(&|_| None), &Banks::default()).unwrap()).unwrap();
        v["items"].as_array_mut().unwrap().push(serde_json::json!({"name": "0x00C0FFEE", "like": "a_beep"}));
        let out = apply(d, &edits(d, &v.to_string()).unwrap()).unwrap();
        let g = read(&out).unwrap();
        let (old, new) = (&g.items[0], &g.items[3]);
        assert_eq!((new.hash, new.data, &new.banks, &new.uses), (0x00C0_FFEE, old.data, &old.banks, &old.uses));
        assert_eq!((new.banks.len(), new.banks[0].2, g.kept.len()), (1, Some(joaat("a_beep")), 4));
        indexes(&out, &g);
        // and another one if it says so
        v["items"][3]["banks"] = serde_json::json!([{"at": 2, "bank": "core.other/beeps", "sound": "my_beep"}]);
        let out = apply(d, &edits(d, &v.to_string()).unwrap()).unwrap();
        let g = read(&out).unwrap();
        assert_eq!((g.items[3].banks[0].1, g.items[0].banks[0].1), (crate::awc::bank_hash("core.other", "beeps"), crate::awc::bank_hash("core.test", "hud")));
    }

    /// Adds a copy of one item of each kind to a game file. All that was there stays. A copy differs from its first item only at that
    /// one's own name, and always where every item of the kind has its own. How many copies.
    fn add_all(d: &[u8], s: &Settings) -> usize {
        let mut v: Value = serde_json::from_str(&to_json(d, &Dict(&|_| None), &Banks::default()).unwrap()).unwrap();
        let once: HashMap<u32, usize> = s.items.iter().fold(HashMap::new(), |mut m, i| { *m.entry(i.hash).or_default() += 1; m });
        let mut kinds = BTreeMap::new();
        for (n, i) in s.items.iter().enumerate().filter(|i| once[&i.1.hash] == 1) {
            kinds.entry(kind(s.number, i.data).to_vec()).or_insert(n);
        }
        let ours = |kind: &[u8]| format!("our_item_{}", kind.iter().map(|b| format!("{b:02x}")).collect::<String>());
        for (kind, n) in &kinds {
            v["items"].as_array_mut().unwrap().push(serde_json::json!({"name": ours(kind), "like": format!("0x{:08X}", s.items[*n].hash)}));
        }
        let out = apply(d, &edits(d, &v.to_string()).unwrap()).unwrap();
        let g = read(&out).unwrap();
        assert_eq!((g.items.len(), &g.groups, &g.names), (s.items.len() + kinds.len(), &s.groups, &s.names));
        for (n, (a, b)) in s.items.iter().zip(&g.items).enumerate() {
            let last = n + 1 == s.items.len();
            assert!((a.hash, a.at, &a.uses, &a.groups, &a.banks) == (b.hash, b.at, &b.uses, &b.groups, &b.banks) && (a.data == b.data || last && b.data.starts_with(a.data) && b.data.len() < a.data.len() + 8), "item {n}");
        }
        let (old, new) = (indexes(d, s), indexes(&out, &g));
        for ((kind, n), b) in kinds.iter().zip(&g.items[s.items.len()..]) {
            let a = &s.items[*n];
            assert_eq!((b.hash, &b.uses, &b.groups, &b.banks), (joaat(&ours(kind)), &a.uses, &a.groups, &a.banks));
            // where the names of the two are in them, each as its bytes
            let (long, name) = (old.get(&a.at).map(|h| h.to_le_bytes()), name64(&ours(kind)).to_le_bytes());
            let at = |o: usize, a_name: &[u8], b_name: &[u8]| a.data.get(o..o + a_name.len()) == Some(a_name) && b.data[o..o + a_name.len()] == *b_name;
            let named = |o: usize| at(o, &a.hash.to_le_bytes(), &b.hash.to_le_bytes()) || long.is_some_and(|l| at(o, &l, &name));
            for o in (0..a.data.len()).filter(|&o| a.data[o] != b.data[o]) {
                assert!((o.saturating_sub(7)..=o).any(|p| named(p) && (o < p + 4 || long.is_some_and(|l| at(p, &l, &name)))), "kind {kind:02x?}: byte {o}");
            }
            assert!(b.data[a.data.len()..].iter().all(|b| *b == 0) && b.data.len() < a.data.len() + 8, "kind {kind:02x?}: the length");
            let all: Vec<&Item> = s.items.iter().filter(|i| i.data.starts_with(kind)).collect();
            for o in (0..a.data.len()).filter(|&o| s.number != SOUNDS && all.iter().all(|i| i.data.get(o..o + 4) == Some(&i.hash.to_le_bytes()[..]))) {
                assert!(named(o), "kind {kind:02x?} keeps the old name at {o}");
            }
            assert!([8, 4].into_iter().all(|step| b.at % step == 0 || all.iter().any(|i| i.at % step != 0)), "kind {kind:02x?} lies at {}", b.at);
            let kept = |s: &Settings, i: &Item| s.kept.range(i.at..i.at + a.data.len()).map(|p| p - i.at).collect::<Vec<_>>();
            assert_eq!(kept(&g, b), kept(s, a), "kind {kind:02x?}");
        }
        assert!(old.iter().all(|r| new[r.0] == *r.1));
        assert!(g.items[s.items.len()..].iter().zip(kinds.keys()).all(|(i, kind)| new.is_empty() || new[&i.at] == name64(&ours(kind))));
        kinds.len()
    }

    /// Changes a value, a name, a group's number, a group and a bank's sound of a game file and reads them back. How many of each were there.
    fn change_all(d: &[u8], s: &Settings) -> [usize; 5] {
        let mut v: Value = serde_json::from_str(&to_json(d, &Dict(&|_| None), &Banks::default()).unwrap()).unwrap();
        let config = s.number == AUDIO_CONFIG;
        let number = s.items.iter().position(|i| config && i.data[0] < 2 && value(i.data).is_some());
        let user = s.items.iter().rposition(|i| !i.uses.is_empty());
        let grouped = s.items.iter().position(|i| !i.groups.is_empty());
        if let Some(n) = number {
            v["items"][n]["value"] = 77.into();
        }
        if let Some(n) = user {
            v["items"][n]["uses"][0]["name"] = "a_name_of_ours".into();
        }
        if let Some(n) = grouped {
            v["groups"].as_array_mut().unwrap().push(serde_json::json!(["a_new_group"]));
            v["items"][n]["groups"][0]["group"] = s.groups.len().into();
        }
        let player = s.items.iter().rposition(|i| i.banks.iter().any(|b| b.2.is_some()));
        if let Some(n) = player {
            v["items"][n]["banks"][0]["bank"] = "a/b".into();
            v["items"][n]["banks"][0]["sound"] = "a_name_of_ours".into();
        }
        if !s.groups.is_empty() {
            v["groups"][0][0] = "a_name_of_ours".into();
        }
        let out = apply(d, &edits(d, &v.to_string()).unwrap()).unwrap();
        let new = read(&out).unwrap();
        let ours = joaat("a_name_of_ours");
        assert_eq!(new.items.len(), s.items.len());
        for (n, (a, b)) in s.items.iter().zip(&new.items).enumerate() {
            assert!(Some(n) == player || Some(n) == number || Some(n) == user || Some(n) == grouped || (a.data == b.data && a.uses == b.uses && a.groups == b.groups), "item {n}");
        }
        assert!(number.is_none_or(|n| value(new.items[n].data).unwrap() == "77"));
        assert!(user.is_none_or(|n| new.items[n].uses[0].1 == ours && new.items[n].uses[1..] == s.items[n].uses[1..]));
        assert!(grouped.is_none_or(|n| new.items[n].groups[0].1 as usize == s.groups.len() && new.groups[s.groups.len()] == [joaat("a_new_group")]));
        assert!(s.groups.is_empty() || new.groups[0].contains(&ours) && new.groups[1..s.groups.len()] == s.groups[1..]);
        assert!(player.is_none_or(|n| { let b = new.items[n].banks[0]; b.1 == crate::awc::bank_hash("a", "b") && b.2.unwrap() & SOUND_ID == ours & SOUND_ID }));
        [number.is_some(), user.is_some(), grouped.is_some(), !s.groups.is_empty(), player.is_some()].map(usize::from)
    }

    /// Every audio settings file of the game reads, and its JSON is JSON with every item. An unedited one gives the same bytes. The AudioConfig items that
    /// have a name table are in its order.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn game_audio_settings() {
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        // the archives are found by their names
        ctx.names = vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap();
        let (mut files, mut items, mut tables, mut added, mut written) = (0, 0, 0, 0, [0; 5]);
        for a in ctx.archives(&dir).unwrap().iter().filter(|a| a.label.ends_with(".metadata.rpf")) {
            let mut configs: Vec<Vec<u32>> = Vec::new();
            let mut names: Vec<Vec<u8>> = Vec::new();
            for e0 in a.entries.iter().filter(|e| !a.is_archive(e)) {
                let d = a.read(&ctx.exe, e0).unwrap();
                if is(&d) {
                    let s = read(&d).unwrap_or_else(|err| panic!("{}/{}: {err:#}", a.label, ctx.name(e0)));
                    let v: Value = serde_json::from_str(&to_json(&d, &Dict(&|_| None), &Banks::default()).unwrap()).unwrap();
                    assert_eq!((v["items"].as_array().unwrap().len(), v["groups"].as_array().unwrap().len()), (s.items.len(), s.groups.len()));
                    println!("{}/{}: {} {}", a.label, ctx.name(e0), s.kind, s.items.len());
                    files += 1;
                    items += s.items.len();
                    let e = edits(&d, &to_json(&d, &Dict(&|_| None), &Banks::default()).unwrap()).unwrap();
                    assert!(e.is_empty() && apply(&d, &e).unwrap() == d, "{}/{}: not the same bytes", a.label, ctx.name(e0));
                    if s.number != AUDIO_CONFIG && !s.items.is_empty() {
                        added += add_all(&d, &s);
                    }
                    change_all(&d, &s).iter().zip(&mut written).for_each(|(n, all)| *all += n);
                    if s.number == AUDIO_CONFIG {
                        configs.push(s.items.iter().map(|i| i.hash).collect());
                    }
                } else if is_name_table(&d) {
                    names.push(d);
                }
            }
            for d in &names {
                let hashes: Vec<u32> = name_table(d).unwrap().iter().map(|n| joaat(n)).collect();
                assert!(configs.contains(&hashes), "a name table of {} names no settings", a.label);
                tables += 1;
            }
        }
        println!("audio settings: PASS {files} files, {items} items, {tables} name tables, written {written:?}, new items {added}");
        assert!(written.iter().all(|n| *n > 0) && added > 100, "{written:?} {added}");
        assert_eq!((files, items, tables), (34, 724_619, 2));
    }

    /// List B holds the hashes of sound banks, kind 12 of Sounds is one sound of a bank and kind 49 a set of
    /// sounds by name, in every file of the game.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn sounds_name_their_banks() {
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        ctx.names = vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap();
        let all = ctx.archives(&dir).unwrap();
        let mut banks: HashMap<u32, BTreeSet<u32>> = HashMap::new();
        // the same banks with no names, to see that the sounds alone find the right one
        let mut nameless = Banks::default();
        for a in &all {
            let pack = a.label.rsplit('/').next().unwrap();
            for e in &a.entries {
                if let Some(sounds) = crate::awc::sounds_in(a, e) {
                    nameless.sounds.push((Some(format!("{pack}/{}", ctx.name(e))), sounds.clone()));
                    banks.entry(crate::awc::bank_hash(pack, &ctx.name(e))).or_default().extend(sounds);
                }
            }
        }
        println!("{} banks", banks.len());
        let (mut right, mut wrong, mut unnamed) = (0, 0, 0);
        let mut c: std::collections::BTreeMap<(u32, u8, &str), usize> = Default::default();
        for a in all.iter().filter(|a| a.label.ends_with(".metadata.rpf")) {
            for e in a.entries.iter().filter(|e| !a.is_archive(e)) {
                let d = a.read(&ctx.exe, e).unwrap();
                if !is(&d) {
                    continue;
                }
                let s = read(&d).unwrap();
                for (bank, file) in nameless.files(&s) {
                    let (pack, name) = file.split_once('/').unwrap();
                    if name.ends_with(".awc") {
                        *(if crate::awc::bank_hash(pack, name) == bank { &mut right } else { &mut wrong }) += 1;
                    } else {
                        unnamed += 1;
                    }
                }
                let mut n = |k: u8, what: &'static str| *c.entry((s.number, k, what)).or_default() += 1;
                for &p in s.kept.iter().filter(|&&p| u32_at(&d, p).unwrap() != u32::MAX) {
                    let i = &s.items[s.items.partition_point(|i| i.at <= p) - 1];
                    let (k, o, bank) = (i.data[0], p - i.at, u32_at(&d, p).unwrap());
                    n(k, "places");
                    match (banks.get(&bank), u32_at(i.data, o + 4)) {
                        (None, _) => n(k, "bank not in the names"),
                        (Some(b), Ok(id)) if b.contains(&(id & 0x1FFF_FFFF)) => n(k, "bank and sound"),
                        _ => n(k, if s.number == 166 { "bank without the sound" } else { "bank" }),
                    }
                    if (s.number, k) == (166, 12) {
                        // u32 bank, u32 sound, u16 0, u8 count, the pairs
                        let t = &i.data[o + 8..];
                        assert_eq!(t[..2], [0, 0]);
                        let end = 3 + 4 * t[2] as usize;
                        assert!(t[end..].iter().all(|b| *b == 0));
                        assert!(i.uses.iter().map(|u| u.0).filter(|u| *u > o).eq((3..end).step_by(4).map(|x| o + 8 + x)));
                        assert_eq!(i.data[1] == 0, o == 2);
                        n(k, if o == 2 { "short" } else { "with a header" });
                        if t.len() > end {
                            n(k, "zeros after it");
                        }
                    }
                }
                for i in s.items.iter().filter(|_| s.number == 166) {
                    n(i.data[0], "items");
                    if i.data[0] == 12 && s.kept.range(i.at..i.at + i.data.len()).next().is_none() {
                        // -1 for the bank and 0 for the sound
                        assert!(i.data.windows(8).any(|w| w == [0xFF, 0xFF, 0xFF, 0xFF, 0, 0, 0, 0]));
                        n(12, "no bank");
                    }
                    if i.data[0] == 49 {
                        // u32 flags, u16 count, then the sounds: u32 name, u32 pair, u32 group
                        let m = i.data[5] as usize | (i.data[6] as usize) << 8;
                        assert_eq!((i.data.len(), &i.data[1..5]), (7 + 12 * m, &[0xAA; 4][..]));
                        assert!(i.uses.iter().map(|u| (u.0, u.2)).eq((0..m).map(|x| (11 + 12 * x, 2))));
                        let names: Vec<u32> = (0..m).map(|x| u32_at(i.data, 7 + 12 * x).unwrap()).collect();
                        assert!(names.windows(2).all(|w| w[0] <= w[1]));
                        names.iter().for_each(|_| n(49, "sounds"));
                        i.groups.iter().for_each(|_| n(49, "groups"));
                        if names.windows(2).any(|w| w[0] == w[1]) {
                            n(49, "a name twice");
                        }
                    }
                }
            }
        }
        c.iter().for_each(|x| println!("{x:?}"));
        println!("banks found by their sounds: {right} with a name, {wrong} wrong, and {unnamed} without");
        // the one is a bank that is not in the game, with one sound that a file of one sound has too
        assert!(right > 3000 && wrong <= 1);
        let count = |what: &[(u32, u8, &'static str)]| what.iter().map(|k| c.get(k).copied().unwrap_or(0)).collect::<Vec<_>>();
        assert_eq!(count(&[(18, 2, "places"), (166, 12, "items"), (166, 12, "places"), (166, 12, "no bank"), (166, 12, "zeros after it")]), [64_624, 52_990, 52_979, 11, 3]);
        assert_eq!(count(&[(166, 49, "items"), (166, 49, "sounds"), (166, 49, "groups"), (166, 49, "a name twice")]), [12_718, 54_760, 22_418, 4]);
        // How many banks are found depends on the name list.
        let all = |what: &str| c.iter().filter(|(k, _)| k.0 == 166 && k.2 == what).map(|(_, n)| n).sum::<usize>();
        assert!(all("bank and sound") > 500 * all("bank without the sound") && all("bank and sound") > 10_000);
        assert!(count(&[(18, 2, "bank")])[0] > 50_000);
    }
}
