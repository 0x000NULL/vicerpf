//! PSIN instance data (the LSCH kind: every PSIN in data.rpf) to XML and back.
//!
//! The PSIN section starts with a table of blocks, 16 bytes each { u32 type hash, u32 size, 0xAA x 8 },
//! then the blocks, each aligned to 16. A reference is a u64: block number (from 1) in the low 20
//! bits, byte offset in the block in the next 36; null when its low 56 bits are 0 (0x145161330). The
//! root struct is where the reference at +0x18 of the LRSC section points, of its block's type
//! (0x1409DFCCA). The LSCH schema gives each struct's members { name, offset, u8 type, u8 sub, u16
//! ref, u32 extra }; a container's element is the member named 0x100 at index `ref`. Types (sizes
//! from 57,105 structs, values checked against the data):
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
//! | 113 | map { u8 1, 7 bytes, u64 ref, u16 count, u16 capacity }: count structs of the type of the block ref points into |
//!
//! Other types (8, 12, 66, 68, 77, 79, 83, 99, 101, 117, ...) are shown as hex. The XML holds
//! one element per value, in order; converting back walks the same order and writes only the values
//! whose text changed, in place, so an unedited file gives the same bytes. Array and map sizes and
//! references can not change. XML whose root element has no `block` attribute was written before the
//! root and the maps were read (earlier builds): it starts at the first block and shows maps as hex,
//! and is applied that way. A `block` that is not the root's block is refused.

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
    /// (type, where it is, block number) of the root struct
    root: Option<(u32, usize, usize)>,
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
    /// as XML without `block` has the values: maps as hex
    old: bool,
    /// where every value and container is, for the survey's blocks reached
    #[cfg(test)]
    seen: Vec<usize>,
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
        let mut doc = Doc { d, structs, enums, blocks, root: None };
        // LRSC holds a 0DRP resource header whose +0x10 is the root's reference: 0x1420ACB90 copies it
        // to +0x20 of the resource, which 0x1409DFCCA reads. A root that is a 0xDE396FE2 document is
        // the binary-XML kind, psin.rs's.
        if let Some(&(o, n)) = secs.get(b"LRSC") {
            if n >= 0x20 {
                let r = u64::from_le_bytes(rd(d, o + 0x18)?);
                let x = doc.reference(r)?.filter(|x| x.0 != 0xDE39_6FE2 && doc.structs.contains_key(&x.0));
                doc.root = x.map(|x| (x.0, x.1, (r & 0xF_FFFF) as usize));
            }
        }
        Ok(Some(doc))
    }

    /// The first block, where XML without `block` starts.
    fn first(&self) -> Option<(u32, usize)> {
        self.blocks.first().filter(|b| self.structs.contains_key(&b.0)).map(|b| (b.0, b.1))
    }

    /// The values from the root, or (`old`) as XML without `block` has them.
    fn walk(&self, old: bool) -> Result<Out<'static>> {
        let (t, at) = if old { self.first() } else { self.root.map(|r| (r.0, r.1)) }.context("this PSIN file is not of the kind whose data converts")?;
        let mut out = Out { xml: None, leaves: Vec::new(), old, #[cfg(test)] seen: Vec::new() };
        self.walk_struct(t, at, 0, &mut out)?;
        Ok(out)
    }

    /// (block type, where it points, where its block ends), None for null.
    fn reference(&self, r: u64) -> Result<Option<(u32, usize, usize)>> {
        if r << 8 == 0 {
            return Ok(None);
        }
        let (bi, off) = ((r & 0xF_FFFF) as usize, (r >> 20 & 0xF_FFFF_FFFF) as usize);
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
        #[cfg(test)]
        out.seen.push(at);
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
            80 | 82 | 92 | 113 if !(out.old && m.ty == 113) => {
                let mut el = mems.get(m.refi as usize).filter(|e| e.name == 0x100).copied();
                let (count, base) = match m.ty {
                    80 => (m.extra as usize, Some(at)),
                    82 => {
                        let r = u64::from_le_bytes(rd(self.d, at)?);
                        let n = u16::from_le_bytes(rd(self.d, at + 8)?) as usize;
                        (n, self.reference(r)?.map(|x| x.1))
                    }
                    92 => {
                        let n = u32::from_le_bytes(rd(self.d, at)?) as usize;
                        let r = u64::from_le_bytes(rd(self.d, at + 8)?);
                        (n, self.reference(r)?.map(|x| x.1))
                    }
                    _ => {
                        // a map: 0x140C0FB90 takes its reference at +8, 0x14407CAF0 swaps it and the
                        // u16 count and capacity after it; its pairs are structs of the type of the block
                        // it points into (the data: all 5,649 non-empty maps of data.rpf's files)
                        let r = self.reference(u64::from_le_bytes(rd(self.d, at + 8)?))?;
                        el = r.map(|x| Member { name: 0x100, off: 0, ty: 5, refi: 0, extra: x.0 });
                        (u16::from_le_bytes(rd(self.d, at + 16)?) as usize, r.map(|x| x.1))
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
                    _ => self.leaf(out, d, tag, at, 0, if matches!(m.ty, 80 | 113) { room } else { 16 }, 0),
                }
            }
            t if size(t).is_some() => self.leaf(out, d, tag, at, t, size(t).unwrap(), m.extra),
            // hex; the member type is kept for the survey (show and parse_value treat it as hex)
            t => self.leaf(out, d, tag, at, t, room.min(self.d.len() - at), 0),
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
    let Some((root, at, block)) = doc.root else { return Ok(None) };
    let mut out = Out { xml: Some((String::new(), dict)), leaves: Vec::new(), old: false, #[cfg(test)] seen: Vec::new() };
    let t = xml_name(dict, root);
    if let Some((x, _)) = &mut out.xml {
        x.push_str("<?xml version=\"1.0\"?>\n<!-- PSIN data (vicerpf): values may be edited; array sizes and references may not -->\n");
        let _ = writeln!(x, "<{t} type=\"{t}\" block=\"{block}\">");
    }
    doc.walk_struct(root, at, 0, &mut out)?;
    let (mut x, _) = out.xml.unwrap();
    let _ = writeln!(x, "</{t}>");
    Ok(Some(x))
}

/// `d` with the values of `xml` (as `to_xml` wrote it, edited) put in, in place.
pub fn apply(d: &[u8], xml: &str) -> Result<Vec<u8>> {
    let doc = Doc::parse(d)?.context("this PSIN file is not of the kind whose data converts")?;
    let x = roxmltree::Document::parse(xml).context("reading the XML")?;
    let block = x.root_element().attribute("block");
    if let (Some(b), Some(r)) = (block, doc.root) {
        ensure!(b == r.2.to_string(), "the XML's root element says block {b}, the entry's root is block {}: convert the entry again", r.2);
    }
    let leaves = doc.walk(block.is_none())?.leaves;
    let old = if block.is_none() { " (XML whose root element has no `block` attribute is read as earlier builds wrote it: from the first block, maps as hex)" } else { "" };
    let texts: Vec<(String, roxmltree::Node)> = x
        .descendants()
        .filter(|n| n.is_element() && !n.children().any(|c| c.is_element()) && !["n", "type", "null"].iter().any(|a| n.has_attribute(*a)))
        .map(|n| (n.text().unwrap_or("").to_string(), n))
        .collect();
    ensure!(texts.len() == leaves.len(), "the XML has {} values, the entry {}: only values can change, not array sizes or references{old}", texts.len(), leaves.len());
    let mut res = d.to_vec();
    for ((text, node), l) in texts.iter().zip(&leaves) {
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
/// reader 0x14407E700 checks it when asked to, hashing with 0x144DD1900).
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
    use std::collections::{BTreeMap, HashSet};

    /// With VICERPF_GAME_DIR: every PSIN file of the package (type 11 entries stored as files), by top
    /// archive: roots that are not the first block; files whose XML leaves blocks unreached (none of
    /// its values or containers in them), before (from the first block, maps as hex) and after, and
    /// those blocks; every file that converts comes back byte for byte and an edited value reads back;
    /// and the values shown as hex, by member type.
    #[test]
    #[ignore = "reads every PSIN file of the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn psin_survey() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let none = |_: u32| None;
        let dict = Dict(&none);
        let cols = ["PSIN files", "with a schema", "binary XML", "root not block 1", "XML before", "files with blocks unreached before", "XML after", "files with blocks unreached after", "back byte for byte", "edited", "blocks unreached before", "after"];
        let (mut rows, mut hex, mut failed) = (BTreeMap::<String, [usize; 12]>::new(), BTreeMap::<u8, [usize; 2]>::new(), Vec::new());
        for a in ctx.archives(&dir).unwrap() {
            let row = rows.entry(a.label.split('/').next().unwrap().to_string()).or_default();
            for e in a.entries.iter().filter(|e| e.ty == Some(11) && e.virt == 0 && !a.is_archive(e)) {
                let what = format!("{}/{:016x}", a.label, e.name);
                let data = match a.read(&ctx.exe, e) {
                    Ok(d) => d,
                    Err(x) => { failed.push(format!("{what}: {x:#}")); continue }
                };
                if !data.starts_with(b"PSIN") { continue }
                row[0] += 1;
                if crate::psin::PsinContainer::parse(&data).is_ok_and(|c| c.dom.is_some()) { row[2] += 1 }
                let Some(doc) = Doc::parse(&data).unwrap_or_else(|x| panic!("{what}: {x:#}")) else { continue };
                row[1] += 1;
                row[3] += doc.root.is_some_and(|r| r.1 != doc.blocks[0].1) as usize;
                for (i, (old, ok)) in [(true, doc.first().is_some()), (false, doc.root.is_some())].into_iter().enumerate() {
                    if !ok { continue }
                    let out = doc.walk(old).unwrap_or_else(|x| panic!("{what}: {x:#}"));
                    // blocks of some bytes that no value or container of the XML is in
                    let hit: HashSet<usize> = out.seen.iter().map(|&at| doc.blocks.partition_point(|b| b.1 <= at)).collect();
                    let unreached = (1..=doc.blocks.len()).filter(|&i| doc.blocks[i - 1].2 > 0 && !hit.contains(&i)).count();
                    row[4 + 2 * i] += 1;
                    row[5 + 2 * i] += (unreached > 0) as usize;
                    row[10 + i] += unreached;
                    for l in out.leaves.iter().filter(|l| size(l.ty).is_none()) {
                        hex.entry(l.ty).or_default()[i] += 1;
                    }
                }
                let Some(x) = to_xml(&data, &dict).unwrap_or_else(|x| panic!("{what}: {x:#}")) else { continue };
                assert!(apply(&data, &x).unwrap() == data, "{what}");
                let mut c = data.clone();
                checksum(&mut c);
                assert!(c == data, "{what}: checksum");
                row[8] += 1;
                // the first 1, changed, reads back
                if let Some(i) = x.find(">1<") {
                    let y = format!("{}>2<{}", &x[..i], &x[i + 3..]);
                    if let Ok(e) = apply(&data, &y) {
                        assert!(e != data && to_xml(&e, &dict).unwrap().unwrap() == y, "{what}");
                        row[9] += 1;
                    }
                }
            }
        }
        rows.retain(|_, r| r[0] > 0);
        println!("| archive | {} |\n|---|{}", cols.join(" | "), "---|".repeat(cols.len()));
        for (a, r) in &rows {
            println!("| {a} | {} |", r.map(|n| n.to_string()).join(" | "));
        }
        println!("\n| member type (0: a reference or container not followed) | values as hex before | after |\n|---|---|---|");
        for (t, [b, a]) in &hex {
            println!("| {t} | {b} | {a} |");
        }
        for f in &failed { println!("FAILED {f}") }
        assert!(failed.is_empty() && rows.values().any(|r| r[8] > 0));
    }

    /// A PSIN file: blocks (type, bytes); structs (name, size, members (name, offset, type, ref, extra));
    /// the root's reference in LRSC; a checksum.
    fn psin(blocks: &[(u32, Vec<u8>)], structs: &[(u32, u32, &[(u32, u32, u8, u16, u32)])], root: u64) -> Vec<u8> {
        let mut p = b"PSIN\0\0\0\0".to_vec();
        for (t, b) in blocks {
            p.extend(t.to_le_bytes());
            p.extend((b.len() as u32).to_le_bytes());
            p.extend([0xAA; 8]);
        }
        for (_, b) in blocks {
            p.resize(p.len().next_multiple_of(16), 0);
            p.extend(b);
        }
        p.resize(p.len().next_multiple_of(16), 0);
        let n = p.len() as u32;
        p[4..8].copy_from_slice(&n.to_be_bytes());
        let mut s = Vec::new();
        for (name, size, mems) in structs {
            s.extend(name.to_le_bytes());
            s.extend([0; 12]);
            s.extend([0xAA; 8]);
            s.extend(size.to_le_bytes());
            s.extend([0, 0]);
            s.extend((mems.len() as u16).to_le_bytes());
        }
        for &(_, _, mems) in structs {
            for &(name, off, ty, refi, extra) in mems {
                s.extend(name.to_le_bytes());
                s.extend(off.to_le_bytes());
                s.extend([ty, 0]);
                s.extend(refi.to_le_bytes());
                s.extend(extra.to_le_bytes());
            }
        }
        let mut r = b"0DRP\x7a\0\0\0\0\0\0\0\0\0\0\0".to_vec();
        r.extend(root.to_le_bytes());
        r.resize(0x50, 0);
        for (tag, body) in [(b"LSCH", s), (b"LRSC", r), (b"CHKS", vec![0, 0, 0, 0, 0, 0, 0, 0, 0x7A, 0x70, 0x70, 0x70])] {
            p.extend(tag);
            p.extend((body.len() as u32 + 8).to_be_bytes());
            p.extend(body);
        }
        checksum(&mut p);
        p
    }

    fn u32s(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    /// The colour table's form: the root in the third block, with four u32 inline and two maps whose
    /// pairs are the first and second blocks (the second map from the second pair on).
    #[test]
    fn the_root_is_where_lrsc_points_and_maps_decode() {
        let pairs: Vec<u8> = (0..3).flat_map(|i| u32s(&[0x1000 + i, 10 * i + 1, 0x0A0B_0C0D, 10 * i + 3, 10 * i + 4])).collect();
        let mut root = u32s(&[7, 8, 9, 10]);
        root.extend([1, 0, 0, 0, 0, 0, 0, 0]);
        root.extend(1u64.to_le_bytes());
        root.extend([3, 0, 3, 0, 0, 0, 0, 0]);
        root.extend([1, 0, 0, 0, 0, 0, 0, 0]);
        root.extend((2u64 | 8 << 20).to_le_bytes());
        root.extend([1, 0, 1, 0, 0, 0, 0, 0]);
        let four: &[_] = &[(0x100, 0, 21, 0, 0), (0x11, 0, 80, 0, 4)];
        let pair: &[_] = &[(0x21, 0, 74, 0, 0), (0x22, 4, 5, 0, 0xA)];
        let names: &[_] = &[(0x31, 0, 74, 0, 0), (0x32, 4, 74, 0, 0)];
        let top: &[_] = &[(0x41, 0, 5, 0, 0xA), (0x100, 0, 74, 0, 0), (0x100, 0, 5, 0, 0xA), (0x42, 0x10, 113, 0, 0x20001), (0x100, 0, 74, 0, 0), (0x100, 0, 74, 0, 0), (0x43, 0x28, 113, 0, 0x50004)];
        let d = psin(&[(0x100, pairs), (0x101, u32s(&[0x51, 0x52, 0x53, 0x54])), (0xC0, root)], &[(0xA, 0x10, four), (0xC0, 0x40, top), (0x100, 0x14, pair), (0x101, 8, names)], 3);
        let none = |_: u32| None;
        let x = to_xml(&d, &Dict(&none)).unwrap().unwrap();
        assert!(x.contains("<_0x000000C0 type=\"_0x000000C0\" block=\"3\">"), "{x}");
        assert!(x.contains("<_0x00000042 n=\"3\">") && x.contains("<_0x00000043 n=\"1\">") && x.contains("<Item type=\"_0x00000100\">"), "{x}");
        assert!(x.contains("<_0x00000031>0x00000053</_0x00000031>") && !x.contains("0x00000051"), "{x}");
        assert_eq!(apply(&d, &x).unwrap(), d);
        // the second pair's second colour: its four bytes change, and the checksum
        let y = x.replacen("<Item>168496141</Item>", "<Item>99</Item>", 2).replacen("<Item>99</Item>", "<Item>168496141</Item>", 1);
        let e = apply(&d, &y).unwrap();
        let at = 0x40 + 0x14 + 8;
        let chks = d.len() - 8;
        let diff: Vec<usize> = (0..d.len()).filter(|&i| d[i] != e[i]).collect();
        assert!(diff.iter().all(|&i| (at..at + 4).contains(&i) || (chks..chks + 4).contains(&i)) && e[at..at + 4] == 99u32.to_le_bytes(), "{diff:x?}");
        assert_eq!(to_xml(&e, &Dict(&none)).unwrap().unwrap(), y);
        // XML of before the root rule: the first block's first pair, applied where it was
        let old = "<?xml version=\"1.0\"?>\n<_0x00000100 type=\"_0x00000100\">\n  <_0x00000021>0x00001000</_0x00000021>\n  <_0x00000022 type=\"_0x0000000A\">\n    <_0x00000011 n=\"4\">\n      <Item>1</Item>\n      <Item>168496141</Item>\n      <Item>3</Item>\n      <Item>4</Item>\n    </_0x00000011>\n  </_0x00000022>\n</_0x00000100>\n";
        assert_eq!(apply(&d, old).unwrap(), d);
        assert_eq!(apply(&d, &old.replace(">3<", ">5<")).unwrap()[0x40 + 12], 5);
        // a `block` that is not the root's is refused
        let e = apply(&d, &x.replace(" block=\"3\"", " block=\"1\"")).unwrap_err().to_string();
        assert!(e.contains("says block 1, the entry's root is block 3"), "{e}");
    }

    /// A root in the first block with a map: XML of before (the map as hex) still applies, byte for byte.
    #[test]
    fn old_xml_with_a_map_as_hex_applies() {
        let mut root = 5u32.to_le_bytes().to_vec();
        root.extend([0; 4]);
        root.extend([1, 0, 0, 0, 0, 0, 0, 0]);
        root.extend(2u64.to_le_bytes());
        root.extend([1, 0, 1, 0, 0, 0, 0, 0]);
        let top: &[_] = &[(0x61, 0, 21, 0, 0), (0x62, 8, 113, 0, 0x30002), (0x100, 0, 74, 0, 0), (0x100, 0, 74, 0, 0)];
        let names: &[_] = &[(0x31, 0, 74, 0, 0), (0x32, 4, 74, 0, 0)];
        let d = psin(&[(0xC1, root), (0x101, u32s(&[0x71, 0x72]))], &[(0xC1, 0x20, top), (0x101, 8, names)], 1);
        let none = |_: u32| None;
        let x = to_xml(&d, &Dict(&none)).unwrap().unwrap();
        assert!(x.contains("<_0x00000032>0x00000072</_0x00000032>"), "{x}");
        assert_eq!(apply(&d, &x).unwrap(), d);
        let old = "<?xml version=\"1.0\"?>\n<_0x000000C1 type=\"_0x000000C1\">\n  <_0x00000061>5</_0x00000061>\n  <_0x00000062 hex=\"1\">010000000000000002000000000000000100010000000000</_0x00000062>\n</_0x000000C1>\n";
        assert_eq!(apply(&d, old).unwrap(), d);
        assert_eq!(apply(&d, &old.replace(">5<", ">6<")).unwrap()[0x30], 6);
        // the new XML without `block` is read as the old one: refused, not misplaced, and the message says why
        let e = apply(&d, &x.replace(" block=\"1\"", "")).unwrap_err().to_string();
        assert!(e.contains("the XML has 3 values, the entry 2") && e.contains("no `block` attribute"), "{e}");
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
