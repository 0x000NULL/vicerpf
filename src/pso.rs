//! PSIN instance data (the LSCH kind: every PSIN in data.rpf) to XML and back.
//!
//! The PSIN section starts with a table of blocks, 16 bytes each { u32 type hash, u32 size, 0xAA x 8 },
//! then the blocks, each aligned to 16; the first block holds the root struct. A reference is a u64:
//! block number (from 1) in the low 12 bits, byte offset in the block from bit 20; 0 is null. The
//! LSCH schema gives each struct's members { name, offset, u8 type, u8 sub, u16 ref, u32 extra }; a
//! container's element is the member named 0x100 at index `ref`. Types (sizes from 57,105 structs,
//! values checked against the data):
//!
//! | type | value |
//! |---|---|
//! | 1 | bool |
//! | 16, 17, 18, 19, 20, 21, 22, 23 | s8, u8, s16, u16, s32, u32, s64, u64 |
//! | 32, 33, 48 | f16, f32, f64 |
//! | 49, 50, 51, 52, 53, 54 | 3, 2, 4, 4 floats (16, 8, 16, 16 bytes), 3x4 and 4x4 floats |
//! | 74, 75 | 32-bit name hash (joaat) |
//! | 96, 97, 98 | enum of 1, 2, 4 bytes; extra = the enum's hash (LENM) |
//! | 5 | struct inside this one; extra = its hash |
//! | 7 | reference to a struct (the block's type) |
//! | 80 | fixed array: extra elements |
//! | 82 | array { u64 ref, u16 count, u16 capacity } |
//! | 92 | array { u32 count, u32 capacity, u64 ref } |
//!
//! Other types (8, 12, 66, 68, 77, 79, 83, 99, 101, 113, 117, ...) are shown as hex. The XML holds
//! one element per value, in order; converting back walks the same order and writes only the values
//! whose text changed, in place, so an unedited file gives the same bytes. Array sizes and references
//! can not change.

use crate::psin::Dict;
use anyhow::{bail, ensure, Context, Result};
use std::collections::HashMap;
use std::fmt::Write as _;
use vicerpf_core::hash::joaat;

#[derive(Clone, Copy)]
struct Member {
    name: u32,
    off: u32,
    ty: u8,
    refi: u16,
    extra: u32,
}

struct Doc<'a> {
    d: &'a [u8],
    structs: HashMap<u32, (u32, Vec<Member>)>,
    enums: HashMap<u32, Vec<(i64, u32)>>,
    blocks: Vec<(u32, usize, usize)>,
}

fn rd<const N: usize>(d: &[u8], o: usize) -> Result<[u8; N]> {
    Ok(d.get(o..o + N).context("PSIN: read past the end")?.try_into().unwrap())
}

/// A value: where it is, its type, its byte length, and its enum (for enums).
struct Leaf {
    at: usize,
    ty: u8,
    len: usize,
    extra: u32,
}

struct Out<'a> {
    xml: Option<(String, &'a Dict<'a>)>,
    leaves: Vec<Leaf>,
}

fn size(ty: u8) -> Option<usize> {
    Some(match ty {
        1 | 16 | 17 | 96 => 1,
        18 | 19 | 32 | 97 => 2,
        20 | 21 | 33 | 74 | 75 | 98 => 4,
        22 | 23 | 48 | 50 | 7 => 8,
        49 | 51 | 52 | 82 | 92 => 16,
        53 => 48,
        54 => 64,
        _ => return None,
    })
}

fn f16_to_f32(h: u16) -> f32 {
    let (s, e, m) = ((h >> 15) as u32, ((h >> 10) & 0x1F) as u32, (h & 0x3FF) as u32);
    let bits = match (e, m) {
        (0, 0) => s << 31,
        (0, _) => {
            // subnormal: normalise
            let mut e = 127 - 15 + 1;
            let mut m = m;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            s << 31 | (e as u32) << 23 | (m & 0x3FF) << 13
        }
        (31, 0) => s << 31 | 0xFF << 23,
        (31, _) => s << 31 | 0xFF << 23 | m << 13,
        _ => s << 31 | (e + 127 - 15) << 23 | m << 13,
    };
    f32::from_bits(bits)
}

fn f32_to_f16(f: f32) -> u16 {
    let b = f.to_bits();
    let s = ((b >> 16) & 0x8000) as u16;
    let e = ((b >> 23) & 0xFF) as i32;
    let m = b & 0x7F_FFFF;
    if e == 0xFF {
        return s | 0x7C00 | if m != 0 { 0x200 } else { 0 };
    }
    let e2 = e - 127 + 15;
    if e2 >= 31 {
        return s | 0x7C00;
    }
    if e2 <= 0 {
        if e2 < -10 {
            return s;
        }
        let m = m | 0x80_0000;
        let shift = (14 - e2) as u32;
        let half = 1 << (shift - 1);
        let r = m >> shift;
        let rem = m & ((1 << shift) - 1);
        let r = if rem > half || (rem == half && r & 1 == 1) { r + 1 } else { r };
        return s | r as u16;
    }
    let r = (e2 as u32) << 10 | m >> 13;
    let rem = m & 0x1FFF;
    let r = if rem > 0x1000 || (rem == 0x1000 && r & 1 == 1) { r + 1 } else { r };
    s | r as u16
}

fn xml_name(dict: &Dict, h: u32) -> String {
    match (dict.0)(h) {
        Some(n) if n.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && n.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c)) => n,
        _ => format!("_0x{h:08X}"),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

impl<'a> Doc<'a> {
    fn parse(d: &'a [u8]) -> Result<Option<Doc<'a>>> {
        ensure!(d.starts_with(b"PSIN"), "not a PSIN file");
        let mut secs = HashMap::new();
        let mut p = 0;
        while p + 8 <= d.len() {
            let n = u32::from_be_bytes(rd(d, p + 4)?) as usize;
            if n < 8 || p + n > d.len() {
                break;
            }
            secs.insert(<[u8; 4]>::try_from(&d[p..p + 4]).unwrap(), (p, n));
            p += n;
        }
        let Some(&(o, n)) = secs.get(b"LSCH") else { return Ok(None) };
        let body = &d[o + 8..o + n];
        let (mut hdrs, mut q) = (Vec::new(), 0);
        while q + 32 <= body.len() && body[q + 16..q + 24] == [0xAA; 8] {
            hdrs.push((u32::from_le_bytes(rd(body, q)?), u32::from_le_bytes(rd(body, q + 24)?), u16::from_le_bytes(rd(body, q + 30)?)));
            q += 32;
        }
        let mut structs = HashMap::new();
        for (name, sz, cnt) in hdrs {
            let mut mems = Vec::new();
            for _ in 0..cnt {
                mems.push(Member {
                    name: u32::from_le_bytes(rd(body, q)?),
                    off: u32::from_le_bytes(rd(body, q + 4)?),
                    ty: body[q + 8],
                    refi: u16::from_le_bytes(rd(body, q + 10)?),
                    extra: u32::from_le_bytes(rd(body, q + 12)?),
                });
                q += 16;
            }
            structs.insert(name, (sz, mems));
        }
        let mut enums = HashMap::new();
        if let Some(&(o, n)) = secs.get(b"LENM") {
            for e in crate::psin::parse_lenm(&d[o + 8..o + n])? {
                enums.insert(e.name_hash, e.values.iter().map(|&(v, n)| (v, n as u32)).collect());
            }
        }
        let mut blocks = Vec::new();
        let mut p = 8;
        let mut hs = Vec::new();
        while p + 16 <= d.len() && d[p + 8..p + 16] == [0xAA; 8] {
            hs.push((u32::from_le_bytes(rd(d, p)?), u32::from_le_bytes(rd(d, p + 4)?) as usize));
            p += 16;
        }
        let mut at = (8 + 16 * hs.len()).next_multiple_of(16);
        for (t, n) in hs {
            ensure!(at + n <= d.len(), "PSIN block past the end");
            blocks.push((t, at, n));
            at = (at + n).next_multiple_of(16);
        }
        let doc = Doc { d, structs, enums, blocks };
        Ok(doc.blocks.first().filter(|b| doc.structs.contains_key(&b.0)).is_some().then_some(doc))
    }

    /// (block type, where it points, where its block ends), None for null.
    fn reference(&self, r: u64) -> Result<Option<(u32, usize, usize)>> {
        if r == 0 {
            return Ok(None);
        }
        let (bi, off) = ((r & 0xFFF) as usize, (r >> 20) as usize);
        let &(t, at, n) = self.blocks.get(bi.wrapping_sub(1)).with_context(|| format!("reference 0x{r:x}: no block {bi}"))?;
        ensure!(off <= n, "reference 0x{r:x} past its block");
        Ok(Some((t, at + off, at + n)))
    }

    fn stride(&self, m: &Member) -> Option<usize> {
        if m.ty == 5 { self.structs.get(&m.extra).map(|s| s.0 as usize) } else { size(m.ty) }
    }

    fn walk_struct(&self, name: u32, at: usize, depth: usize, out: &mut Out) -> Result<()> {
        ensure!(depth < 64, "PSIN nested too deep");
        let (sz, mems) = self.structs.get(&name).context("struct not in the schema")?;
        ensure!(at + *sz as usize <= self.d.len(), "struct past the end");
        let real: Vec<u32> = mems.iter().filter(|m| m.name != 0x100).map(|m| m.off).collect();
        for m in mems.iter().filter(|m| m.name != 0x100) {
            // a value's room: up to the next member, or the struct's end
            let room = real.iter().copied().filter(|&o| o > m.off).min().unwrap_or(*sz) - m.off;
            let tag = match &out.xml { Some((_, dict)) => xml_name(dict, m.name), None => String::new() };
            self.walk_value(m, mems, at + m.off as usize, room as usize, &tag, depth, out)?;
        }
        Ok(())
    }

    fn open(&self, out: &mut Out, depth: usize, tag: &str, attrs: &str) {
        if let Some((x, _)) = &mut out.xml {
            let _ = writeln!(x, "{}<{tag}{attrs}>", "  ".repeat(depth));
        }
    }
    fn close(&self, out: &mut Out, depth: usize, tag: &str) {
        if let Some((x, _)) = &mut out.xml {
            let _ = writeln!(x, "{}</{tag}>", "  ".repeat(depth));
        }
    }
    fn empty(&self, out: &mut Out, depth: usize, tag: &str, attrs: &str) {
        if let Some((x, _)) = &mut out.xml {
            let _ = writeln!(x, "{}<{tag}{attrs} />", "  ".repeat(depth));
        }
    }

    fn leaf(&self, out: &mut Out, depth: usize, tag: &str, at: usize, ty: u8, len: usize, extra: u32) {
        if let Some((x, dict)) = &mut out.xml {
            let text = self.show(at, ty, len, extra, Some(dict));
            let hex = if size(ty).is_none() { " hex=\"1\"" } else { "" };
            let _ = writeln!(x, "{}<{tag}{hex}>{}</{tag}>", "  ".repeat(depth), esc(&text));
        }
        out.leaves.push(Leaf { at, ty, len, extra });
    }

    #[allow(clippy::too_many_arguments)]
    fn walk_value(&self, m: &Member, mems: &[Member], at: usize, room: usize, tag: &str, depth: usize, out: &mut Out) -> Result<()> {
        let d = depth + 1;
        let name_of = |out: &Out, h: u32| match &out.xml { Some((_, dict)) => xml_name(dict, h), None => String::new() };
        match m.ty {
            5 if self.structs.contains_key(&m.extra) => {
                let t = name_of(out, m.extra);
                self.open(out, d, tag, &format!(" type=\"{t}\""));
                self.walk_struct(m.extra, at, d, out)?;
                self.close(out, d, tag);
            }
            7 => match self.reference(u64::from_le_bytes(rd(self.d, at)?))? {
                None => self.empty(out, d, tag, " null=\"1\""),
                Some((t, p, _)) if self.structs.contains_key(&t) => {
                    let tn = name_of(out, t);
                    self.open(out, d, tag, &format!(" type=\"{tn}\""));
                    self.walk_struct(t, p, d, out)?;
                    self.close(out, d, tag);
                }
                Some(_) => self.leaf(out, d, tag, at, 0, 8, 0),
            },
            80 | 82 | 92 => {
                let el = mems.get(m.refi as usize).filter(|e| e.name == 0x100).copied();
                let (count, base) = match m.ty {
                    80 => (m.extra as usize, Some(at)),
                    82 => {
                        let r = u64::from_le_bytes(rd(self.d, at)?);
                        let n = u16::from_le_bytes(rd(self.d, at + 8)?) as usize;
                        (n, self.reference(r)?.map(|x| x.1))
                    }
                    _ => {
                        let n = u32::from_le_bytes(rd(self.d, at)?) as usize;
                        let r = u64::from_le_bytes(rd(self.d, at + 8)?);
                        (n, self.reference(r)?.map(|x| x.1))
                    }
                };
                let stride = el.as_ref().and_then(|e| self.stride(e));
                match (el, stride, base) {
                    (Some(el), Some(stride), Some(base)) if count > 0 => {
                        ensure!(base + count * stride <= self.d.len(), "array past the end");
                        self.open(out, d, tag, &format!(" n=\"{count}\""));
                        for i in 0..count {
                            self.walk_value(&el, mems, base + i * stride, stride, "Item", d, out)?;
                        }
                        self.close(out, d, tag);
                    }
                    (_, _, _) if count == 0 => self.empty(out, d, tag, " n=\"0\""),
                    _ => self.leaf(out, d, tag, at, 0, if m.ty == 80 { room } else { 16 }, 0),
                }
            }
            t if size(t).is_some() => self.leaf(out, d, tag, at, t, size(t).unwrap(), m.extra),
            _ => self.leaf(out, d, tag, at, 0, room.min(self.d.len() - at), 0),
        }
        Ok(())
    }

    /// A value as text (with names when `dict` is given).
    fn show(&self, at: usize, ty: u8, len: usize, extra: u32, dict: Option<&Dict>) -> String {
        let b = &self.d[at..at + len];
        let f = |o: usize| f32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        let floats = |n: usize| (0..n).map(|i| format!("{}", f(4 * i))).collect::<Vec<_>>().join(", ");
        let int = |signed: bool| -> i128 {
            let mut v = [0u8; 16];
            v[..len].copy_from_slice(b);
            let u = u128::from_le_bytes(v);
            if signed && len < 16 && b[len - 1] & 0x80 != 0 { (u | !0u128 << (8 * len)) as i128 } else { u as i128 }
        };
        match ty {
            1 => if b[0] != 0 { "true".into() } else { "false".into() },
            16 | 18 | 20 | 22 => int(true).to_string(),
            17 | 19 | 21 | 23 => int(false).to_string(),
            32 => format!("{}", f16_to_f32(u16::from_le_bytes([b[0], b[1]]))),
            33 => format!("{}", f(0)),
            48 => format!("{}", f64::from_le_bytes(b.try_into().unwrap())),
            49 => floats(3),
            50 => floats(2),
            51 | 52 => floats(4),
            53 => floats(12),
            54 => floats(16),
            74 | 75 => {
                let h = u32::from_le_bytes(b.try_into().unwrap());
                dict.and_then(|dict| (dict.0)(h)).filter(|_| h != 0).unwrap_or_else(|| format!("0x{h:08X}"))
            }
            96..=98 => {
                let v = int(true) as i64;
                let name = self.enums.get(&extra).and_then(|vals| vals.iter().find(|x| x.0 == v)).and_then(|x| dict.and_then(|dict| (dict.0)(x.1)));
                name.unwrap_or_else(|| v.to_string())
            }
            _ => b.iter().map(|x| format!("{x:02x}")).collect(),
        }
    }

    /// Text back to a value's bytes.
    fn parse_value(&self, text: &str, l: &Leaf) -> Result<Vec<u8>> {
        let t = text.trim();
        let floats = |n: usize, len: usize| -> Result<Vec<u8>> {
            let v: Vec<f32> = t.split(',').map(|x| x.trim().parse::<f32>()).collect::<std::result::Result<_, _>>().with_context(|| format!("{t:?}: not {n} numbers"))?;
            ensure!(v.len() == n, "{t:?}: {n} numbers expected");
            let mut out: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            out.extend_from_slice(&self.d[l.at + out.len()..l.at + len]); // padding as it was
            Ok(out)
        };
        let int = |signed: bool| -> Result<Vec<u8>> {
            let v: i128 = t.parse().with_context(|| format!("{t:?}: not a whole number"))?;
            let bits = 8 * l.len as u32;
            let ok = if signed { v >= -(1i128 << (bits - 1)) && v < 1i128 << (bits - 1) } else { v >= 0 && v < 1i128 << bits };
            ensure!(ok, "{t}: out of range for {} {bits}-bit", if signed { "a signed" } else { "an unsigned" });
            Ok(v.to_le_bytes()[..l.len].to_vec())
        };
        Ok(match l.ty {
            1 => match t {
                "true" | "1" => vec![1],
                "false" | "0" => vec![0],
                _ => bail!("{t:?}: true or false"),
            },
            16 | 18 | 20 | 22 => int(true)?,
            17 | 19 | 21 | 23 => int(false)?,
            32 => f32_to_f16(t.parse::<f32>().with_context(|| format!("{t:?}: not a number"))?).to_le_bytes().to_vec(),
            33 => t.parse::<f32>().with_context(|| format!("{t:?}: not a number"))?.to_le_bytes().to_vec(),
            48 => t.parse::<f64>().with_context(|| format!("{t:?}: not a number"))?.to_le_bytes().to_vec(),
            49 => floats(3, 16)?,
            50 => floats(2, 8)?,
            51 | 52 => floats(4, 16)?,
            53 => floats(12, 48)?,
            54 => floats(16, 64)?,
            74 | 75 => match t.strip_prefix("0x").and_then(|h| u32::from_str_radix(h, 16).ok()) {
                Some(h) => h.to_le_bytes().to_vec(),
                None => joaat(t).to_le_bytes().to_vec(),
            },
            96..=98 => {
                let v = match t.parse::<i64>() {
                    Ok(v) => v,
                    Err(_) => {
                        let h = joaat(t);
                        self.enums.get(&l.extra).and_then(|vals| vals.iter().find(|x| x.1 == h)).map(|x| x.0).with_context(|| format!("{t:?}: not a value of this enum"))?
                    }
                };
                v.to_le_bytes()[..l.len].to_vec()
            }
            _ => {
                ensure!(t.len() == 2 * l.len && t.is_ascii(), "{t:?}: {} hex digits expected", 2 * l.len);
                (0..l.len).map(|i| u8::from_str_radix(&t[2 * i..2 * i + 2], 16)).collect::<std::result::Result<_, _>>().context("not hex")?
            }
        })
    }
}

/// The data of a PSIN entry as XML; None when it is not of the kind decoded here.
pub fn to_xml(d: &[u8], dict: &Dict) -> Result<Option<String>> {
    let Some(doc) = Doc::parse(d)? else { return Ok(None) };
    let root = doc.blocks[0].0;
    let mut out = Out { xml: Some((String::new(), dict)), leaves: Vec::new() };
    let t = xml_name(dict, root);
    if let Some((x, _)) = &mut out.xml {
        x.push_str("<?xml version=\"1.0\"?>\n<!-- PSIN data (vicerpf): values may be edited; array sizes and references may not -->\n");
        let _ = writeln!(x, "<{t} type=\"{t}\">");
    }
    doc.walk_struct(root, doc.blocks[0].1, 0, &mut out)?;
    let (mut x, _) = out.xml.unwrap();
    let _ = writeln!(x, "</{t}>");
    Ok(Some(x))
}

/// `d` with the values of `xml` (as `to_xml` wrote it, edited) put in, in place.
pub fn apply(d: &[u8], xml: &str) -> Result<Vec<u8>> {
    let doc = Doc::parse(d)?.context("this PSIN file is not of the kind whose data converts")?;
    let mut out = Out { xml: None, leaves: Vec::new() };
    doc.walk_struct(doc.blocks[0].0, doc.blocks[0].1, 0, &mut out)?;
    let x = roxmltree::Document::parse(xml).context("reading the XML")?;
    let texts: Vec<(String, roxmltree::Node)> = x
        .descendants()
        .filter(|n| n.is_element() && !n.children().any(|c| c.is_element()) && !["n", "type", "null"].iter().any(|a| n.has_attribute(*a)))
        .map(|n| (n.text().unwrap_or("").to_string(), n))
        .collect();
    ensure!(texts.len() == out.leaves.len(), "the XML has {} values, the entry {}: only values can change, not array sizes or references", texts.len(), out.leaves.len());
    let mut res = d.to_vec();
    for ((text, node), l) in texts.iter().zip(&out.leaves) {
        // unchanged: the same text as written (names aside), or the same bytes
        if doc.show(l.at, l.ty, l.len, l.extra, None) == text.trim() {
            continue;
        }
        let bytes = doc.parse_value(text, l).with_context(|| format!("<{}> (line {})", node.tag_name().name(), x.text_pos_at(node.range().start).row))?;
        if bytes != d[l.at..l.at + l.len] {
            res[l.at..l.at + l.len].copy_from_slice(&bytes);
        }
    }
    if res != d {
        checksum(&mut res);
    }
    Ok(res)
}

/// Rewrites the CHKS section: { u32 BE file length, u32 BE checksum, 0x7A707070 }, the checksum being
/// joaat over signed bytes, seeded 0x3FAC7125, of the whole file with those two fields zeroed (the
/// reader 0x14407E6B0 checks it when asked to, hashing with 0x144DD1900).
fn checksum(d: &mut [u8]) {
    let Some(i) = d.windows(4).rposition(|w| w == b"CHKS") else { return };
    if i + 16 > d.len() {
        return;
    }
    d[i + 8..i + 16].fill(0);
    let mut h: u32 = 0x3FAC_7125;
    for &c in d.iter() {
        h = h.wrapping_add(c as i8 as i32 as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    let len = d.len() as u32;
    d[i + 8..i + 12].copy_from_slice(&len.to_be_bytes());
    d[i + 12..i + 16].copy_from_slice(&h.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With VICERPF_PSIN_DIR (PSIN files, e.g. `vicerpf extract data.rpf -p "*.zmt" -r`): every file
    /// that converts comes back byte for byte, and an edited value reads back.
    #[test]
    #[ignore]
    fn psin_files_round_trip() {
        let Some(dir) = std::env::var_os("VICERPF_PSIN_DIR") else { return };
        let none = |_: u32| None;
        let dict = Dict(&none);
        let (mut n, mut conv, mut edited) = (0, 0, 0);
        let mut stack = vec![std::path::PathBuf::from(dir)];
        while let Some(d) = stack.pop() {
            for f in std::fs::read_dir(&d).unwrap() {
                let p = f.unwrap().path();
                if p.is_dir() { stack.push(p); continue }
                let data = std::fs::read(&p).unwrap();
                if !data.starts_with(b"PSIN") { continue }
                n += 1;
                let Some(x) = to_xml(&data, &dict).unwrap_or_else(|e| panic!("{}: {e:#}", p.display())) else { continue };
                conv += 1;
                assert!(apply(&data, &x).unwrap() == data, "{}", p.display());
                let mut c = data.clone();
                checksum(&mut c);
                assert!(c == data, "{}: checksum", p.display());
                // the first float, changed, reads back
                if let Some(i) = x.find(">1<") {
                    let y = format!("{}>2<{}", &x[..i], &x[i + 3..]);
                    if let Ok(e) = apply(&data, &y) {
                        assert!(e != data && to_xml(&e, &dict).unwrap().unwrap() == y, "{}", p.display());
                        edited += 1;
                    }
                }
            }
        }
        eprintln!("{n} PSIN files, {conv} converted and back, {edited} edited");
        assert!(conv > 0);
    }

    #[test]
    fn halves_round_trip() {
        for h in [0u16, 0x3C00, 0x4F80, 0x2E66, 0x34CC, 0x8001, 0x03FF, 0x7BFF, 0xFBFF] {
            assert_eq!(f32_to_f16(f16_to_f32(h)), h, "{h:04x}");
        }
        assert_eq!(f16_to_f32(0x4F80), 30.0);
        assert_eq!(f32_to_f16(0.1), 0x2E66);
    }
}
