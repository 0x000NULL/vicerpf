//! RPF9 archives (magic "9FPR"): header, encrypted column-store TOC, entries. See docs/FORMAT.md.

use crate::crypto;
use crate::exe::{Exe, MAGIC_DEC, MAGIC_ENC};
use anyhow::{bail, ensure, Context, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub const COL_CIPHER: u64 = 0x2860_30A3_58A7_89FB;
pub const COL_LOC: u64 = 0x33F7_0DFA_F2C5_0989;
pub const COL_LOC_RSC: u64 = 0xBA18_0AFB_232D_1B4B;
pub const COL_LOC_ALT: u64 = 0x4EAA_16DD_8299_95BC;
pub const COL_NAME: u64 = 0x73BC_B72D_CE74_F11F;
pub const COL_HASH32: u64 = 0xB707_6B62_45D3_5FB5;
pub const COL_CHUNKS: u64 = 0xE0C1_2D7A_5D48_84C5;
pub const COL_DIGEST: u64 = 0xB6F5_BDB2_C66D_A2E9; // trailer column: u64 per entry

#[derive(Clone, Debug)]
pub struct Cipher {
    pub key: u32,
    pub iv: [u8; 16],
    /// head, enc, skip, tail: see crypto::stripes
    pub stripes: [u64; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chunk {
    pub stored: u32,
    pub pad: u32,
    pub size: u32,
    pub codec: u8,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: u64,
    /// joaat of the same name (resources and typed files; see crate::hash)
    pub hash32: Option<u32>,
    /// file type: an index into the executable's extension table (0 = nested archive)
    pub ty: Option<u8>,
    pub offset: u64,
    pub stored: u64,
    pub size: u64,
    pub cipher: Option<Cipher>,
    pub chunks: Vec<Chunk>, // empty: stored as is
    /// trailer column 0xB6F5BDB2C66DA2E9
    pub digest: Option<u64>,
}

pub struct Header {
    pub raw: [u8; 0x40],
}

impl Header {
    fn u16(&self, o: usize) -> u16 {
        u16::from_le_bytes([self.raw[o], self.raw[o + 1]])
    }
    fn u32(&self, o: usize) -> u32 {
        u32::from_le_bytes(self.raw[o..o + 4].try_into().unwrap())
    }
    pub fn toc_size(&self) -> u32 { self.u32(4) }
    pub fn toc_end(&self) -> u32 { self.u32(8) }
    pub fn id(&self) -> u64 { u64::from_le_bytes(self.raw[0x10..0x18].try_into().unwrap()) }
    pub fn chunk_dir_len(&self) -> u16 { self.u16(0x1A) }
    pub fn chunk_data_len(&self) -> u32 { self.u32(0x1C) }
    pub fn columns(&self) -> u16 { self.u16(0x20) }
    pub fn trailer_columns(&self) -> u16 { self.u16(0x22) }
    pub fn entries(&self) -> u32 { self.u32(0x24) }
    pub fn index_width(&self) -> u8 { self.raw[0x2C] }
    pub fn crypt(&self) -> u8 { self.raw[0x2E] }
    pub fn digest_len(&self) -> u32 { self.u32(0x30) }
}

pub struct Archive {
    pub path: PathBuf,   // the file the bytes live in
    pub base: u64,       // where this archive starts in it (nested archives)
    pub label: String,   // shown path, e.g. levels.rpf/0123456789abcdef.rpf
    pub header: Header,
    pub entries: Vec<Entry>,
    pub columns: Vec<(u64, u32, u16)>, // hash, distinct values, stride
    pub len: u64,                      // bytes the archive spans (the file, or the parent's entry)
    /// TOC chunks (section B) by id, decrypted: 1 = key of the rest, 6 = signature, ...
    pub toc_chunks: Vec<(u16, Vec<u8>)>,
}

pub fn rd16(b: &[u8], o: usize) -> u16 { u16::from_le_bytes([b[o], b[o + 1]]) }
pub fn rd32(b: &[u8], o: usize) -> u32 { u32::from_le_bytes(b[o..o + 4].try_into().unwrap()) }
pub fn rd64(b: &[u8], o: usize) -> u64 { u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) }
pub fn align(x: usize, a: usize) -> usize { x.div_ceil(a) * a }

/// One chunk descriptor (0x14550DB40), by the chunk table's format byte.
pub fn chunk_desc(d: u64, fmt: u8) -> Result<Chunk> {
    let (lo, hi, top) = (d as u32, (d >> 32) as u32, (d >> 56) as u8);
    Ok(match fmt {
        2 => {
            let (pad, total) = ((hi >> 26) & 0xF, ((d >> 28) as u32) & 0xFFF_FFF0);
            Chunk { stored: total - pad, pad, size: (lo & 0xFF_FFFF) << 4, codec: top >> 6 }
        }
        3 => {
            let stored = 0x10000 - ((d >> 16) as u32 & 0xFFFF);
            Chunk { stored, pad: (d >> 16) as u32 & 0xF, size: 0x10000 - (lo & 0xFFFF), codec: (top >> 4) & 3 }
        }
        4 => {
            let (pad, total) = ((hi >> 20) & 0xF, ((d >> 24) as u32) & 0xFFF_FFF0);
            Chunk { stored: total - pad, pad, size: lo & 0xFFF_FFFF, codec: top & 3 }
        }
        _ => bail!("unknown chunk table format {fmt}"),
    })
}

impl Archive {
    pub fn open(exe: &Exe, path: &Path) -> Result<Archive> {
        let label = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let len = std::fs::metadata(path).with_context(|| format!("opening {}", path.display()))?.len();
        Archive::open_at(exe, path, 0, len, label)
    }

    pub fn open_at(exe: &Exe, path: &Path, base: u64, len: u64, label: String) -> Result<Archive> {
        let mut f = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        f.seek(SeekFrom::Start(base))?;
        let mut raw = [0u8; 0x40];
        f.read_exact(&mut raw).with_context(|| format!("reading the header of {label}"))?;
        ensure!(&raw[..4] == b"9FPR", "{label} is not an RPF9 archive");
        let header = Header { raw };
        let size = header.toc_size() as usize;
        ensure!(size >= 0x40 && size < 1 << 28, "{label}: implausible TOC size 0x{size:X}");
        let mut buf = vec![0u8; size];
        buf[..0x40].copy_from_slice(&raw);
        f.read_exact(&mut buf[0x40..])?;
        decrypt_toc(exe, &header, &mut buf).with_context(|| format!("decrypting the TOC of {label}"))?;
        let (entries, columns, _) = parse_toc(&header, &buf, false).with_context(|| format!("parsing the TOC of {label}"))?;
        let toc_chunks = toc_chunks(&header, &buf);
        Ok(Archive { path: path.to_path_buf(), base, label, header, entries, columns, len, toc_chunks })
    }

    /// The header and decrypted TOC, read again, and each entry's column values as stored (by column
    /// hash, the chunk column's value followed by its chunk table): what a rebuild starts from.
    pub fn raw_toc(&self, exe: &Exe) -> Result<(Vec<u8>, Vec<RawValues>)> {
        let mut f = File::open(&self.path)?;
        f.seek(SeekFrom::Start(self.base))?;
        let mut buf = vec![0u8; self.header.toc_size() as usize];
        f.read_exact(&mut buf)?;
        decrypt_toc(exe, &self.header, &mut buf)?;
        let (_, _, raw) = parse_toc(&self.header, &buf, true)?;
        Ok((buf, raw))
    }

    /// The entry's bytes as stored.
    pub fn read_raw(&self, e: &Entry) -> Result<Vec<u8>> {
        let mut f = File::open(&self.path)?;
        f.seek(SeekFrom::Start(self.base + e.offset))?;
        let mut data = vec![0u8; e.stored as usize];
        f.read_exact(&mut data).with_context(|| format!("reading {:016x}", e.name))?;
        Ok(data)
    }

    /// The entry's bytes: decrypted and decompressed.
    pub fn read(&self, exe: &Exe, e: &Entry) -> Result<Vec<u8>> {
        let mut data = self.read_raw(e)?;
        // Some entries carry zero bytes ahead of their chunks (16 in those seen): the chunks end the stored
        // data, and the cipher's stripes and counter start with them.
        let chunked: usize = e.chunks.iter().map(|c| (c.stored + c.pad) as usize).sum();
        let mut pos = if e.chunks.is_empty() { 0 } else { data.len().checked_sub(chunked).context("chunks larger than the stored data")? };
        if let Some(c) = &e.cipher {
            let key = exe.key(c.key, MAGIC_ENC)?;
            if let Some(first) = e.chunks.first().filter(|c| c.codec == 3) {
                // the first encrypted zlib entry settles which tables encrypt
                let span = pos..pos + first.stored as usize;
                exe.settle_enc(|t| {
                    let mut d = data[span.clone()].to_vec();
                    crypto::ctr_stripes(t, key, &c.iv, &mut d, c.stripes);
                    flate2::read::ZlibDecoder::new(&d[..]).read_to_end(&mut Vec::new()).is_ok()
                });
            }
            crypto::ctr_stripes(exe.enc(), key, &c.iv, &mut data[pos..], c.stripes);
        }
        if e.chunks.is_empty() {
            if e.size > e.stored {
                // shortcut: told apart by size, not by the game's own flag (not located); entries
                // without a chunk table that grow are one raw deflate stream (seen: RBF0 files).
                let mut out = Vec::with_capacity(e.size as usize);
                flate2::read::DeflateDecoder::new(&data[..]).read_to_end(&mut out).context("deflate entry")?;
                ensure!(out.len() as u64 == e.size, "deflate entry inflated to {} bytes, not {}", out.len(), e.size);
                return Ok(out);
            }
            data.truncate(e.size as usize); // stored sizes are padded to 16
            return Ok(data);
        }
        let mut out = Vec::with_capacity(e.size as usize);
        for c in &e.chunks {
            let piece = data.get(pos..pos + c.stored as usize).context("chunk past the stored data")?;
            match c.codec {
                0 => out.extend_from_slice(&piece[..(c.size as usize).min(piece.len())]),
                3 => {
                    let before = out.len();
                    flate2::read::ZlibDecoder::new(piece).read_to_end(&mut out).with_context(|| {
                        format!("zlib chunk at +{pos} ({} -> {} bytes)", c.stored, c.size)
                    })?;
                    ensure!(out.len() - before == c.size as usize, "zlib chunk inflated to another size");
                }
                // shortcut: other codecs (seen as BCPack-style texture chunks) are kept as stored; decode them once identified.
                _ => bail!("chunk codec {} is not supported yet", c.codec),
            }
            pos += (c.stored + c.pad) as usize;
        }
        Ok(out)
    }

    /// A nested archive stored in `e`, opened in place and shown as `label/name`.
    pub fn nested(&self, exe: &Exe, e: &Entry, name: &str) -> Result<Archive> {
        ensure!(e.cipher.is_none() && e.chunks.is_empty(), "nested archive {:016x} is encrypted or compressed", e.name);
        Archive::open_at(exe, &self.path, self.base + e.offset, e.stored, format!("{}/{name}", self.label))
    }

    /// Whether `e` holds an archive (first bytes "9FPR"), without decoding it.
    pub fn is_archive(&self, e: &Entry) -> bool {
        if e.cipher.is_some() || !e.chunks.is_empty() || e.stored < 0x40 {
            return false;
        }
        let mut magic = [0u8; 4];
        File::open(&self.path)
            .and_then(|mut f| f.seek(SeekFrom::Start(self.base + e.offset)).and_then(|_| f.read_exact(&mut magic)))
            .is_ok_and(|_| &magic == b"9FPR")
    }
}

/// The chunks of section B: each runs from its offset to the next one's (or the end of B).
fn toc_chunks(h: &Header, buf: &[u8]) -> Vec<(u16, Vec<u8>)> {
    let n = h.chunk_dir_len() as usize;
    let b = 0x40 + align(n * 8, 16);
    let b_len = h.chunk_data_len() as usize;
    let dir: Vec<(u16, usize)> = (0..n).map(|i| (rd16(buf, 0x40 + i * 8), rd32(buf, 0x40 + i * 8 + 4) as usize)).collect();
    dir.iter()
        .filter_map(|&(id, off)| {
            let end = dir.iter().map(|d| d.1).filter(|&o| o > off).min().unwrap_or(b_len);
            buf.get(b + off..b + end.min(b_len)).map(|c| (id, c.to_vec()))
        })
        .collect()
}

fn decrypt_toc(exe: &Exe, h: &Header, buf: &mut [u8]) -> Result<()> {
    let crypt = h.crypt();
    if crypt == 0 {
        return Ok(());
    }
    // 0x140A34890: header +0x2E >> 1 picks the key and fixed IV (0x140A349A0), bit 0 set = the A and B
    // spans as one stream
    let key = match crypt >> 1 {
        4 => 0x1000_0001,
        1 => 1,
        other => bail!("TOC cipher type {other} is not known"),
    };
    ensure!(crypt & 1 == 1, "TOC cipher mode {} is not known", crypt & 1);
    ensure!(buf.len() >= 0x50, "TOC too short");
    let k = exe.key(key, MAGIC_DEC)?;
    let iv = &exe.toc_iv(crypt >> 1, k, buf[0x40..0x50].try_into().unwrap())?;
    let a_end = 0x40 + align(h.chunk_dir_len() as usize * 8, 16);
    let ab_end = a_end + h.chunk_data_len() as usize - h.digest_len() as usize;
    let end = h.toc_end() as usize;
    ensure!(ab_end <= end && end <= buf.len() && (ab_end - 0x40) % 16 == 0, "TOC spans out of range");
    crypto::cbc_decrypt(exe.dec(), k, iv, &mut buf[0x40..ab_end]);
    // chunk 1 = { u32 key, u16 alg, iv[16] } for the rest of the TOC (0x1406BD040)
    let n = h.chunk_dir_len() as usize;
    if let Some(i) = (0..n).find(|i| rd16(buf, 0x40 + i * 8) == 1) {
        let at = a_end + rd32(buf, 0x40 + i * 8 + 4) as usize;
        let key = rd32(buf, at);
        let iv: [u8; 16] = buf[at + 6..at + 22].try_into().unwrap();
        ensure!((end - ab_end) % 16 == 0 && (buf.len() - end) % 16 == 0, "TOC rest is not whole blocks");
        crypto::cbc_decrypt(exe.dec(), exe.key(key, MAGIC_DEC)?, &iv, &mut buf[ab_end..end]);
        // the trailer is a second stream with the same key and IV (0x1408EC360)
        crypto::cbc_decrypt(exe.dec(), exe.key(key, MAGIC_DEC)?, &iv, &mut buf[end..]);
    }
    Ok(())
}

type Columns = Vec<(u64, u32, u16)>;
/// One entry's values: (column hash, bytes).
pub type RawValues = Vec<(u64, Vec<u8>)>;

fn parse_toc(h: &Header, buf: &[u8], keep_raw: bool) -> Result<(Vec<Entry>, Columns, Vec<RawValues>)> {
    let (ncol, ntr, count, w) = (h.columns() as usize, h.trailer_columns() as usize, h.entries() as usize, h.index_width() as usize);
    ensure!(matches!(w, 1 | 2 | 4) && ntr <= ncol, "unexpected column layout");
    // shortcut: only the 16-byte section alignment every 1.0.2.1 archive uses (header +0x2D bit 0)
    ensure!(h.raw[0x2D] & 1 == 1, "section alignment flag 0 is not supported");
    // the layout 0x14087AFF0 computes
    let desc = align(0x40 + align(h.chunk_dir_len() as usize * 8, 16) + h.chunk_data_len() as usize, 16);
    let idx = align(desc + ncol * 24, w);
    let nmain = ncol - ntr;
    let data = align(idx + nmain * count * w, 8);
    let end = h.toc_end() as usize;
    let tidx = align(end, w);
    let tdata = align(tidx + ntr * count * w, 8);
    ensure!(tdata <= buf.len() && data <= end, "TOC sections out of range");
    let cols: Vec<(u64, u32, u32, u16)> =
        (0..ncol).map(|j| { let o = desc + j * 24; (rd64(buf, o), rd32(buf, o + 8), rd32(buf, o + 12), rd16(buf, o + 16)) }).collect();
    let find = |hash: u64| cols.iter().position(|c| c.0 == hash);
    let null = if w == 4 { u32::MAX as usize } else { (1usize << (8 * w)) - 1 };
    // where entry e's value of column j lives (0x140038300), None when absent
    let value = |e: usize, j: usize| -> Option<usize> {
        let (ib, vb, nc, jj) = if j < nmain { (idx, data, nmain, j) } else { (tidx, tdata, ntr, j - nmain) };
        let o = ib + (e * nc + jj) * w;
        let i = match w { 1 => buf[o] as usize, 2 => rd16(buf, o) as usize, _ => rd32(buf, o) as usize };
        let at = vb + cols[j].2 as usize + i * cols[j].3 as usize;
        (i != null && at + cols[j].3 as usize <= buf.len()).then_some(at)
    };
    let (name, hash32, cipher, chunks) = (find(COL_NAME), find(COL_HASH32), find(COL_CIPHER), find(COL_CHUNKS));
    let (loc, rsc, alt, digest) = (find(COL_LOC), find(COL_LOC_RSC), find(COL_LOC_ALT), find(COL_DIGEST));
    let mut entries = Vec::with_capacity(count);
    let mut raws = Vec::new();
    for e in 0..count {
        let get = |c: Option<usize>| c.and_then(|j| value(e, j));
        if keep_raw {
            raws.push(
                (0..ncol)
                    .filter_map(|j| {
                        let o = value(e, j)?;
                        let mut v = buf[o..o + cols[j].3 as usize].to_vec();
                        if cols[j].0 == COL_CHUNKS {
                            let (rel, n) = (rd32(buf, o) as usize, rd16(buf, o + 4) as usize);
                            v.extend_from_slice(buf.get(o + rel..o + rel + n * 8)?);
                        }
                        Some((cols[j].0, v))
                    })
                    .collect(),
            );
        }
        // location: 0x1400C6950 (offset), 0x141330AD0 (stored), 0x141331670 (size); type byte: 0x14056ED70
        let (offset, stored, size, ty) = if let Some(o) = get(rsc) {
            ((rd32(buf, o + 12) as u64) << 4, (rd32(buf, o + 8) as u64) << 4,
             (rd32(buf, o + 4) & 0xFFFF_FFF0) as u64 + (rd32(buf, o) & 0x7FFF_FFF0) as u64, buf[o + 0x10])
        } else if let Some(o) = get(loc) {
            ((rd64(buf, o) & 0xFF_FFFF_FFFF) << 4, (rd64(buf, o + 8) & 0xFF_FFFF_FFFF) << 4, rd64(buf, o + 16) & 0xFFF_FFFF_FFFF, buf[o + 5])
        } else if let Some(o) = get(alt) {
            ((rd32(buf, o + 4) as u64) << 4, (rd32(buf, o) as u64) << 4, rd64(buf, o + 8) & 0xFFFF_FFFF_FFFF, buf[o + 0xE])
        } else {
            bail!("entry {e} has no location");
        };
        let cipher = match get(cipher) {
            Some(o) => {
                let (key, alg) = (rd32(buf, o), rd16(buf, o + 4));
                ensure!(alg == 0x11, "entry {e}: file cipher alg 0x{alg:X} is not known");
                Some(Cipher { key, iv: buf[o + 6..o + 22].try_into().unwrap(), stripes: std::array::from_fn(|i| rd64(buf, o + 0x18 + i * 8)) })
            }
            None => None,
        };
        let chunks = match get(chunks) {
            Some(o) => {
                let (rel, n, fmt) = (rd32(buf, o) as usize, rd16(buf, o + 4) as usize, buf[o + 7]);
                let t = o + rel;
                ensure!(t + n * 8 <= buf.len(), "entry {e}: chunk table out of range");
                (0..n).map(|k| chunk_desc(rd64(buf, t + k * 8), fmt)).collect::<Result<_>>()?
            }
            None => Vec::new(),
        };
        entries.push(Entry {
            name: get(name).map(|o| rd64(buf, o)).unwrap_or(e as u64),
            hash32: get(hash32).map(|o| rd32(buf, o)),
            ty: (ty != 0xFF).then_some(ty),
            offset,
            stored,
            size,
            cipher,
            chunks,
            digest: get(digest).map(|o| rd64(buf, o)),
        });
    }
    Ok((entries, cols.iter().map(|c| (c.0, c.1, c.3)).collect(), raws))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_descriptors_decode_like_the_game() {
        // appdata0.rpf's two files: 494 bytes (+2 pad) inflating to 976, and 0x1266 (+0xA) to 0x4BC0... as zlib
        assert_eq!(chunk_desc(0x3000_0000_FE12_FC30, 3).unwrap(), Chunk { stored: 494, pad: 2, size: 976, codec: 3 });
        let c = chunk_desc(0x3000_0000_ED98_B440, 3).unwrap();
        assert_eq!((c.stored + c.pad, c.size, c.codec), (0x1270, 0x4BC0, 3));
        assert!(chunk_desc(0, 9).is_err());
    }
}
