//! Small tables, each a kind of its own: the texture duplicates (`.ztdup`), the shader presets (`.spsdb`), the
//! boxes of the flat far away plants (`imposterextents.dat`) and the two tables of type 14 (`.zdatb`), one of texts and one
//! of places in the world. The layouts are in docs/FORMAT.md ("Small tables"). Read only.

use crate::clip::{f32_at, u16_at, u32_at};
use crate::framefilter::take;
use crate::psin::Dict;
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use vicerpf_core::hash::joaat;

/// The name of a 64-bit hash, when it is known.
type Names64<'a> = &'a dyn Fn(u64) -> Option<String>;

fn u64_at(d: &[u8], o: usize) -> Result<u64> {
    Ok(u32_at(d, o)? as u64 | (u32_at(d, o + 4)? as u64) << 32)
}

fn quoted(s: &str) -> String {
    Value::from(s).to_string()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}

fn named(names: &Dict, hash: u32) -> String {
    quoted(&(names.0)(hash).unwrap_or_else(|| format!("0x{hash:08X}")))
}

fn named64(names: Names64, hash: u64) -> String {
    quoted(&names(hash).unwrap_or_else(|| format!("{hash:016x}")))
}

/// `{"<key>": [...]}` with a line for each of `lines`.
fn list(key: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        return format!("{{\"{key}\": []}}\n");
    }
    format!("{{\"{key}\": [\n  {}\n]}}\n", lines.join(",\n  "))
}

pub fn is_duplicates(d: &[u8]) -> bool {
    d.starts_with(b"EDUP")
}

/// The pairs of a duplicates table, `EDUP`: the hash a texture is asked for under and the one the stores hold it
/// under, sorted by the first (the game's reader is 0x141ACD830). That reader does not use what follows them.
pub fn duplicates(d: &[u8]) -> Result<Vec<(u64, u64)>> {
    ensure!(is_duplicates(d), "not a duplicates table");
    let n = u32_at(d, 4).context("duplicates table: cut short")? as usize;
    let pairs = n.checked_mul(16).and_then(|b| d.get(8..b.checked_add(8)?)).context("duplicates table: cut short")?;
    pairs.chunks_exact(16).map(|p| Ok((u64_at(p, 0)?, u64_at(p, 8)?))).collect()
}

pub fn duplicates_json(d: &[u8], names: Names64) -> Result<String> {
    let lines: Vec<String> = duplicates(d)?.iter().map(|(from, to)| format!("{{\"texture\": {}, \"held_as\": {}}}", named64(names, *from), named64(names, *to))).collect();
    Ok(list("duplicates", &lines))
}

pub fn is_presets(d: &[u8]) -> bool {
    d.starts_with(b"SPS1")
}

#[derive(Debug, PartialEq)]
pub struct Preset {
    name: String,
    shader: String,
    value: u8,
}

/// The shader presets of a `.spsdb` (the game's reader is 0x14249A480).
pub fn presets(d: &[u8]) -> Result<Vec<Preset>> {
    ensure!(is_presets(d), "not a table of shader presets");
    let mut o = 8;
    let mut text = |last: bool| -> Result<(String, u8)> {
        let n = *d.get(o).context("a text runs past the end")? as usize;
        let s = d.get(o + 1..o + 1 + n).and_then(|s| s.split_last()).filter(|(end, _)| **end == 0).context("a text without its end")?.1;
        o += 1 + n;
        let value = if last { *d.get(o).context("a preset without its value")? } else { 0 };
        o += last as usize;
        Ok((std::str::from_utf8(s)?.to_string(), value))
    };
    let list = (0..u32_at(d, 4)?).map(|i| {
        let (name, _) = text(false).with_context(|| format!("preset {i}"))?;
        let (shader, value) = text(true).with_context(|| format!("the preset {name}"))?;
        Ok(Preset { name, shader, value })
    }).collect::<Result<Vec<_>>>()?;
    ensure!(o == d.len(), "{} bytes after the last preset", d.len() - o);
    Ok(list)
}

pub fn presets_json(d: &[u8]) -> Result<String> {
    let lines: Vec<String> = presets(d)?.iter().map(|p| format!("{{\"preset\": {}, \"shader\": {}, \"value\": {}}}", quoted(&p.name), quoted(&p.shader), p.value)).collect();
    Ok(list("presets", &lines))
}

/// A model's record in `imposterextents.dat`: its name64 twice, then 64 views of 5 boxes.
const EXTENTS: usize = 0x510;

pub fn is_extents(d: &[u8]) -> bool {
    let n = u32_at(d, 0).unwrap_or(0) as usize;
    n > 0 && n.checked_mul(EXTENTS).and_then(|b| b.checked_add(4)) == Some(d.len()) && d[4..12] == d[12..20]
}

/// A box of a view: the lowest and highest x, then the lowest and highest y. 255 to 0 is a box with nothing in it.
type Extent = [u8; 4];

/// The models and the boxes of their views (the game's reader is 0x1426047C0, which uses the second hash).
pub fn extents(d: &[u8]) -> Result<Vec<(u64, Vec<[Extent; 5]>)>> {
    ensure!(is_extents(d), "not a table of flat plants");
    d[4..].chunks_exact(EXTENTS).map(|r| {
        let boxes = r[16..].chunks_exact(20).map(|v| std::array::from_fn(|k| std::array::from_fn(|i| v[4 * k + i]))).collect();
        Ok((u64_at(r, 8)?, boxes))
    }).collect()
}

pub fn extents_json(d: &[u8], names: Names64) -> Result<String> {
    let lines: Vec<String> = extents(d)?.iter().map(|(model, views)| {
        let views: Vec<String> = views.iter().map(|v| {
            let used = v.iter().rposition(|b| *b != [255, 0, 255, 0]).map_or(0, |i| i + 1);
            format!("[{}]", v[..used].iter().map(|b| format!("[{}, {}, {}, {}]", b[0], b[1], b[2], b[3])).collect::<Vec<_>>().join(", "))
        }).collect();
        format!("{{\"model\": {}, \"views\": [\n    {}\n  ]}}", named64(names, *model), views.join(",\n    "))
    }).collect();
    Ok(list("models", &lines))
}

/// A row of the world table: its place in the game's own tables, and the cells it has by their column's hash.
pub struct Row<'a> {
    page: u16,
    slot: u16,
    cells: Vec<(u32, &'a [u8])>,
}

/// What a `.zdatb` holds.
pub enum Datb<'a> {
    /// The key and the text of each row.
    Texts(Vec<(String, String)>),
    /// The rows of each table.
    World(Vec<Vec<Row<'a>>>),
}

impl Datb<'_> {
    pub fn rows(&self) -> usize {
        match self {
            Datb::Texts(t) => t.len(),
            Datb::World(t) => t.iter().map(Vec::len).sum(),
        }
    }
}

pub fn datb(d: &[u8]) -> Result<Datb<'_>> {
    ensure!(u32_at(d, 4)? as usize == d.len(), "it gives another size than it has");
    if u16_at(d, 2)? == 1 {
        return Ok(Datb::Texts(texts(d)?));
    }
    ensure!(u16_at(d, 0xA)? == 0x1C, "a kind of table no file of the game is");
    let (mut at, mut left) = (0x1C, d.len());
    let tables = (0..u16_at(d, 8)?).map(|i| {
        let rows = world(d, at, &mut left).with_context(|| format!("table {i}"))?;
        at += u16_at(d, at)? as usize;
        Ok(rows)
    }).collect::<Result<_>>()?;
    Ok(Datb::World(tables))
}

fn texts(d: &[u8]) -> Result<Vec<(String, String)>> {
    ensure!(u16_at(d, 8)? == 1, "more than one table, which no file of the game has");
    let (len, pool) = (u16_at(d, 0xC)? as usize, u16_at(d, 0xE)? as usize);
    let mut keys = d.get(pool..pool + len).context("the keys run past the end")?.split(|b| *b == 0);
    let rows = u32_at(d, 0x18)? as usize;
    let at = 0x10 + u32_at(d, 0x1C)? as usize;
    // the first column's cell: the key's joaat, the text's length, the text
    let size = (u16_at(d, 0x24)? >> 4) as usize;
    ensure!(size >= 6, "rows of {size} bytes");
    (0..rows).map(|i| {
        let row = i.checked_mul(size).and_then(|o| d.get(at.checked_add(o)?..)?.get(..size)).with_context(|| format!("row {i} runs past the end"))?;
        let key = std::str::from_utf8(keys.next().with_context(|| format!("row {i} has no key"))?)?;
        ensure!(joaat(key) == u32_at(row, 0)?, "row {i} is not {key}'s");
        let text = row.get(6..6 + u16_at(row, 4)? as usize).with_context(|| format!("the text of {key} is longer than its row"))?;
        Ok((key.to_string(), std::str::from_utf8(text)?.to_string()))
    }).collect()
}

/// The columns every row has: where the game keeps it, and a bit for each column it has a cell in.
const HANDLE: u32 = 0x1E72_3101;
const MASK: u32 = 0x4348_C901;

/// The table at `at`. Its cells are column by column, each column from a multiple of 64.
fn world<'a>(d: &'a [u8], at: usize, left: &mut usize) -> Result<Vec<Row<'a>>> {
    let columns = u16_at(d, at + 4)? as usize;
    let first = at + u16_at(d, at + 6)? as usize;
    let rows = u32_at(d, at + 0x10)? as usize;
    let mut o = at + u32_at(d, at + 0x14)? as usize;
    ensure!((2..=64).contains(&columns), "{columns} columns");
    let cells = (0..columns).map(|c| {
        let (name, size) = (u32_at(d, first + 0x190 * c)?, *d.get(first + 0x190 * c + 5).context("the columns run past the end")? as usize);
        ensure!(size > 0, "column {c} has no size");
        let all = rows.checked_mul(size).context("too many rows")?;
        take(left, all)?;
        let cells = d.get(o..o + all).with_context(|| format!("column {c} runs past the end"))?;
        o = (o + all).next_multiple_of(64);
        Ok((name, size, cells))
    }).collect::<Result<Vec<_>>>()?;
    ensure!((cells[0].0, cells[0].1, cells[1].0, cells[1].1) == (HANDLE, 8, MASK, 8), "its rows have no place or no column bits");
    (0..rows).map(|r| {
        let cell = |c: usize| &cells[c].2[r * cells[c].1..][..cells[c].1];
        let mask = u64_at(cell(1), 0)?;
        ensure!(columns == 64 || mask >> columns == 0, "row {r} has a cell in a column that is not there");
        Ok(Row { page: u16_at(cell(0), 0)?, slot: u16_at(cell(0), 2)?, cells: (2..columns).filter(|c| mask >> c & 1 == 1).map(|c| (cells[c].0, cell(c))).collect() })
    }).collect()
}

/// A cell as JSON, with its key: the columns that are known by what is in them, the others as their bytes.
fn cell(column: u32, x: &[u8], names: &Dict) -> Result<String> {
    Ok(match (column, x.len()) {
        (0xFF43_1401, 24) => format!("\"id\": \"{:016x}\", \"id2\": \"{:016x}\", \"name\": {}, \"kind\": {}", u64_at(x, 0)?, u64_at(x, 8)?, named(names, u32_at(x, 16)?), named(names, u32_at(x, 20)?)),
        (0xCE11_CB07, 24) => {
            let at = [f32_at(x, 8)?, f32_at(x, 12)?, f32_at(x, 16)?];
            ensure!(at.iter().all(|v| v.is_finite()), "a place that is no number");
            format!("\"place\": {{\"name\": {}, \"index\": {}, \"position\": [{}, {}, {}], \"value\": {}}}", named(names, u32_at(x, 0)?), u32_at(x, 4)? as i32, at[0], at[1], at[2], x[20])
        }
        (0x9537_B4A4, 8) => format!("\"script\": [{}, {}]", named(names, u32_at(x, 0)?), named(names, u32_at(x, 4)?)),
        _ => format!("{}: \"{}\"", named(names, column), hex(x)),
    })
}

pub fn datb_json(d: &[u8], names: &Dict) -> Result<String> {
    let tables = match datb(d)? {
        Datb::Texts(t) => return Ok(list("texts", &t.iter().map(|(k, t)| format!("{{\"key\": {}, \"text\": {}}}", quoted(k), quoted(t))).collect::<Vec<_>>())),
        Datb::World(t) => t,
    };
    let tables = tables.iter().map(|rows| {
        let rows = rows.iter().map(|r| {
            let cells = r.cells.iter().map(|(c, x)| Ok(format!(", {}", cell(*c, x, names)?))).collect::<Result<String>>();
            Ok(format!("{{\"page\": {}, \"slot\": {}{}}}", r.page, r.slot, cells.with_context(|| format!("page {}, slot {}", r.page, r.slot))?))
        }).collect::<Result<Vec<_>>>()?;
        Ok(if rows.is_empty() { "[]".into() } else { format!("[\n    {}\n  ]", rows.join(",\n    ")) })
    }).collect::<Result<Vec<_>>>()?;
    Ok(list("tables", &tables))
}

/// What the file `d` is of these, by what is in it: its name in words, what it has and how many.
pub fn contents(d: &[u8]) -> Option<(&'static str, &'static str, Result<usize>)> {
    Some(match () {
        _ if is_duplicates(d) => ("a table of duplicate textures", "pairs", duplicates(d).map(|l| l.len())),
        _ if is_presets(d) => ("a table of shader presets", "presets", presets(d).map(|l| l.len())),
        _ if is_extents(d) => ("a table of flat plants", "models", extents(d).map(|l| l.len())),
        _ => return None,
    })
}

/// One of the tables `contents` knows as JSON.
pub fn to_json(d: &[u8], names: Names64) -> Result<String> {
    match () {
        _ if is_duplicates(d) => duplicates_json(d, names),
        _ if is_presets(d) => presets_json(d),
        _ if is_extents(d) => extents_json(d, names),
        _ => bail!("not a table"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none64(_: u64) -> Option<String> {
        None
    }

    fn made_duplicates() -> Vec<u8> {
        let mut d = b"EDUP\x02\0\0\0".to_vec();
        for v in [5u64, 9, 7, 0x1122_3344_5566_7788] {
            d.extend(v.to_le_bytes());
        }
        d.extend(0u32.to_le_bytes());
        d
    }

    fn made_presets() -> Vec<u8> {
        b"SPS1\x02\0\0\0\x08one.sps\0\x05lamp\0\x03\x08two.sps\0\x05\"a\"b\0\x07".to_vec()
    }

    fn made_extents() -> Vec<u8> {
        let mut d = 2u32.to_le_bytes().to_vec();
        for model in [3u64, 4] {
            d.extend(model.to_le_bytes());
            d.extend(model.to_le_bytes());
            for view in 0..64u8 {
                d.extend([view, 200, 1, 100]);
                d.extend([255, 0, 255, 0].repeat(4));
            }
        }
        d
    }

    fn made_texts() -> Vec<u8> {
        let mut d = vec![0u8; 0x3C0];
        let keys = b"PART_A\0PART_B\0";
        d[2] = 1;
        d[8] = 1;
        d[0xC] = keys.len() as u8;
        d[0xE..0x10].copy_from_slice(&0x330u16.to_le_bytes());
        d[0x18] = 2;
        d[0x1C..0x20].copy_from_slice(&0x3B0u32.to_le_bytes());
        d[0x24..0x26].copy_from_slice(&(40u16 << 4).to_le_bytes());
        d[0x330..0x330 + keys.len()].copy_from_slice(keys);
        for (key, text) in [("PART_A", "Hood"), ("PART_B", "Left door")] {
            let mut row = joaat(key).to_le_bytes().to_vec();
            row.extend((text.len() as u16).to_le_bytes());
            row.extend(text.as_bytes());
            row.resize(40, 0);
            d.extend(row);
        }
        let size = d.len() as u32;
        d[4..8].copy_from_slice(&size.to_le_bytes());
        d
    }

    /// One table of two rows: the first with a place, the second with a cell of a column that is not known.
    fn made_world() -> Vec<u8> {
        let columns = [(HANDLE, 8u8), (MASK, 8), (0xFF43_1401, 24), (0xCE11_CB07, 24), (0x0102_0304, 2)];
        let head = 0x1C + 0x3C + 0x190 * columns.len();
        let mut d = vec![0u8; head];
        d[8] = 1;
        d[0xA] = 0x1C;
        d[0x1C..0x1E].copy_from_slice(&((head - 0x1C) as u16).to_le_bytes());
        d[0x20] = columns.len() as u8;
        d[0x22] = 0x3C;
        d[0x2C] = 2;
        let start = head.next_multiple_of(64);
        d[0x30..0x34].copy_from_slice(&((start - 0x1C) as u32).to_le_bytes());
        for (c, (name, size)) in columns.iter().enumerate() {
            let o = 0x1C + 0x3C + 0x190 * c;
            d[o..o + 4].copy_from_slice(&name.to_le_bytes());
            d[o + 5] = *size;
        }
        let mut column = |cells: Vec<u8>| {
            d.resize(d.len().next_multiple_of(64), 0);
            d.extend(cells);
        };
        column([18u16, 0, 1, 1, 18, 5, 1, 1].iter().flat_map(|v| v.to_le_bytes()).collect());
        column([0b01100u64, 0b10100].iter().flat_map(|v| v.to_le_bytes()).collect());
        column([1u32, 0, 2, 0, 7, 8, 3, 0, 4, 0, 9, 8].iter().flat_map(|v| v.to_le_bytes()).collect());
        let mut places: Vec<u8> = [7u32, u32::MAX, 1.5f32.to_bits(), (-2.0f32).to_bits(), 3.25f32.to_bits(), 0x0404_0402].iter().flat_map(|v| v.to_le_bytes()).collect();
        places.extend([4u8; 24]);
        column(places);
        column(vec![5, 5, 0xAB, 1]);
        let size = d.len() as u32;
        d[4..8].copy_from_slice(&size.to_le_bytes());
        d
    }

    #[test]
    fn small_tables_read() {
        let names = |h: u64| (h == 9).then(|| "wall_brick".to_string());
        assert_eq!(duplicates(&made_duplicates()).unwrap(), [(5, 9), (7, 0x1122_3344_5566_7788)]);
        assert!(to_json(&made_duplicates(), &names).unwrap().contains(r#"{"texture": "0000000000000005", "held_as": "wall_brick"}"#));
        let v: Value = serde_json::from_str(&to_json(&made_presets(), &names).unwrap()).unwrap();
        assert_eq!(v["presets"][1], serde_json::json!({"preset": "two.sps", "shader": "\"a\"b", "value": 7}));
        let v: Value = serde_json::from_str(&to_json(&made_extents(), &names).unwrap()).unwrap();
        assert_eq!(v["models"][1]["model"], "0000000000000004");
        assert_eq!(v["models"][1]["views"][63], serde_json::json!([[63, 200, 1, 100]]));
        for (d, n) in [(made_duplicates(), 2), (made_presets(), 2), (made_extents(), 2)] {
            assert_eq!(contents(&d).unwrap().2.unwrap(), n);
        }
        assert!(contents(b"PSIN").is_none() && contents(b"").is_none());
    }

    #[test]
    fn the_two_kinds_of_type_14_read() {
        let names = |h: u32| (h == 7).then(|| "shop".to_string());
        assert_eq!(datb(&made_texts()).unwrap().rows(), 2);
        assert!(datb_json(&made_texts(), &Dict(&names)).unwrap().contains(r#"{"key": "PART_B", "text": "Left door"}"#));
        assert_eq!(datb(&made_world()).unwrap().rows(), 2);
        let text = datb_json(&made_world(), &Dict(&names)).unwrap();
        let first = r#"{"page": 18, "slot": 0, "id": "0000000000000001", "id2": "0000000000000002", "name": "shop", "kind": "0x00000008", "place": {"name": "shop", "index": -1, "position": [1.5, -2, 3.25], "value": 2}}"#;
        assert!(text.contains(first), "{text}");
        assert!(text.contains(r#""kind": "0x00000008", "0x01020304": "ab01"}"#), "{text}");
        let v: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["tables"][0].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_small_table_cut_short() {
        for d in [made_duplicates(), made_presets(), made_extents(), made_texts(), made_world()] {
            let read = |d: &[u8]| {
                let _ = to_json(d, &none64);
                let _ = datb_json(d, &Dict(&|_| None));
            };
            for i in 0..d.len().min(0x900) {
                for v in [0, 0xFF, d[i] ^ 0x80] {
                    let mut b = d.clone();
                    b[i] = v;
                    read(&b);
                }
                read(&d[..i]);
            }
        }
    }

    /// Every file of these kinds in the game reads, and its JSON is JSON with as many of each.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn game_small_tables() {
        let Some((dir, mut ctx)) = crate::tests::game() else { return };
        let (pairs, presets) = ("ttdb/globalduplicates.ztdup", "shaders/sga_spsdb/presets.spsdb");
        ctx.names.add(pairs);
        ctx.names.add(presets);
        let mut found = [0, 0];
        for a in ctx.archives(&dir).unwrap() {
            for e in &a.entries {
                let name = ctx.name(e);
                if name != pairs && name != presets {
                    continue;
                }
                let d = a.read(&ctx.exe, e).unwrap();
                let (_, key, n) = contents(&d).unwrap();
                let v: Value = serde_json::from_str(&to_json(&d, &none64).unwrap()).unwrap();
                let list = v[if key == "pairs" { "duplicates" } else { key }].as_array().unwrap();
                assert_eq!(list.len(), n.unwrap(), "{}/{name}", a.label);
                if name == pairs {
                    assert!(duplicates(&d).unwrap().windows(2).all(|w| w[0].0 < w[1].0), "the pairs of {} are not sorted", a.label);
                }
                found[(name == presets) as usize] += 1;
            }
        }
        println!("ztdup and spsdb: PASS {found:?}");
        assert_eq!(found, [5, 1]);
        crate::tests::every(&["datb"], |_, d, _| {
            let rows = datb(d)?.rows();
            ensure!(rows == 8 || rows == 4456, "{rows} rows");
            let v: Value = serde_json::from_str(&datb_json(d, &Dict(&|_| None))?)?;
            let n = match v["tables"].as_array() {
                Some(t) => t.iter().map(|t| t.as_array().map_or(0, Vec::len)).sum(),
                None => v["texts"].as_array().context("no texts")?.len(),
            };
            ensure!(n == rows, "{n} rows in the JSON");
            Ok(())
        });
    }

    /// The flat plants' table is the only file of its kind, and the models in it are models of the game.
    #[test]
    #[ignore = "needs the game (VICERPF_GAME_DIR)"]
    fn game_flat_plants() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let (a, e) = ctx.open(&format!("{}/common.rpf/data/imposterextents.dat", dir.display())).unwrap();
        let d = a.read(&ctx.exe, &e.expect("the file")).unwrap();
        let all = extents(&d).unwrap();
        assert_eq!((all.len(), all[0].1.len()), (801, 64));
        let v: Value = serde_json::from_str(&to_json(&d, &none64).unwrap()).unwrap();
        assert_eq!(v["models"].as_array().unwrap().len(), 801);
        println!("flat plants: PASS {} models", all.len());
    }
}
