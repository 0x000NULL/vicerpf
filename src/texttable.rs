//! Text tables (`data/lang/*.rpf` entries, the game's dialogue and UI strings) to key -> text.
//!
//! An entry is a resource whose virtual block (pointers 0x50000000 + offset) starts with a header
//! (`0DRP` at +0x10) and lists its regions at +0x38 (count at +0x48), 16 bytes each: { u32 kind,
//! u32 size, u64 pointer }. The kinds seen:
//!
//! - 0x10: the strings, UTF-8, each ending in 0;
//! - 0xA8478889: the values, 16 bytes each, the second u64 = string offset << 20 | 4 for a string;
//! - 0x0101: a hash map (control bytes, 0x80 = empty, then 16-byte slots { u32 key, u32 0,
//!   u64 value index << 24 | 1 }).
//!
//! The keys are 32-bit hashes of the labels, which are not stored.

use anyhow::{ensure, Context, Result};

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

/// key -> text, by key; None when the entry is a resource of this kind holding no strings.
pub fn entries(d: &[u8]) -> Result<Option<Vec<(u32, String)>>> {
    ensure!(is_table(d), "not a text table");
    let ptr = |p: u64| -> Result<usize> {
        ensure!(p >= 0x5000_0000 && ((p - 0x5000_0000) as usize) < d.len(), "pointer 0x{p:x} out of range");
        Ok((p - 0x5000_0000) as usize)
    };
    let regions = ptr(rd64(d, 0x38).context("short header")?)?;
    let n = rd32(d, 0x48).context("short header")? as usize;
    ensure!(n < 64, "{n} regions");
    let mut strings = None;
    let mut values = None;
    let mut map = None;
    for i in 0..n {
        let o = regions + 16 * i;
        let (kind, size, at) = (rd32(d, o).context("short region")?, rd32(d, o + 4).context("short region")? as usize, ptr(rd64(d, o + 8).context("short region")?)?);
        ensure!(at + size <= d.len(), "region out of range");
        match kind {
            0x10 => strings = Some((at, size)),
            0xA847_8889 => values = Some((at, size)),
            0x0101 => map = Some((at, size)),
            _ => {}
        }
    }
    let (Some((s_at, s_len)), Some((v_at, v_len)), Some((m_at, m_len))) = (strings, values, map) else { return Ok(None) };
    let values: Vec<u64> = (0..v_len / 16).map(|i| rd64(d, v_at + 16 * i + 8).unwrap()).collect();
    let mut out = Vec::new();
    // the slots: control bytes ahead of them hold no record of this shape (key, 0, index << 24 | 1)
    let mut o = m_at;
    while o + 16 <= m_at + m_len {
        let (key, zero, v) = (rd32(d, o).unwrap(), rd32(d, o + 4).unwrap(), rd64(d, o + 8).unwrap());
        o += 16;
        let Some(&val) = values.get((v >> 24) as usize) else { continue };
        if zero != 0 || v & 0xFF_FFFF != 1 || val & 0xF_FFFF != 4 {
            continue;
        }
        let s = s_at + (val >> 20) as usize;
        let text = d.get(s..s_at + s_len).context("string out of range")?;
        let end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
        out.push((key, String::from_utf8_lossy(&text[..end]).into_owned()));
    }
    out.sort_unstable_by_key(|e| e.0);
    out.dedup_by_key(|e| e.0);
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A table of one string, laid out as the game's are.
    #[test]
    fn a_table_maps_its_key_to_its_string() {
        let mut d = vec![0u8; 0x100];
        d[0x10..0x14].copy_from_slice(b"0DRP");
        let p = |o: u64| 0x5000_0000 + o;
        d[0x38..0x40].copy_from_slice(&p(0x60).to_le_bytes());
        d[0x48..0x4C].copy_from_slice(&3u32.to_le_bytes());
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
        assert_eq!(entries(&d).unwrap().unwrap(), vec![(0x7C40_7083, "Cash".to_string())]);
    }
}
