//! Rebuilding archives with entries replaced or added.
//!
//! The executable holds only the decrypting direction of the TOC keys, so a rebuilt TOC is written in
//! the clear (header +0x2E = 0) and without chunk 1, which is what makes the game decrypt the rest of a
//! TOC (0x1408EC210). Entries left alone keep their stored bytes and column values (cipher, chunk
//! table, trailer digest); only their location changes. New contents are stored, unencrypted, in the
//! form of the entry they replace (`Form`): as they are, in 64 KB chunks, or as a resource's blocks.
//! The column set stays the
//! archive's own; header +0x0C and +0x28 are kept (the game does not use them). The old signature
//! (chunk 6) is kept but no longer matches: the game loads the archive only with its signature check
//! off (tools/modloader).

use crate::exe::Exe;
use crate::rpf::{align, chunk_word, rd16, rd32, rd64, Archive, Chunk, RawValues, COL_CHUNKS, COL_HASH32, COL_LOC, COL_LOC_ALT, COL_LOC_RSC, COL_NAME};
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

/// The zero bytes every resource of the game's archives has ahead of its chunks.
const LEAD: usize = 16;

/// How an entry's contents are stored. The game reads an entry by its kind, so new contents take the
/// form of the entry they replace: a resource stored as a file, or a sound given a chunk table, does
/// not load.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Form {
    /// as they are, without a chunk table (sounds, nested archives)
    Plain,
    /// one raw deflate stream, without a chunk table (entries whose size exceeds their stored bytes)
    Deflate,
    /// 64 KB chunks, zlib or stored (ordinary files), under descriptors of this format: 3, or 4 in the
    /// eight archives (levels.rpf's downtown_south ones) whose every table is of format 4
    Chunks(u8),
    /// 16 zero bytes, then a chunk per piece of each memory block, zlib or stored, under descriptors of
    /// this format: 2, or 4 in those eight archives
    Resource(u8),
}

fn form_of(e: &crate::rpf::Entry, raw: &RawValues) -> Form {
    if raw.iter().any(|r| r.0 == COL_LOC_RSC) {
        Form::Resource(e.chunk_fmt)
    } else if e.chunk_fmt != 0 {
        Form::Chunks(e.chunk_fmt)
    } else if e.size > e.stored {
        Form::Deflate
    } else {
        Form::Plain
    }
}

/// The chunks the game's archives store a resource block of `len` bytes in: pieces of `cap` bytes,
/// then the rest's whole 64 KiB part, then what remains ([262144, 4096] for 266,240 bytes). `cap` is
/// 32 MiB under format-2 tables and 8 MiB under format-4 ones; all 1,160,410 resources of 1.0.2.1 are
/// cut so. The game gives each chunk of a resource its own memory and maps the resource's pointers
/// through them (0x144DA62D0), and in its own files nothing lies across two chunks.
fn block_chunks(mut len: usize, cap: usize, out: &mut Vec<usize>) {
    while len >= cap {
        out.push(cap);
        len -= cap;
    }
    for part in [len & !0xFFFF, len & 0xFFFF] {
        if part != 0 {
            out.push(part);
        }
    }
}

fn zlib(piece: &[u8]) -> Result<Vec<u8>> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(piece)?;
    Ok(z.finish()?)
}

/// A chunk's codec and stored bytes: zlib (3) when `compress` and that is smaller, else the bytes as
/// they are (0), which is how the game's own archives choose for files and resources alike.
fn pack(piece: &[u8], compress: bool) -> Result<(u8, Vec<u8>)> {
    if compress {
        let z = zlib(piece)?;
        if z.len() < piece.len() {
            return Ok((3, z));
        }
    }
    Ok((0, piece.to_vec()))
}

/// Appends a chunk's stored bytes (padded to 16) to `out`, whose first `lead` bytes come before the
/// chunks, and its descriptor to `table`.
fn push_chunk(out: &mut Vec<u8>, lead: usize, table: &mut Vec<u64>, data: &[u8], size: usize, codec: u8, fmt: u8) -> Result<()> {
    let pad = align(data.len(), 16) - data.len();
    table.push(chunk_word(&Chunk { stored: data.len() as u32, pad: pad as u32, size: size as u32, codec }, fmt, (out.len() - lead) as u64)?);
    out.extend_from_slice(data);
    out.resize(out.len() + pad, 0);
    Ok(())
}

/// `bytes` as the game's archives hold an ordinary file: 64 KB chunks (`pack`) under descriptors of
/// format `fmt` (0x14550DB40). Without `compress` the stored bytes are the contents themselves, padded
/// to 16.
fn file_chunks(bytes: &[u8], fmt: u8, compress: bool) -> Result<(Vec<u8>, Vec<u64>)> {
    // shortcut: every file under a format-4 table in 1.0.2.1 (56 of them) is one chunk, so how the game
    // cuts a larger one there is not known; such a file is refused, not guessed at
    ensure!(fmt == 3 || bytes.len() <= CHUNK, "a file of {} bytes under a format-{fmt} chunk table: more than one chunk is not seen in the game's archives", bytes.len());
    let (mut out, mut table) = (Vec::new(), Vec::new());
    for piece in bytes.chunks(CHUNK) {
        let (codec, data) = pack(piece, compress)?;
        push_chunk(&mut out, 0, &mut table, &data, piece.len(), codec, fmt)?;
    }
    Ok((out, table))
}

/// `bytes` (a resource whose virtual block is its first `virt` bytes) as the game's archives hold a
/// resource: 16 zero bytes, then one chunk (`pack`) per piece of each block (`block_chunks`), the
/// virtual block first, under descriptors of format `fmt` (2 or 4). Every resource of the game's
/// archives is stored so; the game's DirectStorage requests for a resource start 16 bytes into it, so
/// one stored without those bytes is read 16 bytes late. Without `compress` the contents follow the
/// 16 bytes as they are.
fn resource_chunks(bytes: &[u8], virt: usize, fmt: u8, compress: bool) -> Result<(Vec<u8>, Vec<u64>)> {
    ensure!(virt <= bytes.len(), "virtual block past the resource's end");
    let cap = match fmt {
        2 => 0x200_0000,
        4 => 0x80_0000,
        _ => bail!("a resource under a format-{fmt} chunk table"),
    };
    let mut sizes = Vec::new();
    block_chunks(virt, cap, &mut sizes);
    block_chunks(bytes.len() - virt, cap, &mut sizes);
    let (mut out, mut table, mut at) = (vec![0u8; LEAD], Vec::new(), 0);
    for n in sizes {
        let (codec, data) = pack(&bytes[at..at + n], compress)?;
        push_chunk(&mut out, LEAD, &mut table, &data, n, codec, fmt)?;
        at += n;
    }
    Ok((out, table))
}

/// The stored bytes `Change::raw` gives contents: the contents as they are, padded to 16, after 16
/// zero bytes for a resource (`virt` > 0: the bytes of its virtual block, which like the physical
/// block is a multiple of 16). `mod live` writes them over the entry when a file changes.
pub fn raw_stored(bytes: &[u8], virt: u64) -> Result<Vec<u8>> {
    let lead = if virt > 0 { LEAD } else { 0 };
    ensure!(virt == 0 || virt as usize <= bytes.len() && virt % 16 == 0 && bytes.len() % 16 == 0, "a resource of {} bytes with a virtual block of {virt}", bytes.len());
    let mut b = vec![0u8; lead];
    b.extend_from_slice(bytes);
    b.resize(align(b.len(), 16), 0);
    Ok(b)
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
    // how the archive stores each type: what an added entry of that type takes
    let mut typed: HashMap<Option<u8>, Form> = HashMap::new();
    for (e, raw) in a.entries.iter().zip(raws) {
        let align = (1u64 << e.offset.trailing_zeros().min(16)).max(16);
        let form = form_of(e, &raw);
        typed.entry(e.ty).or_insert(form);
        match by_name.remove(&e.name) {
            None => items.push(Item { raw, src: Ok((e.offset, e.stored)), size: e.size, ty: e.ty, align }),
            Some(c) => items.push(new_item(raw, c, form, &has, align)?),
        }
    }
    let mut added: Vec<Change> = by_name.into_values().collect();
    added.sort_by_key(|c| (c.hash32.unwrap_or(0), c.name));
    for c in added {
        let form = match typed.get(&c.ty) {
            // a resource needs its own kind of location, with the sizes of its blocks: not written yet
            Some(Form::Resource(_)) => bail!("{}: adding a resource is not supported (replace one instead)", a.label),
            Some(f) => *f,
            None if c.raw || !has(COL_CHUNKS) => Form::Plain,
            // the archive's own table format: 4 where it has such tables
            None => Form::Chunks(if a.entries.iter().any(|e| e.chunk_fmt == 4) { 4 } else { 3 }),
        };
        let mut raw: RawValues = vec![(COL_NAME, c.name.to_le_bytes().to_vec())];
        if let (true, Some(h32)) = (has(COL_HASH32), c.hash32) {
            raw.push((COL_HASH32, h32.to_le_bytes().to_vec()));
        }
        // a location record of the archive's own kind; its fields are filled in at layout
        let loc = if has(COL_LOC) { (COL_LOC, vec![0; 24]) } else if has(COL_LOC_ALT) { (COL_LOC_ALT, vec![0; 16]) } else { bail!("{}: only resource locations; adding to it is not supported", a.label) };
        raw.push(loc);
        items.push(new_item(raw, c, form, &has, 0x1000)?);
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

/// An entry with new contents, stored in `form` (the form of the entry they replace): its values with
/// the cipher dropped and the chunk table replaced. `Change::raw` asks for no compression: every chunk
/// stored as it is.
fn new_item(mut raw: RawValues, c: Change, form: Form, has: &dyn Fn(u64) -> bool, alignment: u64) -> Result<Item> {
    let size = c.bytes.len() as u64;
    raw.retain(|(col, _)| matches!(*col, COL_NAME | COL_HASH32 | COL_LOC | COL_LOC_ALT | COL_LOC_RSC));
    let mut table = None;
    let stored = match form {
        Form::Resource(fmt) => {
            // u32[0] & 0x7FFFFFF0 = virtual block bytes, u32[1] & ~0xF = physical block bytes, the low
            // bits flags (3 in u32[1] everywhere in 1.0.2.1). A new size goes to the virtual block, the
            // physical one keeping its size: what text tables (no physical block) and an edited
            // virtual block need.
            let r = raw.iter_mut().find(|r| r.0 == COL_LOC_RSC).context("a resource without a resource location")?;
            let (w0, phys) = (rd32(&r.1, 0), (rd32(&r.1, 4) & 0xFFFF_FFF0) as u64);
            let virt = size.checked_sub(phys).filter(|v| v % 16 == 0 && *v > 0 && *v <= 0x7FFF_FFF0);
            let virt = virt.with_context(|| format!("a resource of {size} bytes does not fit its physical block of {phys} bytes"))?;
            r.1[..4].copy_from_slice(&((w0 & 0x8000_000F) | virt as u32).to_le_bytes());
            ensure!(has(COL_CHUNKS), "a resource in an archive without a chunk column");
            let (data, t) = resource_chunks(&c.bytes, virt as usize, fmt, !c.raw)?;
            table = Some((t, fmt));
            data
        }
        Form::Chunks(fmt) if has(COL_CHUNKS) => {
            let (data, t) = file_chunks(&c.bytes, fmt, !c.raw)?;
            table = Some((t, fmt));
            data
        }
        Form::Deflate => {
            ensure!(!c.raw, "an entry stored as a deflate stream cannot be stored uncompressed");
            let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
            z.write_all(&c.bytes)?;
            let mut z = z.finish()?;
            // shortcut: such an entry is told apart by its size exceeding its stored bytes (rpf.rs)
            ensure!(align(z.len(), 16) < c.bytes.len(), "contents that deflate does not shrink cannot replace a deflate-stored entry");
            z.resize(align(z.len(), 16), 0);
            z
        }
        Form::Plain | Form::Chunks(_) => {
            let mut b = c.bytes;
            b.resize(align(b.len(), 16), 0);
            b
        }
    };
    if let Some((t, fmt)) = table {
        let mut v = vec![0u8; 8];
        v[4..6].copy_from_slice(&(t.len() as u16).to_le_bytes());
        v[6] = 8; // as in every 1.0.2.1 archive
        v[7] = fmt;
        for d in t {
            v.extend_from_slice(&d.to_le_bytes());
        }
        raw.push((COL_CHUNKS, v));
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
    use crate::rpf::{chunk_desc, COL_CHUNKS, COL_HASH32, COL_LOC, COL_NAME};

    /// The chunk table of an item: (count, the byte 8, format) and its chunks.
    fn table_of(it: &Item) -> ((usize, u8, u8), Vec<Chunk>) {
        let t = &it.raw.iter().find(|r| r.0 == COL_CHUNKS).expect("a chunk table").1;
        let n = rd16(t, 4) as usize;
        ((n, t[6], t[7]), (0..n).map(|k| chunk_desc(rd64(t, 8 + 8 * k), t[7]).unwrap()).collect())
    }

    /// The contents an item's stored bytes hold, read as the game's archives are read.
    fn unpack(stored: &[u8], lead: usize, chunks: &[Chunk]) -> Vec<u8> {
        let (mut at, mut out) = (lead, Vec::new());
        for c in chunks {
            let piece = &stored[at..at + c.stored as usize];
            match c.codec {
                3 => { flate2::read::ZlibDecoder::new(piece).read_to_end(&mut out).unwrap(); }
                _ => out.extend_from_slice(piece),
            }
            at += (c.stored + c.pad) as usize;
        }
        assert_eq!(at, stored.len(), "the chunks end the stored bytes");
        out
    }

    /// A resource comes out as the game's archives hold one: 16 zero bytes, a zlib chunk per piece of
    /// each block under format-2 descriptors, and its new virtual size in its location.
    #[test]
    fn resources_are_stored_as_the_game_stores_them() {
        let cut = |n, cap| { let mut v = Vec::new(); block_chunks(n, cap, &mut v); v };
        assert_eq!(cut(266_240, 0x200_0000), [262_144, 4096]);
        assert_eq!(cut(2656, 0x200_0000), [2656]);
        assert_eq!(cut(3_866_624, 0x200_0000), [3_866_624]);
        assert_eq!(cut(35_090_432, 0x200_0000), [33_554_432, 1_507_328, 28_672]);
        assert_eq!(cut(9_895_936, 0x200_0000), [9_895_936]);
        assert_eq!(cut(9_895_936, 0x80_0000), [8_388_608, 1_507_328]); // under a format-4 table
        assert_eq!(cut(0, 0x200_0000), [0usize; 0]);

        let (virt, phys) = (0x1230usize, 0x2_0040usize);
        let bytes: Vec<u8> = (0..(virt + phys) as u32).map(|i| (i * 7 % 251) as u8).collect();
        let mut loc = vec![0u8; 24];
        loc[..4].copy_from_slice(&0x8000_1003u32.to_le_bytes()); // another virtual size, and flag bits
        loc[4..8].copy_from_slice(&(phys as u32 | 3).to_le_bytes());
        for (raw, fmt) in [(false, 2), (true, 2), (false, 4)] {
            let c = Change { name: 1, hash32: None, ty: Some(5), bytes: bytes.clone(), raw };
            let it = new_item(vec![(COL_NAME, vec![1; 8]), (COL_LOC_RSC, loc.clone())], c, Form::Resource(fmt), &|c| c == COL_CHUNKS, 16).unwrap();
            let Err(stored) = &it.src else { panic!("new contents") };
            let (head, chunks) = table_of(&it);
            assert_eq!(head, (3, 8, fmt));
            // zlib where it is smaller (the 64 bytes at the end are not), under the game's zlib header
            let codecs = if raw { [0, 0, 0] } else { [3, 3, 0] };
            assert_eq!(chunks.iter().map(|c| (c.size as usize, c.codec)).collect::<Vec<_>>(), [(virt, codecs[0]), (0x2_0000, codecs[1]), (0x40, codecs[2])]);
            assert!(stored[..16].iter().all(|&b| b == 0) && (raw || stored[16..18] == [0x78, 0xDA]));
            assert_eq!(unpack(stored, 16, &chunks), bytes);
            assert_eq!(rd32(&it.raw.iter().find(|r| r.0 == COL_LOC_RSC).unwrap().1, 0), 0x8000_0003 | virt as u32);
            if raw {
                // the contents themselves follow the 16 bytes: what `mod live` writes over
                assert_eq!((&stored[16..], &raw_stored(&bytes, virt as u64).unwrap()), (&bytes[..], stored));
            }
        }
        // a resource that does not fit its physical block is refused
        let c = Change { name: 1, hash32: None, ty: Some(5), bytes: vec![0; phys], raw: false };
        assert!(new_item(vec![(COL_LOC_RSC, loc.clone())], c, Form::Resource(2), &|c| c == COL_CHUNKS, 16).is_err());
    }

    /// New contents take the form of the entry they replace.
    #[test]
    fn files_keep_their_form() {
        let bytes: Vec<u8> = (0..150_000u32).map(|i| (i / 3 % 251) as u8).collect();
        let item = |form, raw| new_item(vec![(COL_NAME, vec![1; 8]), (COL_LOC, vec![0; 24])], Change { name: 1, hash32: None, ty: None, bytes: bytes.clone(), raw }, form, &|c| c == COL_CHUNKS, 16).unwrap();
        // an ordinary file: 64 KB chunks under format 3, zlib where that is smaller
        let it = item(Form::Chunks(3), false);
        let Err(stored) = &it.src else { panic!() };
        let (head, chunks) = table_of(&it);
        assert_eq!((head, chunks.iter().map(|c| c.size).collect::<Vec<_>>()), ((3, 8, 3), vec![0x10000, 0x10000, 150_000 - 0x20000]));
        assert_eq!(unpack(stored, 0, &chunks), bytes);
        // each descriptor says where its chunk starts, in units of 16 from bit 32
        let t = &it.raw.iter().find(|r| r.0 == COL_CHUNKS).unwrap().1;
        let starts: Vec<u64> = chunks.iter().scan(0, |at, c| { let s = *at; *at += (c.stored + c.pad) as u64; Some(s) }).collect();
        assert_eq!((0..3).map(|k| (rd64(t, 8 + 8 * k) >> 32 & 0xFFF_FFFF) << 4).collect::<Vec<_>>(), starts);
        // uncompressed: stored chunks, the contents themselves
        let it = item(Form::Chunks(3), true);
        let Err(stored) = &it.src else { panic!() };
        assert!(table_of(&it).1.iter().all(|c| c.codec == 0));
        assert_eq!((&stored[..150_000], &raw_stored(&bytes, 0).unwrap()), (&bytes[..], stored));
        // under a format-4 table a file is one chunk; a larger one is refused (not seen in the game's archives)
        let small = Change { name: 1, hash32: None, ty: None, bytes: bytes[..3000].to_vec(), raw: false };
        let it = new_item(vec![(COL_LOC, vec![0; 24])], small, Form::Chunks(4), &|c| c == COL_CHUNKS, 16).unwrap();
        let Err(stored) = &it.src else { panic!() };
        let (head, chunks) = table_of(&it);
        assert_eq!((head, unpack(stored, 0, &chunks)), ((1, 8, 4), bytes[..3000].to_vec()));
        let big = Change { name: 1, hash32: None, ty: None, bytes: bytes.clone(), raw: false };
        assert!(new_item(vec![(COL_LOC, vec![0; 24])], big, Form::Chunks(4), &|c| c == COL_CHUNKS, 16).is_err());
        // a sound or a nested archive: no chunk table, whatever the archive's columns
        let it = item(Form::Plain, false);
        let Err(stored) = &it.src else { panic!() };
        assert!(it.raw.iter().all(|r| r.0 != COL_CHUNKS) && stored[..150_000] == bytes[..]);
        // a deflate-stored entry: one raw deflate stream, smaller than the contents
        let it = item(Form::Deflate, false);
        let Err(stored) = &it.src else { panic!() };
        let mut out = Vec::new();
        flate2::read::DeflateDecoder::new(&stored[..]).read_to_end(&mut out).unwrap();
        assert!(it.raw.iter().all(|r| r.0 != COL_CHUNKS) && stored.len() < bytes.len() && out == bytes);
    }

    /// Against the game's own archives (VICERPF_GAME_DIR): every chunk descriptor is the one
    /// `chunk_word` writes, and every entry given its own contents back comes out in the form the game
    /// stores it in (table format, chunk sizes, leading bytes, location).
    #[test]
    #[ignore]
    fn the_games_entries_come_out_as_they_went_in() {
        let Ok(dir) = std::env::var("VICERPF_GAME_DIR") else { return };
        let dir = std::path::Path::new(&dir);
        let exe = Exe::load(&dir.join("game_scarlett_master.exe")).unwrap();
        let names = std::env::var("VICERPF_CHECK_ARCHIVES").unwrap_or("textures.rpf;common.rpf;audio.rpf".into());
        fn walk(exe: &Exe, a: &Archive, seen: &mut HashMap<Form, (usize, usize)>) {
            let (_, raws) = a.raw_toc(exe).unwrap();
            for (i, (e, raw)) in a.entries.iter().zip(&raws).enumerate() {
                let form = form_of(e, raw);
                let lead = if e.chunks.is_empty() { 0 } else { e.stored - e.chunks.iter().map(|c| (c.stored + c.pad) as u64).sum::<u64>() };
                if let Some(t) = raw.iter().find(|r| r.0 == COL_CHUNKS).map(|r| &r.1) {
                    assert_eq!(t[6], 8, "{}: chunk table byte 6", a.label);
                    let mut at = 0;
                    for (k, c) in e.chunks.iter().enumerate() {
                        // zlib only where it is smaller, else stored: no other codec
                        assert!(c.codec == 0 && c.stored == c.size || c.codec == 3 && c.stored < c.size, "{} entry {i} chunk {k}: codec {} for {} -> {} bytes", a.label, c.codec, c.size, c.stored);
                        assert_eq!(chunk_word(c, t[7], at).unwrap(), rd64(t, 8 + 8 * k), "{} entry {i} chunk {k} (format {})", a.label, t[7]);
                        at += (c.stored + c.pad) as u64;
                    }
                }
                // what the forms claim of the game's own entries
                match form {
                    Form::Resource(f) => assert!(matches!(f, 2 | 4) && lead == 16, "{} entry {i}: a resource in format {f}, lead {lead}", a.label),
                    Form::Chunks(f) => assert!(matches!(f, 3 | 4) && lead == 0, "{} entry {i}: a file in format {f}, lead {lead}", a.label),
                    _ => {}
                }
                let n = seen.entry(form).or_default();
                n.0 += 1;
                // its own contents back: a sample of each form in each archive (all would take hours)
                if a.is_archive(e) {
                    walk(exe, &a.nested(exe, e, &format!("{:016x}", e.name)).unwrap(), seen);
                } else if n.1 < 300 && e.size <= 8 << 20 && (n.1 < 40 || e.name % 97 == 0) {
                    n.1 += 1;
                    let bytes = a.read(exe, e).unwrap();
                    let it = new_item(raw.clone(), Change { name: e.name, hash32: e.hash32, ty: e.ty, bytes: bytes.clone(), raw: false }, form, &|c| c == COL_CHUNKS, 16).unwrap();
                    let Err(stored) = &it.src else { panic!() };
                    match form {
                        Form::Resource(_) | Form::Chunks(_) => {
                            let (head, chunks) = table_of(&it);
                            assert_eq!(head, (e.chunks.len(), 8, e.chunk_fmt), "{} entry {i}", a.label);
                            assert_eq!(chunks.iter().map(|c| c.size).collect::<Vec<_>>(), e.chunks.iter().map(|c| c.size).collect::<Vec<_>>(), "{} entry {i}: chunk sizes", a.label);
                            let new_lead = stored.len() - chunks.iter().map(|c| (c.stored + c.pad) as usize).sum::<usize>();
                            assert_eq!(new_lead as u64, lead, "{} entry {i}: leading bytes", a.label);
                            assert_eq!(unpack(stored, new_lead, &chunks), bytes, "{} entry {i}", a.label);
                        }
                        Form::Plain => assert_eq!((stored.len() as u64, &stored[..bytes.len()]), (e.stored, &bytes[..]), "{} entry {i}", a.label),
                        Form::Deflate => {
                            let mut out = Vec::new();
                            flate2::read::DeflateDecoder::new(&stored[..]).read_to_end(&mut out).unwrap();
                            assert!(stored.len() < bytes.len() && out == bytes, "{} entry {i}: deflate", a.label);
                        }
                    }
                    // the resource location's two size words stay as they were
                    if let (Some(new), Some(old)) = (it.raw.iter().find(|r| r.0 == COL_LOC_RSC), raw.iter().find(|r| r.0 == COL_LOC_RSC)) {
                        assert_eq!(new.1[..8], old.1[..8], "{} entry {i}: resource location", a.label);
                    }
                }
            }
        }
        for name in names.split(';') {
            let mut seen = HashMap::new(); // per form and table format: entries, and those given their contents back
            walk(&exe, &Archive::open(&exe, &dir.join(name)).unwrap(), &mut seen);
            let mut list: Vec<_> = seen.into_iter().collect();
            list.sort_by_key(|x| x.1 .0);
            for (form, (n, done)) in list {
                println!("{name}: {form:?}: {n} entries, {done} given their contents back");
            }
        }
    }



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
