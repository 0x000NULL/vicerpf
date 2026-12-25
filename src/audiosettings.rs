//! Audio settings (`.dat166.rel` and its kind): what the game's sounds, music, mixers and sound tables are made of. A
//! file is a run of items, an index of their names and lists of the places in them that name something else. The layout
//! is in docs/FORMAT.md ("Audio settings"). Read only.

use crate::clip::{f32_at, u32_at};
use crate::psin::Dict;
use anyhow::{ensure, Context, Result};
use serde_json::Value;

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
    pub data: &'a [u8],
    /// The names in it: offset in the item, name and flags.
    pub uses: Vec<(usize, u32, u32)>,
    /// The groups in it: offset in the item and number.
    pub groups: Vec<(usize, u32)>,
}

pub struct Settings<'a> {
    pub number: u32,
    pub kind: &'static str,
    /// In the order they lie in the file.
    pub items: Vec<Item<'a>>,
    pub groups: Vec<Vec<u32>>,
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
    let groups = read_groups(part(&mut left)?)?;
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
        .map(|(i, &(at, hash))| Item { hash, data: &data[at..index.get(i + 1).map_or(data.len(), |n| n.0)], uses: vec![], groups: vec![] })
        .collect();

    // Each place of a list: the item it is in, the offset there and the word it holds.
    let held = |place: u32| -> Result<(usize, usize, u32)> {
        let at = (place as usize).checked_sub(PLACE).with_context(|| format!("place {place} lies before the items"))?;
        let i = index.partition_point(|x| x.0 <= at).checked_sub(1).with_context(|| format!("place {place} is in no item"))?;
        ensure!(at + 4 <= index.get(i + 1).map_or(data.len(), |n| n.0), "place {place} runs past its item");
        Ok((i, at - index[i].0, u32_at(data, at)?))
    };
    for _ in 0..2 {
        for p in words(records(&mut left, 4)?) {
            held(p)?;
        }
    }
    if version >= 4 {
        for p in words(records(&mut left, 4)?) {
            let (i, at, group) = held(p)?;
            if group != u32::MAX {
                ensure!((group as usize) < groups.len(), "item {i} uses group {group} of {}", groups.len());
                items[i].groups.push((at, group));
            }
        }
    }
    if version >= 7 {
        let names = words(records(&mut left, 8)?);
        for p in words(records(&mut left, 4)?) {
            let (i, at, n) = held(p)?;
            let name = names.chunks_exact(2).nth(n as usize).with_context(|| format!("item {i} uses name {n} of {}", names.len() / 2))?;
            items[i].uses.push((at, name[0], name[1]));
        }
    }
    ensure!(left.is_empty(), "{} bytes after the end", left.len());
    Ok(Settings { number, kind, items, groups })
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

pub fn to_json(d: &[u8], names: &Dict) -> Result<String> {
    let s = read(d)?;
    let mut out = format!("{{\n\"type\": {},\n\"number\": {},\n\"items\": [", quoted(s.kind), s.number);
    for (n, i) in s.items.iter().enumerate() {
        out += if n == 0 { "\n  " } else { ",\n  " };
        out += &format!("{{\"name\": {}, \"kind\": {}", named(names, i.hash), i.data[0]);
        if let Some(v) = value(i.data).filter(|_| s.number == AUDIO_CONFIG) {
            out += &format!(", \"value\": {v}");
        }
        if !i.uses.is_empty() {
            let uses: Vec<String> = i
                .uses
                .iter()
                .map(|&(at, hash, flags)| {
                    let mut kinds: Vec<String> = WHERE.iter().filter(|w| flags & w.0 != 0).map(|w| quoted(w.1)).collect();
                    let rest = WHERE.iter().fold(flags, |f, w| f & !w.0);
                    if rest != 0 {
                        kinds.push(quoted(&format!("0x{rest:X}")));
                    }
                    format!("{{\"at\": {at}, \"name\": {}, \"in\": [{}]}}", named(names, hash), kinds.join(", "))
                })
                .collect();
            out += &format!(", \"uses\": [{}]", uses.join(", "));
        }
        if !i.groups.is_empty() {
            let groups: Vec<String> = i.groups.iter().map(|&(at, g)| format!("{{\"at\": {at}, \"group\": {g}}}")).collect();
            out += &format!(", \"groups\": [{}]", groups.join(", "));
        }
        out += ", \"data\": \"";
        for b in i.data {
            for d in [b >> 4, b & 15] {
                out.push(char::from_digit(d as u32, 16).unwrap());
            }
        }
        out += "\"}";
    }
    out += "\n],\n\"groups\": [";
    for (n, g) in s.groups.iter().enumerate() {
        out += if n == 0 { "\n  " } else { ",\n  " };
        out += &format!("[{}]", g.iter().map(|&h| named(names, h)).collect::<Vec<_>>().join(", "));
    }
    out += "\n]\n}\n";
    if s.items.is_empty() && s.groups.is_empty() {
        out = out.replace("[\n]", "[]");
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vicerpf_core::hash::joaat;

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
        let v: Value = serde_json::from_str(&to_json(&d, &Dict(&find)).unwrap()).unwrap();
        assert_eq!(v["items"][0]["name"], "a_number");
        assert_eq!(v["items"][0]["value"], -5);
        assert_eq!(v["items"][1]["value"], 1.5);
        assert_eq!(v["items"][2]["uses"][0], serde_json::json!({"at": 8, "name": "a_sound", "in": ["Sounds", "0x80"]}));
        assert_eq!(v["groups"][1][1], "0x00001234");
        assert_eq!(name_table(b"one\0two\0").unwrap(), ["one", "two"]);
        assert!(name_table(b"one").is_err());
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
                    to_json(&b, &Dict(&|_| None)).unwrap();
                }
            }
        }
    }

    /// Every audio settings file of the game reads, and its JSON is JSON with every item. The AudioConfig items that
    /// have a name table are in its order.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn game_audio_settings() {
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        // the archives are found by their names
        ctx.names = vicerpf_core::names::Names::load(vicerpf_core::names::Names::default_path()).unwrap();
        let (mut files, mut items, mut tables) = (0, 0, 0);
        for a in ctx.archives(&dir).unwrap().iter().filter(|a| a.label.ends_with(".metadata.rpf")) {
            let mut configs: Vec<Vec<u32>> = Vec::new();
            let mut names: Vec<Vec<u8>> = Vec::new();
            for e in a.entries.iter().filter(|e| !a.is_archive(e)) {
                let d = a.read(&ctx.exe, e).unwrap();
                if is(&d) {
                    let s = read(&d).unwrap_or_else(|err| panic!("{}/{}: {err:#}", a.label, ctx.name(e)));
                    let v: Value = serde_json::from_str(&to_json(&d, &Dict(&|_| None)).unwrap()).unwrap();
                    assert_eq!((v["items"].as_array().unwrap().len(), v["groups"].as_array().unwrap().len()), (s.items.len(), s.groups.len()));
                    println!("{}/{}: {} {}", a.label, ctx.name(e), s.kind, s.items.len());
                    files += 1;
                    items += s.items.len();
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
        println!("audio settings: PASS {files} files, {items} items, {tables} name tables");
        assert_eq!((files, items, tables), (34, 724_619, 2));
    }
}
