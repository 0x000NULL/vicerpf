//! Text tables (`data/lang/*.rpf` entries, the game's dialogue and UI strings) to key -> text, and back.
//!
//! An entry is a resource whose virtual block (pointers 0x50000000 + offset) starts with a header
//! (`0DRP` at +0x10; it is a PSO resource, 0x144DA6330). The header holds the structure schemas at
//! +0x28 (count u16 +0x48), the enum schemas at +0x30 (count u16 +0x4A) and the structure arrays, which
//! this module calls regions, at +0x38 (count u16 +0x4C), 16 bytes each: { u32 kind, u32 size,
//! u64 pointer }. u16 +0x4E is the used size in 4 KiB pages, 0 when all pages are in use: after
//! placing a resource the loader frees what lies past it (0x142593560; 0x14089AE90). The kinds seen:
//!
//! - 0x10: a page of strings, UTF-8, each ending in 0; a table has one page per MiB of text, in order;
//! - 0xA8478889: the values, 16 bytes each, the second u64 = string offset << 20 | (4 + page);
//! - 0x0101: a hash map (control bytes, 0x80 = empty, then 16-byte slots { u32 key, u32 0,
//!   u64 value index << 24 | 1 }), one slot per value;
//! - 0x99331089: 16 bytes, the second u32 = the number of values.
//!
//! The keys are 32-bit hashes of the labels, which are not stored.

use anyhow::{bail, ensure, Context, Result};
use std::collections::HashMap;

fn rd32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}
fn rd64(d: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?))
}

/// Whether `d` has a text table's header.
pub fn is_table(d: &[u8]) -> bool {
    d.get(0x10..0x14) == Some(b"0DRP")
}

/// A table's layout: string pages (region record, offset, size), and key -> the offset of its
/// value's string word.
struct Layout {
    pages: Vec<(usize, usize, usize)>,
    keys: Vec<(u32, usize)>,
}

fn layout(d: &[u8]) -> Result<Option<Layout>> {
    ensure!(is_table(d), "not a text table");
    let ptr = |p: u64| -> Result<usize> {
        ensure!(p >= 0x5000_0000 && ((p - 0x5000_0000) as usize) < d.len(), "pointer 0x{p:x} out of range");
        Ok((p - 0x5000_0000) as usize)
    };
    let regions = ptr(rd64(d, 0x38).context("short header")?)?;
    let n = u16::from_le_bytes(d.get(0x4C..0x4E).context("short header")?.try_into()?) as usize;
    ensure!(n < 64, "{n} regions");
    let (mut pages, mut values, mut map) = (Vec::new(), None, None);
    for i in 0..n {
        let o = regions + 16 * i;
        let (kind, size, at) = (rd32(d, o).context("short region")?, rd32(d, o + 4).context("short region")? as usize, ptr(rd64(d, o + 8).context("short region")?)?);
        ensure!(at + size <= d.len(), "region out of range");
        match kind {
            0x10 => pages.push((o, at, size)),
            0xA847_8889 => values = Some((at, size)),
            0x0101 => map = Some((at, size)),
            _ => {}
        }
    }
    let (false, Some((v_at, v_len)), Some((m_at, m_len))) = (pages.is_empty(), values, map) else { return Ok(None) };
    // the slots: control bytes ahead of them hold no record of this shape (key, 0, index << 24 | 1)
    let mut keys = Vec::new();
    let mut o = m_at;
    while o + 16 <= m_at + m_len {
        let (key, zero, v) = (rd32(d, o).unwrap(), rd32(d, o + 4).unwrap(), rd64(d, o + 8).unwrap());
        if zero == 0 && v & 0xFF_FFFF == 1 && ((v >> 24) as usize) < v_len / 16 {
            keys.push((key, v_at + 16 * (v >> 24) as usize + 8));
        }
        o += 16;
    }
    Ok(Some(Layout { pages, keys }))
}

impl Layout {
    /// The string a value's word points at; None for a value that is not a string.
    fn text<'a>(&self, d: &'a [u8], word: u64) -> Result<Option<&'a [u8]>> {
        let Some(page) = (word & 0xF_FFFF).checked_sub(4) else { return Ok(None) };
        let &(_, at, len) = self.pages.get(page as usize).with_context(|| format!("string page {page} is missing"))?;
        let s = d.get(at + (word >> 20) as usize..at + len).context("string out of range")?;
        Ok(Some(&s[..s.iter().position(|&b| b == 0).unwrap_or(s.len())]))
    }
}

/// key -> text, by key; None when the entry is a resource of this kind holding no strings.
pub fn entries(d: &[u8]) -> Result<Option<Vec<(u32, String)>>> {
    let Some(l) = layout(d)? else { return Ok(None) };
    let mut out = Vec::new();
    for &(key, w) in &l.keys {
        if let Some(t) = l.text(d, rd64(d, w).unwrap())? {
            out.push((key, String::from_utf8_lossy(t).into_owned()));
        }
    }
    out.sort_unstable_by_key(|e| e.0);
    out.dedup_by_key(|e| e.0);
    Ok(Some(out))
}

/// `d` with the texts of `edits` (key, text) put in; the same bytes when every text is already the
/// table's. New texts go at the end of the last string page, which moves to the end of the resource,
/// and the resource is zero-padded to a multiple of 64 KiB (under 32 MiB); +0x4E becomes 0, so nothing
/// is trimmed (the moved page lies past where a nonzero used size would cut). Every other byte stays.
/// Keys must be the table's own (a new label would mean rehashing the map).
pub fn apply(d: &[u8], edits: &[(u32, String)]) -> Result<Vec<u8>> {
    let l = layout(d)?.context("this text table holds no strings")?;
    let slots: HashMap<u32, usize> = l.keys.iter().copied().collect();
    let (record, last_at, last_len) = *l.pages.last().unwrap();
    let kind = 4 + l.pages.len() as u64 - 1;
    let mut page = d[last_at..last_at + last_len].to_vec();
    let mut words = Vec::new();
    // An edit that equals the table's own text changes nothing (a mod that ships the whole table with
    // one label changed must not undo another mod's labels). Of the edits that do change a label, the
    // last counts (a later mod's): an earlier text would stay in the page with nothing pointing at it.
    let mut last: HashMap<u32, usize> = HashMap::new();
    for (i, (key, text)) in edits.iter().enumerate() {
        let Some(&w) = slots.get(key) else { bail!("label 0x{key:08X} is not in this table (adding labels is not supported)") };
        if l.text(d, rd64(d, w).unwrap())? != Some(text.as_bytes()) {
            last.insert(*key, i);
        }
    }
    for (i, (key, text)) in edits.iter().enumerate() {
        if last.get(key) != Some(&i) {
            continue;
        }
        let w = slots[key];
        ensure!(!text.as_bytes().contains(&0), "label 0x{key:08X}: the text holds a NUL");
        words.push((w, (page.len() as u64) << 20 | kind));
        page.extend_from_slice(text.as_bytes());
        page.push(0);
    }
    if words.is_empty() {
        return Ok(d.to_vec());
    }
    ensure!(page.len() <= 0x10_0000, "the last string page would pass 1 MiB ({} bytes)", page.len());
    let mut out = d.to_vec();
    out.resize(out.len().next_multiple_of(16), 0);
    let at = out.len();
    out.extend_from_slice(&page);
    // The game pours the chunks into the resource's blocks, and a block is stored as its whole 64 KiB
    // part and the rest (core/src/write.rs): nothing may cross the end of that part. A whole number of
    // 64 KiB is one chunk, so the grown table is padded to that.
    out.resize(out.len().next_multiple_of(0x1_0000), 0);
    ensure!(out.len() < 0x200_0000, "the table would pass 32 MiB");
    out[0x4E..0x50].fill(0);
    out[record + 4..record + 8].copy_from_slice(&(page.len() as u32).to_le_bytes());
    out[record + 8..record + 16].copy_from_slice(&(0x5000_0000 + at as u64).to_le_bytes());
    for (w, word) in words {
        out[w..w + 8].copy_from_slice(&word.to_le_bytes());
    }
    Ok(out)
}

/// The JSON `convert` writes (label or 0xHASH -> text) as (key, text).
pub fn from_json(json: &[u8]) -> Result<Vec<(u32, String)>> {
    let map: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(json).context("not a JSON object")?;
    map.into_iter()
        .map(|(k, v)| {
            let key = match k.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()) {
                Some(h) if k.len() == 10 => h,
                _ => vicerpf_core::hash::joaat(&k),
            };
            Ok((key, v.as_str().with_context(|| format!("{k}: not a string"))?.to_string()))
        })
        .collect()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A table of one string, laid out as the game's are.
    pub fn table() -> Vec<u8> {
        let mut d = vec![0u8; 0x100];
        d[0x10..0x14].copy_from_slice(b"0DRP");
        let p = |o: u64| 0x5000_0000 + o;
        d[0x38..0x40].copy_from_slice(&p(0x60).to_le_bytes());
        d[0x48..0x4C].copy_from_slice(&3u32.to_le_bytes());
        d[0x4C..0x4E].copy_from_slice(&3u16.to_le_bytes());
        let regions = [(0x10u32, 5u32, 0xA0u64), (0xA847_8889, 16, 0xB0), (0x0101, 0x20, 0xC0)];
        for (i, (k, s, at)) in regions.iter().enumerate() {
            let o = 0x60 + 16 * i;
            d[o..o + 4].copy_from_slice(&k.to_le_bytes());
            d[o + 4..o + 8].copy_from_slice(&s.to_le_bytes());
            d[o + 8..o + 16].copy_from_slice(&p(*at).to_le_bytes());
        }
        d[0xA0..0xA5].copy_from_slice(b"Cash\0");
        d[0xB8..0xC0].copy_from_slice(&4u64.to_le_bytes()); // string at offset 0
        d[0xC0..0xD0].fill(0x80); // control bytes
        d[0xD0..0xD4].copy_from_slice(&0x7C40_7083u32.to_le_bytes());
        d[0xD8..0xE0].copy_from_slice(&1u64.to_le_bytes()); // value 0
        d
    }

    #[test]
    fn a_table_maps_its_key_to_its_string() {
        assert_eq!(entries(&table()).unwrap().unwrap(), vec![(0x7C40_7083, "Cash".to_string())]);
    }

    #[test]
    fn edits_round_trip() {
        let d = table();
        assert_eq!(apply(&d, &[(0x7C40_7083, "Cash".into())]).unwrap(), d, "an unchanged text leaves the table as it is");
        let e = apply(&d, &[(0x7C40_7083, "Money money".into())]).unwrap();
        assert_eq!(entries(&e).unwrap().unwrap(), vec![(0x7C40_7083, "Money money".to_string())]);
        assert_eq!(e.len() % 16, 0);
        // two edits of one label (two mods): the later one is the label's text, and the earlier text is
        // not left in the page
        let two = apply(&d, &[(0x7C40_7083, "LOSER-TEXT".into()), (0x7C40_7083, "Money money".into())]).unwrap();
        assert_eq!(two, e);
        assert!(!two.windows(10).any(|w| w == b"LOSER-TEXT"));
        // a later file that holds the table's own text for the label (a whole table with another label
        // changed) does not undo the edit
        assert_eq!(apply(&d, &[(0x7C40_7083, "Money money".into()), (0x7C40_7083, "Cash".into())]).unwrap(), e);
        assert!(apply(&d, &[(1, "x".into())]).is_err(), "a label the table does not have");
        // a grown table is not trimmed: its used size (+0x4E) is 0; one left alone keeps it
        let mut used = d.clone();
        used[0x4E..0x50].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(apply(&used, &[(0x7C40_7083, "Cash".into())]).unwrap(), used);
        assert_eq!(apply(&used, &[(0x7C40_7083, "Money money".into())]).unwrap()[0x4E..0x50], [0, 0]);
        assert_eq!(from_json(br#"{"0x7C407083": "a", "cash": "b"}"#).unwrap(), vec![(0x7C40_7083, "a".into()), (vicerpf_core::hash::joaat("cash"), "b".into())]);
    }
}
