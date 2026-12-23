//! A PSO resource made whole from its XML, for a new file whose shape is not that of any file there is (a
//! map file of an own place: other rooms, portals and sets than any of the game's). `pso::apply` changes a
//! file in place and copies items of it; this lays every region out new. The schemas come from a file of
//! the player's own game, the donor, which is also where the few header bytes come from whose meaning is
//! not known; none of the donor's values are kept.
//!
//! The rules are those the game's own files keep (docs/FORMAT.md, PSO resources): one region for each
//! structure and each kind of plain array element, with a second of the same type only when the first would pass 1 MiB;
//! each region whole structures; an array's capacity is its count; an empty array has no reference; the used size 0,
//! which is a file nothing is cut from once it is loaded.

use super::{joaat, rd, Doc, Leaf, Member};
use anyhow::{bail, ensure, Context, Result};
use roxmltree::Node;
use std::collections::HashMap;

const VIRTUAL: u64 = 0x5000_0000;
/// the most a region holds
const REGION: usize = 1 << 20;

struct Made<'a> {
    doc: Doc<'a>,
    x: &'a roxmltree::Document<'a>,
    regions: Vec<(u32, Vec<u8>)>,
    /// the region each type's next value goes in
    last: HashMap<u32, usize>,
    total: usize,
}

/// The hash a tag or a type name in the XML stands for.
fn hash(name: &str) -> u32 {
    name.strip_prefix("_0x").and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or_else(|| joaat(name))
}

fn kids<'a>(n: Node<'a, 'a>) -> Vec<Node<'a, 'a>> {
    n.children().filter(|n| n.is_element()).collect()
}

impl<'a> Made<'a> {
    fn line(&self, n: Node) -> String {
        format!("<{}> (line {})", n.tag_name().name(), self.x.text_pos_at(n.range().start).row)
    }

    /// Room for `len` zero bytes in a region of type `ty`: (region, offset).
    fn room(&mut self, ty: u32, len: usize) -> Result<(usize, usize)> {
        ensure!(len <= REGION, "{len} bytes in one array: more than the 1 MiB one region of the game's files holds");
        self.total += len;
        ensure!(self.total <= 0x0800_0000, "the values take more than 128 MiB");
        let i = match self.last.get(&ty) {
            Some(&i) if self.regions[i].1.len() + len <= REGION => i,
            _ => {
                self.regions.push((ty, Vec::new()));
                ensure!(self.regions.len() <= u16::MAX as usize, "more regions than a file can count");
                self.last.insert(ty, self.regions.len() - 1);
                self.regions.len() - 1
            }
        };
        let at = self.regions[i].1.len();
        self.regions[i].1.resize(at + len, 0);
        Ok((i, at))
    }

    fn put(&mut self, at: (usize, usize), b: &[u8]) -> Result<()> {
        // a member's offset is not checked against its structure's size when the schema is read
        self.regions[at.0].1.get_mut(at.1..at.1 + b.len()).context("a member outside its structure")?.copy_from_slice(b);
        Ok(())
    }

    /// The structure an element's `type` names.
    fn kind(&self, n: Node) -> Result<u32> {
        let t = n.attribute("type").with_context(|| format!("{}: a structure needs its type", self.line(n)))?;
        let h = hash(t);
        ensure!(self.doc.structs.contains_key(&h), "{}: the file to start from has no structure {t}", self.line(n));
        Ok(h)
    }

    /// A structure's values from the elements of `n`, which are its members in the schema's order.
    fn structure(&mut self, ty: u32, n: Node<'a, 'a>, at: (usize, usize), depth: usize) -> Result<()> {
        ensure!(depth < 64, "{}: nested too deep", self.line(n));
        let (size, mems) = self.doc.structs.get(&ty).context("a structure not in the schema")?.clone();
        let real: Vec<Member> = mems.iter().filter(|m| m.name != 0x100).copied().collect();
        let given = kids(n);
        for (i, m) in real.iter().enumerate() {
            let g = *given.get(i).with_context(|| format!("{} holds {} values, its structure {}: _0x{:08X} is missing", self.line(n), given.len(), real.len(), m.name))?;
            ensure!(hash(g.tag_name().name()) == m.name, "{}: the structure has _0x{:08X} here", self.line(g), m.name);
            let room = real.iter().map(|o| o.off).filter(|&o| o > m.off).min().unwrap_or(size).saturating_sub(m.off);
            self.value(m, &mems, g, (at.0, at.1 + m.off as usize), room as usize, depth + 1)?;
        }
        ensure!(given.len() == real.len(), "{} holds {} values, its structure {}", self.line(n), given.len(), real.len());
        Ok(())
    }

    fn value(&mut self, m: &Member, mems: &[Member], n: Node<'a, 'a>, at: (usize, usize), room: usize, depth: usize) -> Result<()> {
        let refer = |to: (usize, usize)| (to.0 as u64 + 1 | (to.1 as u64) << 20).to_le_bytes();
        match m.ty {
            5 if self.doc.structs.contains_key(&m.extra) => {
                ensure!(self.kind(n)? == m.extra, "{}: the structure has type _0x{:08X} here", self.line(n), m.extra);
                self.structure(m.extra, n, at, depth)
            }
            7 if n.attribute("null") == Some("1") => {
                ensure!(kids(n).is_empty(), "{}: null, but it holds values", self.line(n));
                Ok(())
            }
            7 => {
                let ty = self.kind(n)?;
                let to = self.room(ty, self.doc.structs[&ty].0 as usize).with_context(|| self.line(n))?;
                self.put(at, &refer(to))?;
                self.structure(ty, n, to, depth)
            }
            80 | 82 | 92 | 113 if n.has_attribute("n") => self.array(m, mems, n, at, depth, refer),
            // no reference can be told from other bytes in what is shown as hex, and one would point into the donor
            80 | 82 | 92 | 113 | 117 => self.zeros(m, n, at, if matches!(m.ty, 82 | 92) { 16 } else { room }),
            t if self.doc.decoded(t) => {
                let len = super::size(t).unwrap();
                let mut b = self.doc.parse_value(n.text().unwrap_or(""), &Leaf { at: 0, ty: t, len, extra: m.extra }).with_context(|| self.line(n))?;
                if t == 49 {
                    b[12..].fill(0); // parse_value keeps the padding of the place it is given
                }
                self.put(at, &b)
            }
            // sets of bits, IDs and names of 8 bytes: none holds a reference
            8 | 79 | 99..=104 => {
                let b = self.doc.parse_value(n.text().unwrap_or(""), &Leaf { at: 0, ty: m.ty, len: room, extra: 0 }).with_context(|| self.line(n))?;
                self.put(at, &b)
            }
            _ => self.zeros(m, n, at, room),
        }
    }

    /// A value shown as hex that may hold references: taken only when it has none, which is all zero but a map's first byte.
    fn zeros(&mut self, m: &Member, n: Node, at: (usize, usize), len: usize) -> Result<()> {
        let b = self.doc.parse_value(n.text().unwrap_or(""), &Leaf { at: 0, ty: 0, len, extra: 0 }).with_context(|| self.line(n))?;
        let from = (m.ty == 113) as usize;
        ensure!(b.iter().skip(from).all(|&x| x == 0), "{}: a value of type {} is not known well enough to make a new one", self.line(n), m.ty);
        self.put(at, &b)
    }

    fn array(&mut self, m: &Member, mems: &[Member], n: Node<'a, 'a>, at: (usize, usize), depth: usize, refer: impl Fn((usize, usize)) -> [u8; 8]) -> Result<()> {
        let items = kids(n);
        let count = items.len();
        ensure!(n.attribute("n") == Some(count.to_string().as_str()), "{}: n=\"{}\", but it holds {count} items: n is the number of items", self.line(n), n.attribute("n").unwrap_or(""));
        for i in &items {
            ensure!(i.tag_name().name() == "Item", "{}: an array holds <Item> elements", self.line(*i));
        }
        if m.ty == 113 {
            self.put(at, &[1])?;
        }
        if m.ty == 80 {
            ensure!(count == m.extra as usize, "{} holds {count} items, a fixed array of {}", self.line(n), m.extra);
        }
        if count == 0 {
            return Ok(());
        }
        let el = if m.ty == 113 { Some(Member { name: 0x100, off: 0, ty: 5, refi: 0, extra: self.kind(items[0])? }) } else { mems.get(m.refi as usize).filter(|e| e.name == 0x100).copied() };
        let (el, stride) = el.and_then(|e| Some((e, self.doc.stride(&e)?))).with_context(|| format!("{}: what the array holds is not known", self.line(n)))?;
        let to = if m.ty == 80 {
            at
        } else {
            let to = self.room(if el.ty == 5 { el.extra } else { el.ty as u32 }, count * stride).with_context(|| self.line(n))?;
            let small = || u16::try_from(count).map(|c| [c.to_le_bytes(), c.to_le_bytes()].concat()).with_context(|| format!("{}: more items than the array can count", self.line(n)));
            match m.ty {
                82 => {
                    let c = small()?;
                    self.put(at, &refer(to))?;
                    self.put((at.0, at.1 + 8), &c)?;
                }
                92 => {
                    self.put(at, &[(count as u32).to_le_bytes(), (count as u32).to_le_bytes()].concat())?;
                    self.put((at.0, at.1 + 8), &refer(to))?;
                }
                _ => {
                    let c = small()?;
                    self.put((at.0, at.1 + 8), &refer(to))?;
                    self.put((at.0, at.1 + 16), &c)?;
                }
            }
            to
        };
        for (i, item) in items.into_iter().enumerate() {
            self.value(&el, mems, item, (to.0, to.1 + i * stride), stride, depth + 1)?;
        }
        Ok(())
    }
}

/// The PSO resource whose values are those of `xml` (as `pso::to_xml` writes it, with any items), with the schemas of
/// `donor`: its bytes and its virtual size, which is all of it.
pub(crate) fn build(donor: &[u8], donor_virt: u64, xml: &str) -> Result<(Vec<u8>, u64)> {
    ensure!(!donor.starts_with(b"PSIN") && donor.get(0x10..0x14) == Some(b"0DRP"), "the file to start from is not a PSO resource");
    let x = roxmltree::Document::parse(xml).context("reading the XML")?;
    let mut made = Made { doc: super::resource::parse(donor, donor_virt as usize)?, x: &x, regions: Vec::new(), last: HashMap::new(), total: 0 };
    // a node borrows the document it is of, and so does `made`
    let top = made.x.root_element();
    let ty = made.kind(top)?;
    let to = made.room(ty, made.doc.structs[&ty].0 as usize)?;
    made.structure(ty, top, to, 0)?;
    let regions = made.regions;
    layout(donor, donor_virt as usize, &regions, (to.0 as u64 + 1) | (to.1 as u64) << 20)
}

/// The file: the donor's header and tables, then `regions`, the largest first.
fn layout(donor: &[u8], virt: usize, regions: &[(u32, Vec<u8>)], root: u64) -> Result<(Vec<u8>, u64)> {
    let u16_ = |o: usize| -> Result<usize> { Ok(u16::from_le_bytes(rd(donor, o)?) as usize) };
    let u32_ = |o: usize| -> Result<usize> { Ok(u32::from_le_bytes(rd(donor, o)?) as usize) };
    let ptr = |o: usize| -> Result<Option<usize>> {
        match u64::from_le_bytes(rd(donor, o)?) {
            0 => Ok(None),
            p if (VIRTUAL..VIRTUAL + virt as u64).contains(&p) => Ok(Some((p - VIRTUAL) as usize)),
            p => bail!("the file to start from has pointer 0x{p:x} at +0x{o:x}, outside its virtual block"),
        }
    };
    let bytes = |at: usize, n: usize| donor.get(at..at + n).context("a table of the file to start from is past its end");
    let mut d = bytes(0, 0x60)?.to_vec();
    // the used size: 0, all of it is kept
    d[0x4E..0x50].fill(0);
    d[0x20..0x28].copy_from_slice(&root.to_le_bytes());
    d[0x4C..0x4E].copy_from_slice(&(regions.len() as u16).to_le_bytes());
    let point = |d: &mut Vec<u8>, at: usize, to: usize| d[at..at + 8].copy_from_slice(&(VIRTUAL + to as u64).to_le_bytes());
    // the page map: one memory block, which `size` below makes sure of
    if ptr(8)?.is_some() {
        let at = d.len();
        d.extend([0; 0x18]);
        d[at + 8] = 1;
        point(&mut d, 8, at);
    }
    // the schemas, 32 bytes a structure and 24 an enum, each with a table of 16-byte records
    let mut alignment = HashMap::new();
    for (table, n, size, inner) in [(0x28, u16_(0x48)?, 32, 16), (0x30, u16_(0x4A)?, 24, 8)] {
        d.resize(d.len().next_multiple_of(16), 0);
        let (from, to) = (ptr(table)?, d.len());
        let Some(from) = from.filter(|_| n > 0) else {
            d[table..table + 8].fill(0);
            continue;
        };
        d.extend(bytes(from, n * size)?);
        point(&mut d, table, to);
        d.resize(d.len().next_multiple_of(16), 0);
        for i in 0..n {
            let s = from + i * size;
            let count = if size == 32 { u16_(s + 30)? } else { u32_(s + 16)? };
            if size == 32 {
                alignment.insert(u32_(s)? as u32, 1usize << donor[s + 29].min(12));
            }
            let Some(p) = ptr(s + inner)?.filter(|_| count > 0) else { continue };
            let at = d.len();
            d.extend(bytes(p, count.checked_mul(16).context("a table too long")?)?);
            point(&mut d, to + i * size + inner, at);
        }
    }
    // what +0x40 points at: { u32 count, count { u32 kind, u32 size }, the bytes of each }, names in a form not read (8
    // zeros when there are none); and +0x50: { u32 count, count IDs of 16 bytes }
    let names = |p: usize| -> Result<usize> { Ok((0..u32_(p)?).try_fold(4, |n, i| anyhow::Ok(n + 8 + u32_(p + 8 + 8 * i)?))?.max(8)) };
    let ids = |p: usize| -> Result<usize> { Ok(4 + 16 * u32_(p)?) };
    for (at, len) in [(0x40, &names as &dyn Fn(usize) -> Result<usize>), (0x50, &ids)] {
        if let Some(p) = ptr(at)? {
            d.resize(d.len().next_multiple_of(16), 0);
            let to = d.len();
            d.extend(bytes(p, len(p)?)?);
            point(&mut d, at, to);
        }
    }
    d.resize(d.len().next_multiple_of(16), 0);
    let table = d.len();
    point(&mut d, 0x38, table);
    d.resize(table + 16 * regions.len(), 0);
    let mut order: Vec<usize> = (0..regions.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(regions[i].1.len()));
    for i in order {
        let (ty, b) = &regions[i];
        d.resize(d.len().next_multiple_of(alignment.get(ty).copied().unwrap_or(16).max(16)), 0);
        let (at, r) = (d.len(), table + 16 * i);
        d[r..r + 4].copy_from_slice(&ty.to_le_bytes());
        d[r + 4..r + 8].copy_from_slice(&(b.len() as u32).to_le_bytes());
        point(&mut d, r + 8, at);
        d.extend(b);
    }
    // the game reads a block's whole 64 KiB parts into one piece of memory and the rest into another, and no region
    // may lie across the two (docs/FORMAT.md, Memory map): so either is empty
    let size = if d.len() <= 0x1_0000 { d.len().next_multiple_of(16) } else { d.len().next_multiple_of(0x1_0000) };
    ensure!(size <= 0x1000_0000, "the file would pass 256 MiB, the most its pointers reach");
    d.resize(size, 0);
    Ok((d, size as u64))
}

#[cfg(test)]
mod tests {
    use super::super::resource::tests::resource;
    use super::super::to_xml;
    use super::*;
    use crate::psin::Dict;

    fn xml(d: &[u8], virt: u64) -> String {
        to_xml(d, virt, &Dict(&|_| None)).unwrap().unwrap()
    }

    /// The XML without its root's block number, which is the only thing a new layout changes in it.
    fn values(x: &str) -> String {
        let (a, b) = x.split_once(" block=\"").unwrap();
        format!("{a}{}", b.split_once('"').unwrap().1)
    }

    /// A donor made here: a number, an enum, an array of two records, an empty array of numbers with 32-bit counts, a
    /// reference to a record that is null, two numbers in place and 4 bytes of a type that is not known.
    fn donor() -> (Vec<u8>, u64) {
        let rec: &[_] = &[(0x51, 0, 21, 0, 0), (0x52, 4, 33, 0, 0)];
        let top: &[_] = &[(0x61, 0, 21, 0, 0), (0x62, 4, 98, 0, 0xE1), (0x63, 8, 82, 7, 0), (0x64, 24, 92, 8, 0), (0x65, 40, 7, 0, 0xA1), (0x66, 48, 80, 8, 2), (0x67, 56, 200, 0, 0), (0x100, 0, 5, 0, 0xA1), (0x100, 0, 21, 0, 0)];
        let recs = [7u32.to_le_bytes(), 1.5f32.to_le_bytes(), 9u32.to_le_bytes(), 2.5f32.to_le_bytes()].concat();
        let mut root = [5u32.to_le_bytes(), 1u32.to_le_bytes()].concat();
        root.extend(1u64.to_le_bytes());
        root.extend([2, 0, 2, 0, 0, 0, 0, 0]);
        root.extend([0; 24]);
        root.extend([3u32.to_le_bytes(), 4u32.to_le_bytes(), [0; 4], [0; 4]].concat());
        resource(&[(0xA1, 8, rec), (0xB2, 64, top)], (0xE1, &[(1, 0x71), (2, 0x72)]), &[(0xA1, recs), (0xB2, root)], 2)
    }

    /// The donor's XML with more in every part of it, and what comes out: the same values, whole structures in each
    /// region, nothing past the virtual block.
    #[test]
    fn a_new_file_holds_what_the_xml_says() {
        let (d, virt) = donor();
        let x = xml(&d, virt);
        let (b, v) = build(&d, virt, &x).unwrap();
        assert_eq!((values(&xml(&b, v)), b.len() as u64), (values(&x), v));

        let rec = |n: usize| format!("<Item type=\"_0x000000A1\"><_0x00000051>{n}</_0x00000051><_0x00000052>0.5</_0x00000052></Item>");
        let cut = |x: &str, tag: &str, new: &str| {
            let a = x.find(&format!("<{tag}")).unwrap();
            let line = a + x[a..].find('\n').unwrap();
            let end = if x[a..line].contains("/>") || x[a..line].contains("</") { line } else { a + x[a..].find(&format!("</{tag}>")).unwrap() + tag.len() + 3 };
            format!("{}{new}{}", &x[..a], &x[end..])
        };
        let more = cut(&x, "_0x00000063", &format!("<_0x00000063 n=\"300\">{}</_0x00000063>", (0..300).map(rec).collect::<String>()));
        let more = cut(&more, "_0x00000064", "<_0x00000064 n=\"3\"><Item>1</Item><Item>2</Item><Item>3</Item></_0x00000064>");
        let more = cut(&more, "_0x00000065", "<_0x00000065 type=\"_0x000000A1\"><_0x00000051>77</_0x00000051><_0x00000052>8</_0x00000052></_0x00000065>");
        let (b, v) = build(&d, virt, &more).unwrap();
        let y = xml(&b, v);
        assert!(y.contains("n=\"300\"") && y.contains(">299<") && y.contains(">77<") && y.contains("<_0x00000064 n=\"3\">"), "{y}");
        let doc = super::super::resource::parse(&b, v as usize).unwrap();
        // the root, the records of the array and the reference in one region, and the numbers in a third
        let mut l: Vec<(u32, usize)> = doc.blocks.iter().map(|b| (b.0, b.2)).collect();
        l.sort();
        assert_eq!(l, [(21, 12), (0xA1, 301 * 8), (0xB2, 64)]);
        // building it again from its own XML gives the same bytes
        assert_eq!(build(&d, virt, &y).unwrap().0, b);
        let none = cut(&x, "_0x00000063", "<_0x00000063 n=\"0\" />");
        let (b, v) = build(&d, virt, &none).unwrap();
        assert_eq!(super::super::resource::parse(&b, v as usize).unwrap().blocks.len(), 1);
        assert!(xml(&b, v).contains("<_0x00000063 n=\"0\" />"));

        let why = |x: &str| format!("{:#}", build(&d, virt, x).err().expect("it was built"));
        assert!(why(&x.replace("n=\"2\"", "n=\"3\"")).contains("n is the number of items"));
        assert!(why(&cut(&x, "_0x00000061", "")).contains("the structure has _0x00000061 here"));
        assert!(why(&cut(&x, "_0x00000067", "")).contains("_0x00000067 is missing"));
        assert!(why(&x.replace("type=\"_0x000000A1\"", "type=\"_0x000000A9\"")).contains("no structure _0x000000A9"));
        let long = "<Item>1</Item>".repeat(REGION / 4 + 1);
        assert!(why(&cut(&x, "_0x00000064", &format!("<_0x00000064 n=\"{}\">{long}</_0x00000064>", REGION / 4 + 1))).contains("more than the 1 MiB"));
        let hex = x.split_once("<_0x00000067").unwrap().1.split_once("</").unwrap().0.split_once('>').unwrap().1.to_string();
        assert!(hex.bytes().all(|c| c == b'0'), "{x}");
        assert!(why(&x.replace(&format!(">{hex}</_0x00000067>"), &format!(">{}1</_0x00000067>", &hex[1..]))).contains("not known well enough"));
    }

    /// With VICERPF_GAME_DIR: map files, type files and room files of the game built new from their XML, each with
    /// itself as the donor, give the same XML back; every region is whole structures, in one memory block.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn the_games_map_files_built_new_hold_the_same() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        use std::collections::BTreeMap;
        let every: usize = std::env::var("VICERPF_SURVEY_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(100);
        let (mut same, mut why, mut sizes, mut nth) = (BTreeMap::<u8, usize>::new(), BTreeMap::<String, (usize, String)>::new(), [0usize; 2], 0);
        for a in ctx.archives(&dir).unwrap() {
            for e in a.entries.iter().filter(|e| e.virt > 0 && matches!(e.ty, Some(11 | 73))) {
                nth += 1;
                if nth % every != 0 { continue }
                let Ok(d) = a.read(&ctx.exe, e) else { continue };
                if d.get(0x10..0x14) != Some(b"0DRP") || crate::texttable::entries(&d).is_ok_and(|t| t.is_some()) { continue }
                let Ok(Some(x)) = to_xml(&d, e.virt, &Dict(&|_| None)) else { continue };
                match build(&d, e.virt, &x) {
                    Ok((b, virt)) => {
                        assert_eq!(values(&xml(&b, virt)), values(&x), "{}/{}", a.label, ctx.name(e));
                        assert_eq!(super::super::resource::cut_region(&b, virt as usize), None);
                        let doc = super::super::resource::parse(&b, virt as usize).unwrap();
                        assert!(doc.blocks.iter().all(|b| doc.structs.get(&b.0).is_none_or(|s| s.0 == 0 || b.2 % s.0 as usize == 0)));
                        *same.entry(e.ty.unwrap()).or_default() += 1;
                        sizes[0] += d.len();
                        sizes[1] += b.len();
                    }
                    Err(err) => {
                        let w = format!("{err:#}").split(' ').filter(|w| !w.starts_with("(line") && !w.ends_with("):")).collect::<Vec<_>>().join(" ");
                        why.entry(w).or_insert((0, format!("{}/{}", a.label, ctx.name(e)))).0 += 1;
                    }
                }
            }
        }
        println!("built the same, by entry type: {same:?}; bytes {sizes:?}");
        for (w, n) in &why { println!("REFUSED {n:?} {w}") }
        assert!(same.values().sum::<usize>() > 100);
    }
}
