//! Rebuilding archives with entries replaced or added.
//!
//! The executable holds only the decrypting direction of the TOC keys, so a rebuilt TOC is written in
//! the clear (header +0x2E = 0) and without chunk 1, which is what makes the game decrypt the rest of a
//! TOC (0x1408EC210). Entries left alone keep their stored bytes and column values (cipher, chunk
//! table, trailer digest); only their location changes. New contents go in 64 KB zlib chunks (format 3)
//! when the archive has a chunk column, else as they are, unencrypted. The column set stays the
//! archive's own; header +0x0C and +0x28 are kept (the game does not use them). The old signature
//! (chunk 6) is kept but no longer matches: the game loads the archive only with its signature check
//! off (tools/modloader).

use crate::exe::Exe;
use crate::rpf::{align, rd16, rd32, rd64, Archive, RawValues, COL_CHUNKS, COL_HASH32, COL_LOC, COL_LOC_ALT, COL_LOC_RSC, COL_NAME};
use anyhow::{bail, ensure, Context, Result};
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};

/// New contents for the entry named `name` (replacing it, or added when there is none).
pub struct Change {
    pub name: u64,
    pub hash32: Option<u32>,
    pub ty: Option<u8>,
    pub bytes: Vec<u8>,
    /// store as they are, never compressed (nested archives)
    pub raw: bool,
}

const CHUNK: usize = 0x10000;

/// `bytes` as zlib chunks of up to 64 KB (stored when that is smaller), each padded to 16: the stored
/// bytes and the format-3 descriptors (0x14550DB40).
fn chunked(bytes: &[u8]) -> Result<(Vec<u8>, Vec<u64>)> {
    let (mut out, mut table) = (Vec::new(), Vec::new());
    for piece in bytes.chunks(CHUNK) {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(piece)?;
        let z = z.finish()?;
        let (codec, data) = if z.len() < piece.len() { (3u64, &z[..]) } else { (0, piece) };
        let stored = data.len() as u64;
        table.push(codec << 60 | ((0x10000 - stored) & 0xFFFF) << 16 | ((0x10000 - piece.len() as u64) & 0xFFFF));
        out.extend_from_slice(data);
        out.resize(align(out.len(), 16), 0);
    }
    Ok((out, table))
}

struct Item {
    raw: RawValues,
    /// the original entry's stored bytes (offset, length in the archive), or new stored bytes
    src: Result<(u64, u64), Vec<u8>>,
    size: u64,
    ty: Option<u8>,
    align: u64,
}

/// Writes `a` with `changes` applied to `out`.
pub fn rebuild(exe: &Exe, a: &Archive, changes: Vec<Change>, out: &mut dyn Write) -> Result<()> {
    let (toc, raws) = a.raw_toc(exe)?;
    let h = &a.header;
    let (ncol, ntr) = (h.columns() as usize, h.trailer_columns() as usize);
    let nmain = ncol - ntr;
    let desc0 = align(0x40 + align(h.chunk_dir_len() as usize * 8, 16) + h.chunk_data_len() as usize, 16);
    // column descriptors as they are: hash, rows, offset, stride, flag u16, u32
    let cols: Vec<(u64, u16, u16, u32)> = (0..ncol).map(|j| { let o = desc0 + j * 24; (rd64(&toc, o), rd16(&toc, o + 16), rd16(&toc, o + 18), rd32(&toc, o + 20)) }).collect();
    let has = |c: u64| cols.iter().any(|x| x.0 == c);
    ensure!(has(COL_NAME), "{}: no name column", a.label);

    let mut by_name: HashMap<u64, Change> = changes.into_iter().map(|c| (c.name, c)).collect();
    let mut items = Vec::new();
    for (e, raw) in a.entries.iter().zip(raws) {
        let align = (1u64 << e.offset.trailing_zeros().min(16)).max(16);
        match by_name.remove(&e.name) {
            None => items.push(Item { raw, src: Ok((e.offset, e.stored)), size: e.size, ty: e.ty, align }),
            Some(c) => items.push(new_item(raw, c, &has, align)?),
        }
    }
    let mut added: Vec<Change> = by_name.into_values().collect();
    added.sort_by_key(|c| (c.hash32.unwrap_or(0), c.name));
    for c in added {
        let mut raw: RawValues = vec![(COL_NAME, c.name.to_le_bytes().to_vec())];
        if let (true, Some(h32)) = (has(COL_HASH32), c.hash32) {
            raw.push((COL_HASH32, h32.to_le_bytes().to_vec()));
        }
        // a location record of the archive's own kind; its fields are filled in at layout
        let loc = if has(COL_LOC) { (COL_LOC, vec![0; 24]) } else if has(COL_LOC_ALT) { (COL_LOC_ALT, vec![0; 16]) } else { bail!("{}: only resource locations; adding to it is not supported", a.label) };
        raw.push(loc);
        items.push(new_item(raw, c, &has, 0x1000)?);
    }

    // data layout: right after the TOC, each entry at its alignment
    let (toc_bytes, offsets) = {
        // the TOC's size does not depend on the offsets: lay it out once with zeros, then for real
        let probe = serialize(&toc, h, &cols, nmain, &items, &vec![0; items.len()])?;
        let mut at = align(probe.len(), 16) as u64;
        let mut offsets = vec![0u64; items.len()];
        let mut order: Vec<usize> = (0..items.len()).collect();
        order.sort_by_key(|&i| match &items[i].src { Ok((o, _)) => (0, *o), Err(_) => (1, i as u64) });
        for i in order {
            at = at.div_ceil(items[i].align) * items[i].align;
            offsets[i] = at;
            at += stored_len(&items[i]);
        }
        (serialize(&toc, h, &cols, nmain, &items, &offsets)?, offsets)
    };
    out.write_all(&toc_bytes)?;
    let mut pos = toc_bytes.len() as u64;
    let mut src = std::fs::File::open(&a.path)?;
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|&i| offsets[i]);
    for i in order {
        ensure!(offsets[i] >= pos, "layout error: entry at 0x{:X} before 0x{pos:X}", offsets[i]);
        out.write_all(&vec![0u8; (offsets[i] - pos) as usize])?;
        match &items[i].src {
            Ok((off, len)) => {
                src.seek(SeekFrom::Start(a.base + off))?;
                let n = std::io::copy(&mut (&mut src).take(*len), out)?;
                ensure!(n == *len, "{}: short read", a.label);
            }
            Err(bytes) => out.write_all(bytes)?,
        }
        pos = offsets[i] + stored_len(&items[i]);
    }
    Ok(())
}

fn stored_len(it: &Item) -> u64 {
    match &it.src { Ok((_, n)) => *n, Err(b) => b.len() as u64 }
}

/// An entry with new contents: its values with the cipher dropped and the chunk table replaced.
fn new_item(mut raw: RawValues, c: Change, has: &dyn Fn(u64) -> bool, alignment: u64) -> Result<Item> {
    let size = c.bytes.len() as u64;
    raw.retain(|(col, _)| matches!(*col, COL_NAME | COL_HASH32 | COL_LOC | COL_LOC_ALT | COL_LOC_RSC));
    let stored = if !c.raw && has(COL_CHUNKS) {
        let (data, table) = chunked(&c.bytes)?;
        let mut v = vec![0u8; 8];
        v[4..6].copy_from_slice(&(table.len() as u16).to_le_bytes());
        v[6] = 8; // as in every 1.0.2.1 archive
        v[7] = 3; // format 3
        for d in table {
            v.extend_from_slice(&d.to_le_bytes());
        }
        raw.push((COL_CHUNKS, v));
        data
    } else {
        let mut b = c.bytes;
        b.resize(align(b.len(), 16), 0);
        b
    };
    if let Some(r) = raw.iter_mut().find(|r| r.0 == COL_LOC_RSC) {
        // resources: u32[0] & 0x7FFFFFF0 = virtual block bytes, u32[1] & ~0xF = physical block bytes,
        // the low bits flags (3 in u32[1] everywhere in 1.0.2.1). A new size goes to the virtual block,
        // the physical one keeping its size: what text tables (no physical block) and an edited
        // virtual block need.
        let (w0, w1) = (rd32(&r.1, 0), rd32(&r.1, 4));
        let phys = (w1 & 0xFFFF_FFF0) as u64;
        let virt = size.checked_sub(phys).filter(|v| v % 16 == 0 && *v > 0 && *v <= 0x7FFF_FFF0);
        let virt = virt.with_context(|| format!("a resource of {size} bytes does not fit its physical block of {phys} bytes"))?;
        r.1[..4].copy_from_slice(&((w0 & 0x8000_000F) | virt as u32).to_le_bytes());
    }
    Ok(Item { raw, src: Err(stored), size, ty: c.ty, align: alignment })
}

/// Header and TOC for `items` at `offsets`, laid out as 0x14087AFF0 reads it.
fn serialize(toc: &[u8], h: &crate::rpf::Header, cols: &[(u64, u16, u16, u32)], nmain: usize, items: &[Item], offsets: &[u64]) -> Result<Vec<u8>> {
    let ncol = cols.len();
    let count = items.len();
    // chunks of section B, all but 1 (the key of an encrypted TOC)
    let n0 = h.chunk_dir_len() as usize;
    let b0 = 0x40 + align(n0 * 8, 16);
    let dir: Vec<(u16, usize)> = (0..n0).map(|i| (rd16(toc, 0x40 + i * 8), rd32(toc, 0x40 + i * 8 + 4) as usize)).collect();
    let mut kept: Vec<(u16, Vec<u8>)> = Vec::new();
    for &(id, off) in &dir {
        let end = dir.iter().map(|d| d.1).filter(|&o| o > off).min().unwrap_or(h.chunk_data_len() as usize);
        if id != 1 {
            kept.push((id, toc[b0 + off..b0 + end].to_vec()));
        }
    }
    // chunk 9 lists the types of the archive's entries (0xFF: none): { u8 count, u8 types[count] }
    if let Some(c9) = kept.iter_mut().find(|c| c.0 == 9) {
        let mut types: Vec<u8> = items.iter().map(|it| it.ty.unwrap_or(0xFF)).collect();
        types.sort_unstable();
        types.dedup();
        let mut v = vec![types.len() as u8];
        v.extend(&types);
        v.resize(c9.1.len().max(align(v.len(), 8)), 0);
        c9.1 = v;
    }
    let mut b = Vec::new();
    let mut a_dir = Vec::new();
    for (id, data) in &kept {
        a_dir.extend_from_slice(&id.to_le_bytes());
        a_dir.extend_from_slice(&[0, 0]);
        a_dir.extend_from_slice(&(b.len() as u32).to_le_bytes());
        b.extend_from_slice(data);
        b.resize(align(b.len(), 8), 0);
    }
    b.resize(align(b.len(), 16), 0);

    // column values per item, with locations filled in
    let mut values: Vec<Vec<Option<Vec<u8>>>> = vec![vec![None; count]; ncol];
    for (i, it) in items.iter().enumerate() {
        for (col, v) in &it.raw {
            let Some(j) = cols.iter().position(|c| c.0 == *col) else { continue };
            let mut v = v.clone();
            let (off, stored, size, ty) = (offsets[i], stored_len(it), it.size, it.ty.unwrap_or(0xFF));
            match *col {
                COL_LOC => {
                    let w0 = (rd64(&v, 0) & !0xFF_FFFF_FFFF & !(0xFF << 40)) | (off >> 4) | (ty as u64) << 40;
                    let w1 = (rd64(&v, 8) & !0xFF_FFFF_FFFF) | (stored >> 4);
                    let w2 = (rd64(&v, 16) & !0xFFF_FFFF_FFFF) | size;
                    v[..8].copy_from_slice(&w0.to_le_bytes());
                    v[8..16].copy_from_slice(&w1.to_le_bytes());
                    v[16..24].copy_from_slice(&w2.to_le_bytes());
                }
                COL_LOC_ALT => {
                    v[..4].copy_from_slice(&((stored >> 4) as u32).to_le_bytes());
                    v[4..8].copy_from_slice(&((off >> 4) as u32).to_le_bytes());
                    let w = (rd64(&v, 8) & !0xFFFF_FFFF_FFFF & !(0xFF << 48)) | size | (ty as u64) << 48;
                    v[8..16].copy_from_slice(&w.to_le_bytes());
                }
                COL_LOC_RSC => {
                    v[8..12].copy_from_slice(&((stored >> 4) as u32).to_le_bytes());
                    v[12..16].copy_from_slice(&((off >> 4) as u32).to_le_bytes());
                }
                _ => {}
            }
            ensure!(off >> 4 < 1 << 40 && stored >> 4 < 1 << 40, "entry past the location's range");
            values[j][i] = Some(v);
        }
    }
    // dictionaries: equal values share a row; chunk values (each points at its own table) and locations
    // (so the layout does not depend on the offsets) never do
    let mut rows: Vec<Vec<Vec<u8>>> = vec![Vec::new(); ncol];
    let mut index: Vec<Vec<Option<usize>>> = vec![vec![None; count]; ncol];
    for j in 0..ncol {
        let stride = cols[j].1 as usize;
        let mut seen: HashMap<Vec<u8>, usize> = HashMap::new();
        for i in 0..count {
            if let Some(v) = &values[j][i] {
                let key = v[..stride].to_vec();
                let unique = matches!(cols[j].0, COL_CHUNKS | COL_LOC | COL_LOC_ALT | COL_LOC_RSC);
                let r = if unique { None } else { seen.get(&key).copied() };
                let r = r.unwrap_or_else(|| { rows[j].push(v.clone()); seen.insert(key, rows[j].len() - 1); rows[j].len() - 1 });
                index[j][i] = Some(r);
            }
        }
    }
    let max_rows = rows.iter().map(Vec::len).max().unwrap_or(0);
    let w: usize = if max_rows < 0xFF { 1 } else if max_rows < 0xFFFF { 2 } else { 4 };
    let null = if w == 4 { u32::MAX as usize } else { (1 << (8 * w)) - 1 };

    let desc = align(0x40 + a_dir.len().div_ceil(16) * 16 + b.len(), 16);
    let idx = align(desc + ncol * 24, w);
    let data = align(idx + nmain * count * w, 8);
    // main values, then chunk tables
    let mut vals = Vec::new();
    let mut offs = vec![0u32; ncol];
    let mut chunk_rows = Vec::new();
    for j in 0..nmain {
        vals.resize(align(vals.len(), 8), 0);
        offs[j] = vals.len() as u32;
        let stride = cols[j].1 as usize;
        for r in &rows[j] {
            if cols[j].0 == COL_CHUNKS {
                chunk_rows.push((data + vals.len(), r[stride..].to_vec()));
            }
            vals.extend_from_slice(&r[..stride]);
        }
    }
    for (at, table) in chunk_rows {
        vals.resize(align(vals.len(), 8), 0);
        let rel = (data + vals.len() - at) as u32;
        vals[at - data..at - data + 4].copy_from_slice(&rel.to_le_bytes());
        vals.extend_from_slice(&table);
    }
    let end = align(data + vals.len(), 16);
    let tidx = align(end, w);
    let tdata = align(tidx + (ncol - nmain) * count * w, 8);
    let mut tvals = Vec::new();
    for j in nmain..ncol {
        tvals.resize(align(tvals.len(), 8), 0);
        offs[j] = tvals.len() as u32;
        for r in &rows[j] {
            tvals.extend_from_slice(&r[..cols[j].1 as usize]);
        }
    }
    let size = align(tdata + tvals.len(), 16);

    let mut t = vec![0u8; size];
    t[..0x40].copy_from_slice(&h.raw);
    t[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    t[8..12].copy_from_slice(&(end as u32).to_le_bytes());
    t[0x1A..0x1C].copy_from_slice(&(kept.len() as u16).to_le_bytes());
    t[0x1C..0x20].copy_from_slice(&(b.len() as u32).to_le_bytes());
    t[0x24..0x28].copy_from_slice(&(count as u32).to_le_bytes());
    t[0x2C] = w as u8;
    t[0x2E] = 0; // TOC in the clear
    t[0x40..0x40 + a_dir.len()].copy_from_slice(&a_dir);
    let bstart = 0x40 + a_dir.len().div_ceil(16) * 16;
    t[bstart..bstart + b.len()].copy_from_slice(&b);
    for (j, c) in cols.iter().enumerate() {
        let o = desc + j * 24;
        t[o..o + 8].copy_from_slice(&c.0.to_le_bytes());
        t[o + 8..o + 12].copy_from_slice(&(rows[j].len() as u32).to_le_bytes());
        t[o + 12..o + 16].copy_from_slice(&offs[j].to_le_bytes());
        t[o + 16..o + 18].copy_from_slice(&c.1.to_le_bytes());
        t[o + 18..o + 20].copy_from_slice(&c.2.to_le_bytes());
        t[o + 20..o + 24].copy_from_slice(&c.3.to_le_bytes());
    }
    let put = |t: &mut [u8], at: usize, v: usize| match w {
        1 => t[at] = v as u8,
        2 => t[at..at + 2].copy_from_slice(&(v as u16).to_le_bytes()),
        _ => t[at..at + 4].copy_from_slice(&(v as u32).to_le_bytes()),
    };
    for i in 0..count {
        for j in 0..ncol {
            let (base, nc, jj) = if j < nmain { (idx, nmain, j) } else { (tidx, ncol - nmain, j - nmain) };
            put(&mut t, base + (i * nc + jj) * w, index[j][i].unwrap_or(null));
        }
    }
    t[data..data + vals.len()].copy_from_slice(&vals);
    t[tdata..tdata + tvals.len()].copy_from_slice(&tvals);
    Ok(t)
}

/// What `name` (as shown: with its type's extension, or a full name) is in `a`: its hash, type and joaat.
pub fn naming(exe: &Exe, name: &str) -> (u64, Option<u8>, Option<u32>) {
    let lower = name.to_ascii_lowercase().replace('\\', "/");
    if let Some((stem, ext)) = lower.rsplit_once('.') {
        if let Some(ty) = (0..=255u8).find(|&t| exe.ext(t) == Some(ext)) {
            return (crate::hash::name64(stem), Some(ty), Some(crate::hash::joaat(stem)));
        }
    }
    (crate::hash::name64(&lower), None, Some(crate::hash::joaat(&lower)))
}

/// Opens the archive `out` was written to, to check what was written.
#[cfg(not(target_arch = "wasm32"))]
pub fn check(exe: &Exe, path: &std::path::Path) -> Result<Archive> {
    Archive::open(exe, path).context("reading back the archive written")
}

/// A plaintext archive file with columns `cols` (hash, stride; sorted) and no entries: a start for
/// `rebuild` (tests).
#[doc(hidden)]
pub fn empty_archive(path: &std::path::Path, cols: &[(u64, u16)]) {
    let size = align(0x40 + cols.len() * 24, 16);
    let mut b = vec![0u8; size];
    b[..4].copy_from_slice(b"9FPR");
    b[4..8].copy_from_slice(&(size as u32).to_le_bytes());
    b[8..12].copy_from_slice(&(size as u32).to_le_bytes());
    b[0x18..0x1A].copy_from_slice(&0x7A00u16.to_le_bytes());
    b[0x20..0x22].copy_from_slice(&(cols.len() as u16).to_le_bytes());
    b[0x2C] = 1;
    b[0x2D] = 0x0F;
    for (j, (h, stride)) in cols.iter().enumerate() {
        b[0x40 + j * 24..0x48 + j * 24].copy_from_slice(&h.to_le_bytes());
        b[0x50 + j * 24..0x52 + j * 24].copy_from_slice(&stride.to_le_bytes());
    }
    std::fs::write(path, b).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rpf::{COL_CHUNKS, COL_HASH32, COL_LOC, COL_NAME};

    #[test]
    fn archives_round_trip_through_rebuilds() {
        let exe = Exe::empty();
        let dir = std::env::temp_dir().join(format!("vicerpf-write-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (p0, p1, p2) = (dir.join("0.rpf"), dir.join("1.rpf"), dir.join("2.rpf"));
        empty_archive(&p0, &[(COL_LOC, 24), (COL_NAME, 8), (COL_HASH32, 4), (COL_CHUNKS, 8)]);
        let a0 = Archive::open(&exe, &p0).unwrap();
        assert!(a0.entries.is_empty());
        // two entries: one compressible over several chunks, one small
        let big: Vec<u8> = (0..200_000u32).map(|i| (i / 7 % 251) as u8).collect();
        let (n1, n2) = (crate::hash::name64("data/big"), crate::hash::name64("small.txt"));
        let add = vec![
            Change { name: n1, hash32: Some(crate::hash::joaat("data/big")), ty: Some(11), bytes: big.clone(), raw: false },
            Change { name: n2, hash32: None, ty: None, bytes: b"hi".to_vec(), raw: false },
        ];
        rebuild(&exe, &a0, add, &mut std::fs::File::create(&p1).unwrap()).unwrap();
        let a1 = Archive::open(&exe, &p1).unwrap();
        assert_eq!(a1.entries.len(), 2);
        let get = |a: &Archive, n: u64| a.read(&exe, a.entries.iter().find(|e| e.name == n).unwrap()).unwrap();
        assert_eq!((get(&a1, n1), get(&a1, n2)), (big.clone(), b"hi".to_vec()));
        let e1 = a1.entries.iter().find(|e| e.name == n1).unwrap();
        assert_eq!((e1.ty, e1.chunks.len(), e1.hash32), (Some(11), 4, Some(crate::hash::joaat("data/big"))));
        // replace one: the other keeps its stored bytes
        let rep = vec![Change { name: n2, hash32: None, ty: None, bytes: b"changed".to_vec(), raw: true }];
        rebuild(&exe, &a1, rep, &mut std::fs::File::create(&p2).unwrap()).unwrap();
        let a2 = Archive::open(&exe, &p2).unwrap();
        assert_eq!((get(&a2, n1), get(&a2, n2)), (big, b"changed".to_vec()));
        let _ = std::fs::remove_dir_all(dir); // the archives stay mapped (Windows keeps them) until exit
    }
}
