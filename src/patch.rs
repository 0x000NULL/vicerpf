//! Patch mods: `<entry>.patch.json`, a list of changes to one entry, applied in load order on top of what
//! the mods before did. Two mods can each add to one list, which a whole `.xml` of each cannot (the later
//! one wins). The changes:
//!
//! - `{"xpath": "...", "add": "<Item>...</Item>"}`: the XML put inside each element the path finds, last
//!   (in a PSO's sorted map, at its key's place);
//!   `replace` puts it in their place, `remove: true` takes them out, `set` changes their text. A path
//!   that ends in `/@name` names an attribute: `set` gives it a value, `remove` takes it out.
//! - `{"offset": 64, "find": "01 00", "replace": "02 00"}`: bytes of the entry, at that offset.
//! - `{"find": "...", "replace": "..."}`: text of a text entry, found exactly once (or `count` times).
//!
//! `set` takes `expect` too: the value or text it must find first.
//!
//! XPath works on the XML `convert` writes for PSIN files, PSO resources and RBF0 files, and on XML
//! files of the game. `"sha256"` (the entry's, as the patch was made against it) refuses the patch
//! when the entry has changed: after a game update, or under another mod's whole file. A byte or text
//! patch must have it.
//!
//! The XPath is a subset: `/a/b`, `//b`, `*`, and `[2]`, `[last()]`, `[@k]`, `[@k='v']`, `[k]` (a child),
//! `[k='v']` (a child's text) and `[text()='v']` on a step. A name or value matches the one in the XML, or its
//! joaat when the XML has a hash there (`_0x1234ABCD`), so a PSO's names can be written as `convert`
//! shows them with the executable's names.

use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::path::Path;
use vicerpf_core::hash::joaat;

pub const SUFFIX: &str = ".patch.json";

/// The entry a patch file is for: `a/global.patch.json` -> `a/global`.
pub fn stem(f: &str) -> Option<&str> {
    let n = f.len().checked_sub(SUFFIX.len())?;
    f.get(n..)?.eq_ignore_ascii_case(SUFFIX).then(|| &f[..n])
}

#[derive(Clone, Debug)]
enum Node {
    El(El),
    Text(String),
    Comment(String),
}

#[derive(Clone, Debug, Default)]
struct El {
    name: String,
    attrs: Vec<(String, String)>,
    kids: Vec<Node>,
    /// a PSO map (`mark_maps`)
    map: bool,
}

impl El {
    fn read(n: roxmltree::Node) -> El {
        let kids = n
            .children()
            .filter_map(|c| {
                if c.is_element() {
                    Some(Node::El(El::read(c)))
                } else if c.is_text() {
                    Some(Node::Text(c.text().unwrap_or("").to_string()))
                } else if c.is_comment() {
                    Some(Node::Comment(c.text().unwrap_or("").to_string()))
                } else {
                    None
                }
            })
            .collect();
        El { name: n.tag_name().name().to_string(), attrs: n.attributes().map(|a| (a.name().to_string(), a.value().to_string())).collect(), kids, map: false }
    }

    fn text(&self) -> String {
        self.kids.iter().filter_map(|k| if let Node::Text(t) = k { Some(t.as_str()) } else { None }).collect::<String>().trim().to_string()
    }

    fn elements(&self) -> impl Iterator<Item = &El> {
        self.kids.iter().filter_map(|k| if let Node::El(e) = k { Some(e) } else { None })
    }

    fn attr(&self, k: &str) -> Option<&str> {
        self.attrs.iter().find(|a| same(k, &a.0)).map(|a| a.1.as_str())
    }

    fn write(&self, out: &mut String) {
        out.push('<');
        out.push_str(&self.name);
        for (k, v) in &self.attrs {
            out.push_str(&format!(" {k}=\"{}\"", esc(v, true)));
        }
        if self.kids.is_empty() {
            out.push_str("/>");
            return;
        }
        out.push('>');
        for k in &self.kids {
            match k {
                Node::El(e) => e.write(out),
                Node::Text(t) => out.push_str(&esc(t, false)),
                Node::Comment(c) => out.push_str(&format!("<!--{c}-->")),
            }
        }
        out.push_str(&format!("</{}>", self.name));
    }

    /// `new` put inside, last: before the whitespace that ends this element, each on a line of the
    /// indentation its last element has. In a map whose keys are in order (a sorted map must stay
    /// sorted), an item goes at its key's place instead, and a key the map has is refused.
    fn append(&mut self, new: &[El]) -> Result<()> {
        for e in new {
            let keys: Option<Vec<i128>> = self.map.then(|| self.elements().map(key).collect()).flatten();
            if let (Some(keys), Some(k)) = (keys.filter(|k| k.windows(2).all(|w| w[0] < w[1])), key(e)) {
                ensure!(!keys.contains(&k), "<{}> has the key {} already: replace that item instead", self.name, e.elements().next().unwrap().text());
                if let Some(n) = keys.iter().position(|&x| x > k) {
                    let j = self.kids.iter().enumerate().filter(|(_, c)| matches!(c, Node::El(_))).nth(n).unwrap().0;
                    let indent = match j.checked_sub(1).map(|i| &self.kids[i]) {
                        Some(Node::Text(t)) if t.trim().is_empty() => Some(Node::Text(t.clone())),
                        _ => None,
                    };
                    self.kids.splice(j..j, std::iter::once(Node::El(e.clone())).chain(indent));
                    continue;
                }
            }
            let tail = matches!(self.kids.last(), Some(Node::Text(t)) if t.trim().is_empty()).then(|| self.kids.pop().unwrap());
            let indent = self.kids.iter().rev().skip_while(|k| !matches!(k, Node::El(_))).nth(1).and_then(|k| if let Node::Text(t) = k { t.trim().is_empty().then(|| t.clone()) } else { None });
            if let Some(i) = indent {
                self.kids.push(Node::Text(i));
            }
            self.kids.push(Node::El(e.clone()));
            self.kids.extend(tail);
        }
        Ok(())
    }

    /// Marks the elements that have `n` by `maps` (`pso::maps`), in order.
    fn mark_maps(&mut self, maps: &[bool], i: &mut usize) {
        if self.attrs.iter().any(|a| a.0 == "n") {
            self.map = maps.get(*i) == Some(&true);
            *i += 1;
        }
        for k in &mut self.kids {
            if let Node::El(e) = k {
                e.mark_maps(maps, i);
            }
        }
    }
}

/// A map item's key, its first value, as the writer stores it: hex, a number, or a name's joaat.
fn key(e: &El) -> Option<i128> {
    let t = e.elements().next()?.text();
    Some(match t.strip_prefix("0x") {
        Some(h) => i128::from_str_radix(h, 16).ok()?,
        None => t.parse().unwrap_or(joaat(&t) as i128),
    })
}

fn esc(s: &str, attr: bool) -> String {
    let s = s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    if attr { s.replace('"', "&quot;") } else { s }
}

/// A name or value the patch gives against the XML's: the same, or the XML's is the joaat of it.
fn same(patch: &str, xml: &str) -> bool {
    patch == xml || xml.strip_prefix("_0x").or_else(|| xml.strip_prefix("0x")).filter(|h| h.len() == 8).and_then(|h| u32::from_str_radix(h, 16).ok()).is_some_and(|h| joaat(patch) == h)
}

/// An XML document: what comes before its root element (declaration, comments), the root under an
/// unnamed node (so a path's first step finds it as a child), and what comes after.
struct Doc {
    head: String,
    top: El,
    tail: String,
}

impl Doc {
    fn parse(xml: &str) -> Result<Doc> {
        let d = roxmltree::Document::parse(xml).context("reading the XML")?;
        let root = d.root_element();
        let r = root.range();
        Ok(Doc { head: xml[..r.start].to_string(), top: El { kids: vec![Node::El(El::read(root))], ..El::default() }, tail: xml[r.end..].to_string() })
    }

    fn write(&self) -> String {
        let mut s = self.head.clone();
        self.top.elements().next().unwrap().write(&mut s);
        s + &self.tail
    }

    fn at(&self, path: &[usize]) -> &El {
        path.iter().fold(&self.top, |e, &i| match &e.kids[i] {
            Node::El(k) => k,
            _ => unreachable!(),
        })
    }

    fn at_mut(&mut self, path: &[usize]) -> &mut El {
        path.iter().fold(&mut self.top, |e, &i| match &mut e.kids[i] {
            Node::El(k) => k,
            _ => unreachable!(),
        })
    }
}

/// The elements inside `fragment` (several may be given one after the other).
fn fragment(s: &str) -> Result<Vec<El>> {
    let wrapped = format!("<r>{s}</r>");
    let d = roxmltree::Document::parse(&wrapped).context("reading the XML to put in")?;
    let v: Vec<El> = d.root_element().children().filter(|c| c.is_element()).map(El::read).collect();
    ensure!(!v.is_empty(), "no element in the XML to put in");
    Ok(v)
}

enum Pred {
    Pos(usize),
    Last,
    Attr(String, Option<String>),
    Has(String),
    Child(String, String),
    Text(String),
}

struct Step {
    deep: bool,
    name: String,
    preds: Vec<Pred>,
}

fn unquote(s: &str) -> Option<String> {
    let s = s.trim();
    let q = s.chars().next().filter(|c| *c == '\'' || *c == '"')?;
    (s.len() >= 2 && s.ends_with(q)).then(|| s[1..s.len() - 1].to_string())
}

fn pred(p: &str) -> Result<Pred> {
    let p = p.trim();
    if let Ok(n) = p.parse::<usize>() {
        ensure!(n > 0, "[0]: positions count from 1");
        return Ok(Pred::Pos(n));
    }
    if p == "last()" {
        return Ok(Pred::Last);
    }
    let (k, v) = match p.split_once('=') {
        Some((k, v)) => (k.trim(), Some(unquote(v).with_context(|| format!("[{p}]: the value is not in quotes"))?)),
        None => (p, None),
    };
    Ok(match (k.strip_prefix('@'), v) {
        (Some(a), v) => Pred::Attr(a.to_string(), v),
        (None, Some(v)) if k == "text()" => Pred::Text(v),
        (None, v) if !k.is_empty() && !k.contains(['(', '[', '/', ' ', '\'', '"']) => match v {
            Some(v) => Pred::Child(k.to_string(), v),
            None => Pred::Has(k.to_string()),
        },
        _ => bail!("[{p}]: not a test this XPath has (a position, last(), @name, @name='v', name, name='v' or text()='v')"),
    })
}

/// The steps of `path`, and the attribute it ends in.
fn parse_path(path: &str) -> Result<(Vec<Step>, Option<String>)> {
    ensure!(path.starts_with('/'), "{path}: a path starts at the root, with / or //");
    let mut s = path;
    let mut steps = Vec::new();
    while !s.is_empty() {
        let deep = s.starts_with("//");
        s = &s[if deep { 2 } else { 1 }..];
        if let Some(a) = s.strip_prefix('@') {
            ensure!(!deep && !a.is_empty() && !a.contains(['/', '[']) && !steps.is_empty(), "{path}: an attribute (/@name) can only end the path");
            return Ok((steps, Some(a.to_string())));
        }
        let end = s.find(['[', '/']).unwrap_or(s.len());
        let name = &s[..end];
        ensure!(!name.is_empty(), "{path}: a step has no name (use * for any element)");
        s = &s[end..];
        let mut preds = Vec::new();
        while let Some(rest) = s.strip_prefix('[') {
            let mut quote = None;
            let close = rest
                .char_indices()
                .find(|&(_, c)| {
                    match (quote, c) {
                        (None, '\'' | '"') => quote = Some(c),
                        (Some(q), _) if c == q => quote = None,
                        (None, ']') => return true,
                        _ => {}
                    }
                    false
                })
                .map(|x| x.0)
                .with_context(|| format!("{path}: a [ is not closed"))?;
            preds.push(pred(&rest[..close])?);
            s = &rest[close + 1..];
        }
        ensure!(s.is_empty() || s.starts_with('/'), "{path}: {s} is not a step");
        steps.push(Step { deep, name: name.to_string(), preds });
    }
    Ok((steps, None))
}

fn under(doc: &Doc, p: &[usize], out: &mut Vec<Vec<usize>>) {
    out.push(p.to_vec());
    for (i, k) in doc.at(p).kids.iter().enumerate() {
        if matches!(k, Node::El(_)) {
            under(doc, &[p, &[i]].concat(), out);
        }
    }
}

/// The elements `steps` find, in document order, as paths of child indices from the top.
fn select(doc: &Doc, steps: &[Step]) -> Vec<Vec<usize>> {
    let mut ctx = vec![Vec::new()];
    for s in steps {
        let mut next = Vec::new();
        for c in &ctx {
            let mut parents = Vec::new();
            if s.deep {
                under(doc, c, &mut parents);
            } else {
                parents.push(c.clone());
            }
            for p in parents {
                let mut cand: Vec<Vec<usize>> = doc
                    .at(&p)
                    .kids
                    .iter()
                    .enumerate()
                    .filter(|(_, k)| matches!(k, Node::El(e) if s.name == "*" || same(&s.name, &e.name)))
                    .map(|(i, _)| [&p[..], &[i]].concat())
                    .collect();
                for pr in &s.preds {
                    cand = match pr {
                        Pred::Pos(n) => cand.get(n - 1).cloned().into_iter().collect(),
                        Pred::Last => cand.last().cloned().into_iter().collect(),
                        Pred::Attr(k, v) => cand.into_iter().filter(|c| doc.at(c).attr(k).is_some_and(|x| v.as_ref().is_none_or(|v| same(v, x)))).collect(),
                        Pred::Has(k) => cand.into_iter().filter(|c| doc.at(c).elements().any(|e| same(k, &e.name))).collect(),
                        Pred::Child(k, v) => cand.into_iter().filter(|c| doc.at(c).elements().any(|e| same(k, &e.name) && same(v, &e.text()))).collect(),
                        Pred::Text(v) => cand.into_iter().filter(|c| same(v, &doc.at(c).text())).collect(),
                    };
                }
                next.extend(cand);
            }
        }
        next.sort();
        next.dedup();
        ctx = next;
    }
    ctx
}

/// One XPath change to `doc`; `count`: a PSO array's `n` follows the items it holds.
fn change(doc: &mut Doc, op: &Value, count: bool) -> Result<()> {
    let path = op["xpath"].as_str().context("xpath is not text")?;
    let (steps, attr) = parse_path(path)?;
    let found = select(doc, &steps);
    ensure!(!found.is_empty(), "{path} finds nothing in the entry");
    let what: Vec<&str> = ["add", "replace", "remove", "set"].into_iter().filter(|k| !op[*k].is_null()).collect();
    ensure!(what.len() == 1, "{path}: give one of add, replace, remove and set");
    let text = |k: &str| op[k].as_str().with_context(|| format!("{k} is not text"));
    let recount = |e: &mut El| {
        if count && e.attr("n").is_some() {
            let n = e.elements().count().to_string();
            e.attrs.iter_mut().find(|a| a.0 == "n").unwrap().1 = n;
        }
    };
    ensure!(op["expect"].is_null() || op["expect"].is_string(), "{path}: expect is not text: put it in quotes");
    if let Some(a) = attr {
        for p in found {
            let e = doc.at_mut(&p);
            match what[0] {
                "set" => match e.attrs.iter_mut().find(|x| same(&a, &x.0)) {
                    Some(x) => {
                        ensure!(op["expect"].as_str().is_none_or(|w| w == x.1), "{path}: the value is {:?}, not the {:?} the patch expects", x.1, op["expect"].as_str().unwrap_or_default());
                        x.1 = text("set")?.to_string()
                    }
                    None => {
                        ensure!(op["expect"].is_null(), "{path}: <{}> has no attribute {a}, and the patch expects one", e.name);
                        e.attrs.push((a.clone(), text("set")?.to_string()))
                    }
                },
                "remove" => {
                    let n = e.attrs.len();
                    e.attrs.retain(|x| !same(&a, &x.0));
                    ensure!(e.attrs.len() < n, "{path}: <{}> has no attribute {a}", e.name);
                }
                w => bail!("{path}: an attribute takes set or remove, not {w}"),
            }
        }
        return Ok(());
    }
    // the last first: a change does not move what is before it
    for p in found.into_iter().rev() {
        let (parent, i) = p.split_at(p.len() - 1);
        match what[0] {
            "add" => {
                let e = doc.at_mut(&p);
                e.append(&fragment(text("add")?)?)?;
                recount(e);
            }
            "replace" => {
                ensure!(!parent.is_empty(), "{path}: the root element cannot be replaced");
                let new = fragment(text("replace")?)?;
                let e = doc.at_mut(parent);
                drop(e.kids.splice(i[0]..=i[0], new.into_iter().map(Node::El)));
                recount(e);
            }
            "remove" => {
                ensure!(op["remove"] == Value::Bool(true), "{path}: remove takes true");
                ensure!(!parent.is_empty(), "{path}: the root element cannot be removed");
                let e = doc.at_mut(parent);
                e.kids.remove(i[0]);
                // and the line it was on
                if i[0] > 0 && matches!(&e.kids[i[0] - 1], Node::Text(t) if t.trim().is_empty()) {
                    e.kids.remove(i[0] - 1);
                }
                recount(e);
            }
            _ => {
                let e = doc.at_mut(&p);
                ensure!(e.elements().next().is_none(), "{path}: <{}> holds elements, so set cannot change its text; use replace", e.name);
                ensure!(op["expect"].as_str().is_none_or(|w| w == e.text()), "{path}: the text is {:?}, not the {:?} the patch expects", e.text(), op["expect"].as_str().unwrap_or_default());
                e.kids = vec![Node::Text(text("set")?.to_string())];
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Form {
    Pso,
    Rbf,
    Text,
}

fn hexbytes(s: &str) -> Result<Vec<u8>> {
    let h: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    ensure!(h.is_ascii() && h.len() % 2 == 0, "{s}: not hex bytes");
    (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).with_context(|| format!("{s}: not hex bytes"))).collect()
}

/// `bytes` (the entry `name`, `virt` bytes of it virtual) with the patch file `file` applied; `original` is
/// what its `sha256` is checked against: the game's entry, or the whole file of a mod that replaces it.
/// Gives the bytes and their virtual size.
pub fn apply(file: &Path, original: &[u8], mut bytes: Vec<u8>, mut virt: u64, name: &str) -> Result<(Vec<u8>, u64)> {
    let text = crate::unconvert::utf8(&std::fs::read(file).with_context(|| format!("reading {}", file.display()))?, file)?;
    let p: Value = serde_json::from_str(&text).with_context(|| format!("reading {}", file.display()))?;
    let ops = p["patches"].as_array().with_context(|| format!("{}: no \"patches\" list", file.display()))?;
    let have: String = Sha256::digest(original).iter().map(|b| format!("{b:02x}")).collect();
    match p["sha256"].as_str() {
        Some(w) if !w.eq_ignore_ascii_case(&have) => bail!(
            "{}: made for a {name} whose SHA-256 is {w}, but this one's is {have}: the game was updated, or another mod's whole file replaces it. Make the patch again against it",
            file.display()
        ),
        None if ops.iter().any(|o| o["xpath"].is_null()) => bail!("{}: a byte or text patch needs the SHA-256 of the entry it was made for; this {name}'s is {have} (\"sha256\": \"{have}\")", file.display()),
        _ => {}
    }
    let mut i = 0;
    while i < ops.len() {
        let at = |i: usize| format!("{}: patch {}", file.display(), i + 1);
        let op = &ops[i];
        if !op["xpath"].is_null() {
            // a run of XPath changes: the entry as XML once, all of them, and back
            let form = if bytes.starts_with(b"PSIN") || crate::convert::pso_resource(&bytes) {
                Form::Pso
            } else if bytes.starts_with(crate::rbf::MAGIC) {
                Form::Rbf
            } else if crate::texttable::is_table(&bytes) {
                bail!("{}: {name} is a text table: its labels change through {name}.json, whose edits merge with other mods'", at(i))
            } else if std::str::from_utf8(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes)).is_ok_and(|s| s.trim_start().starts_with('<')) {
                Form::Text
            } else {
                bail!("{}: {name} is not XML, nor a PSIN, PSO or RBF0 file that converts to it: only byte patches apply to it", at(i))
            };
            let bom = form == Form::Text && bytes.starts_with(b"\xEF\xBB\xBF");
            let xml = match form {
                Form::Pso => crate::pso::to_xml(&bytes, virt, &crate::psin::Dict(&|_: u32| None))?.with_context(|| format!("{}: {name}'s data does not convert to XML", at(i)))?,
                Form::Rbf => crate::rbf::to_xml(&bytes).with_context(|| at(i))?,
                Form::Text => String::from_utf8_lossy(&bytes[if bom { 3 } else { 0 }..]).into_owned(),
            };
            let mut doc = Doc::parse(&xml).with_context(|| at(i))?;
            if form == Form::Pso {
                doc.top.mark_maps(&crate::pso::maps(&bytes, virt)?, &mut 0);
            }
            while i < ops.len() && !ops[i]["xpath"].is_null() {
                change(&mut doc, &ops[i], form == Form::Pso).with_context(|| at(i))?;
                i += 1;
            }
            let xml = doc.write();
            let new = match form {
                Form::Pso => crate::pso::apply(&bytes, virt, &xml).with_context(|| format!("{}: the changed XML", file.display()))?,
                Form::Rbf => crate::rbf::apply(&xml).with_context(|| format!("{}: the changed XML", file.display()))?,
                Form::Text => [if bom { &b"\xEF\xBB\xBF"[..] } else { b"" }, xml.as_bytes()].concat(),
            };
            // a PSO resource keeps its physical block: what it grows by is virtual
            if virt > 0 {
                virt = (virt + new.len() as u64).saturating_sub(bytes.len() as u64);
            }
            bytes = new;
            continue;
        }
        let find = op["find"].as_str().with_context(|| format!("{}: give xpath, or find and replace", at(i)))?;
        let repl = op["replace"].as_str().with_context(|| format!("{}: replace is not text", at(i)))?;
        if let Some(off) = op.get("offset") {
            let off = off.as_u64().with_context(|| format!("{}: offset is not a number", at(i)))? as usize;
            let (f, r) = (hexbytes(find).with_context(|| at(i))?, hexbytes(repl).with_context(|| at(i))?);
            ensure!(f.len() == r.len(), "{}: find and replace are of different lengths ({} and {} bytes)", at(i), f.len(), r.len());
            let got = bytes.get(off..off + f.len()).with_context(|| format!("{}: offset {off} is past the end of {name} ({} bytes)", at(i), bytes.len()))?;
            ensure!(got == f, "{}: the bytes at offset {off} are {}, not {find}", at(i), got.iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "));
            bytes[off..off + f.len()].copy_from_slice(&r);
        } else {
            let s = std::str::from_utf8(&bytes).map_err(|_| anyhow::anyhow!("{}: {name} is not text: give an offset and hex bytes", at(i)))?;
            let want = op.get("count").map_or(Some(1), Value::as_u64).with_context(|| format!("{}: count is not a number", at(i)))? as usize;
            let n = s.matches(find).count();
            ensure!(n == want, "{}: {find:?} is in {name} {n} times; it must be there {want}", at(i));
            bytes = s.replace(find, repl).into_bytes();
        }
        i += 1;
    }
    Ok((bytes, virt))
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "<?xml version=\"1.0\"?>\n<!-- a list -->\n<root>\n  <List n=\"1\">\n    <Item type=\"A\"><Name>one</Name></Item>\n  </List>\n  <Other k=\"v\">x</Other>\n</root>\n";

    fn patch(dir: &Path, n: &str, v: Value) -> std::path::PathBuf {
        let p = dir.join(format!("{n}{SUFFIX}"));
        std::fs::write(&p, v.to_string()).unwrap();
        p
    }

    fn tmp(n: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("vicerpf-patch-{n}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Two mods each add an item to one list: both are there, after the game's own, with `n` counting
    /// them for a PSO; the rest of the file is as it was.
    #[test]
    fn two_patches_add_to_one_list() {
        let d = tmp("list");
        let a = patch(&d, "a", serde_json::json!({"patches": [{"xpath": "/root/List", "add": "<Item type=\"A\"><Name>two</Name></Item>"}]}));
        let b = patch(&d, "b", serde_json::json!({"patches": [{"xpath": "//List[Item/Name='one']", "add": "<Item type=\"A\"><Name>three</Name></Item>"}]}));
        let b2 = patch(&d, "b2", serde_json::json!({"patches": [{"xpath": "//List[Item]", "add": "<Item type=\"A\"><Name>three</Name></Item>"}]}));
        assert!(format!("{:#}", apply(&b, LIST.as_bytes(), LIST.as_bytes().to_vec(), 0, "x").unwrap_err()).contains("[Item/Name='one']"), "a child path in a test is refused");
        let (once, _) = apply(&a, LIST.as_bytes(), LIST.as_bytes().to_vec(), 0, "x").unwrap();
        let (twice, _) = apply(&b2, LIST.as_bytes(), once, 0, "x").unwrap();
        let s = String::from_utf8(twice).unwrap();
        assert_eq!(
            s,
            "<?xml version=\"1.0\"?>\n<!-- a list -->\n<root>\n  <List n=\"1\">\n    <Item type=\"A\"><Name>one</Name></Item>\n    <Item type=\"A\"><Name>two</Name></Item>\n    <Item type=\"A\"><Name>three</Name></Item>\n  </List>\n  <Other k=\"v\">x</Other>\n</root>\n"
        );
        // with `n` kept (a PSO array)
        let mut doc = Doc::parse(LIST).unwrap();
        change(&mut doc, &serde_json::json!({"xpath": "/root/List", "add": "<Item/><Item/>"}), true).unwrap();
        assert!(doc.write().contains("<List n=\"3\">"));
        change(&mut doc, &serde_json::json!({"xpath": "/root/List/Item[1]", "remove": true}), true).unwrap();
        assert!(doc.write().contains("<List n=\"2\">\n    <Item/>\n    <Item/>\n  </List>"), "{}", doc.write());
        let _ = std::fs::remove_dir_all(d);
    }

    /// replace, set, attributes, positions and hashed names.
    #[test]
    fn the_other_changes() {
        let mut doc = Doc::parse(LIST).unwrap();
        let mut c = |v: Value| change(&mut doc, &v, false);
        c(serde_json::json!({"xpath": "//Other/@k", "set": "w & \"q\""})).unwrap();
        c(serde_json::json!({"xpath": "//Other", "set": "<y>"})).unwrap();
        c(serde_json::json!({"xpath": "/root/List/Item[last()]/@type", "remove": true})).unwrap();
        c(serde_json::json!({"xpath": "/*/List/*[Name='one']", "replace": "<New/>"})).unwrap();
        assert!(c(serde_json::json!({"xpath": "/root/Nope", "remove": true})).unwrap_err().to_string().contains("finds nothing"));
        assert!(c(serde_json::json!({"xpath": "/root/Other", "add": "<a/>", "set": "b"})).is_err());
        assert!(c(serde_json::json!({"xpath": "/root/List", "set": "b"})).unwrap_err().to_string().contains("holds elements"));
        assert_eq!(doc.write(), "<?xml version=\"1.0\"?>\n<!-- a list -->\n<root>\n  <List n=\"1\">\n    <New/>\n  </List>\n  <Other k=\"w &amp; &quot;q&quot;\">&lt;y&gt;</Other>\n</root>\n");
        // a PSO's hashed names, by the names they are hashes of
        let h = format!("<_0x{:08X} type=\"_0x{:08X}\"><_0x{:08X}>1</_0x{:08X}></_0x{:08X}>", joaat("CThing"), joaat("CThing"), joaat("health"), joaat("health"), joaat("CThing"));
        let mut doc = Doc::parse(&h).unwrap();
        change(&mut doc, &serde_json::json!({"xpath": "/CThing[@type='CThing']/health", "set": "200"}), true).unwrap();
        assert!(doc.write().contains(">200<"));
        for bad in ["root", "/root[", "/root[@k=v]", "/root/@k/x", "/root[contains(a)]", "/root[0]"] {
            assert!(parse_path(bad).is_err(), "{bad}");
        }
    }

    /// An `expect` written as a number is refused, not passed over: the values in a file are text.
    #[test]
    fn an_expect_that_is_not_text_is_refused() {
        for path in ["//Other", "//Other/@k"] {
            let mut doc = Doc::parse(LIST).unwrap();
            let e = change(&mut doc, &serde_json::json!({"xpath": path, "expect": 10, "set": "20"}), false).unwrap_err().to_string();
            assert!(e.contains(path) && e.contains("put it in quotes"), "{e}");
            let e = change(&mut doc, &serde_json::json!({"xpath": path, "expect": "10", "set": "20"}), false).unwrap_err().to_string();
            assert!(e.contains("not the \"10\" the patch expects"), "{e}");
        }
    }

    /// A byte patch with a letter outside ASCII among its hex digits is refused.
    #[test]
    fn hex_with_another_letter_is_refused() {
        let d = tmp("hex");
        let orig = b"ABCD hello";
        let sum: String = Sha256::digest(orig).iter().map(|b| format!("{b:02x}")).collect();
        for (n, op) in [("f", serde_json::json!({"offset": 1, "find": "4\u{e9}1", "replace": "62 63"})), ("r", serde_json::json!({"offset": 1, "find": "42 43", "replace": "6\u{e9}2"}))] {
            let p = patch(&d, n, serde_json::json!({"sha256": sum, "patches": [op]}));
            let e = format!("{:#}", apply(&p, orig, orig.to_vec(), 0, "x").unwrap_err());
            assert!(e.contains("not hex bytes"), "{e}");
        }
        let _ = std::fs::remove_dir_all(d);
    }

    /// A patch whose original changed is refused with the reason; byte and text patches need the hash.
    #[test]
    fn a_changed_original_is_refused() {
        let d = tmp("guard");
        let orig = b"\x01\x02\x03\x04 hello";
        let sum: String = Sha256::digest(orig).iter().map(|b| format!("{b:02x}")).collect();
        let bytes = patch(&d, "bytes", serde_json::json!({"sha256": sum, "patches": [{"offset": 1, "find": "02 03", "replace": "AA BB"}, {"find": "hello", "replace": "world"}]}));
        assert!(apply(&bytes, orig, orig.to_vec(), 0, "x").unwrap_err().to_string().contains("not text"), "the bytes are not UTF-8");
        let orig = b"ABCD hello";
        let sum: String = Sha256::digest(orig).iter().map(|b| format!("{b:02x}")).collect();
        let bytes = patch(&d, "bytes", serde_json::json!({"sha256": sum, "patches": [{"offset": 1, "find": "42 43", "replace": "62 63"}, {"find": "hello", "replace": "world"}]}));
        assert_eq!(apply(&bytes, orig, orig.to_vec(), 0, "x").unwrap().0, b"AbcD world");
        let e = apply(&bytes, b"ABCD hullo", b"ABCD hullo".to_vec(), 0, "x.meta").unwrap_err().to_string();
        assert!(e.contains("made for a x.meta whose SHA-256 is") && e.contains("the game was updated"), "{e}");
        let unguarded = patch(&d, "u", serde_json::json!({"patches": [{"find": "hello", "replace": "world"}]}));
        assert!(apply(&unguarded, orig, orig.to_vec(), 0, "x").unwrap_err().to_string().contains(&format!("\"sha256\": \"{sum}\"")));
        let wrong = patch(&d, "w", serde_json::json!({"sha256": sum, "patches": [{"offset": 0, "find": "00", "replace": "01"}]}));
        assert!(apply(&wrong, orig, orig.to_vec(), 0, "x").unwrap_err().to_string().contains("are 41, not 00"));
        assert_eq!(stem("a/b/global.PATCH.json"), Some("a/b/global"));
        assert_eq!(stem("a/global.json"), None);
        let _ = std::fs::remove_dir_all(d);
    }

    /// Two patches add an item to the Brief tab's index list of the map screen (an RBF0 file), through
    /// unconvert as a mod install applies them (VICERPF_GAME_DIR).
    #[test]
    #[ignore]
    fn two_patches_add_to_a_game_list() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let (a, e) = ctx.open(&format!("{}/data.rpf/data/ui/ui_content.rpf/map_scripted/screens/map_scripted_main.zmt", dir.display())).unwrap();
        let data = a.read(&ctx.exe, &e.unwrap()).unwrap();
        let d = tmp("game");
        let add = |n: &str, label: &str| {
            let item = format!("<Item type=\"UIText\"><Name>TXT_{n}</Name><Text>{label}</Text></Item>");
            patch(&d, n, serde_json::json!({"patches": [{"xpath": "//Item[Name='SP_Index']/Children", "add": item}]}))
        };
        let files = vec![(SUFFIX.to_string(), add("a", "PROG_WEAPONS")), (SUFFIX.to_string(), add("b", "PROG_VEHICLES"))];
        let out = crate::unconvert::entry(&[], &vicerpf_core::platform::XBOX_SERIES, &data, "map_scripted_main.zmt", 0, &files).unwrap();
        let x = crate::rbf::to_xml(&out).unwrap();
        let (i, j) = (x.find("<Name>TXT_a</Name>").unwrap(), x.find("<Name>TXT_b</Name>").unwrap());
        assert!(x.find("BRF_INDX_OBJ").unwrap() < i && i < j, "after the game's own items, in load order");
        assert_eq!(crate::rbf::to_xml(&data).unwrap().matches("<Item").count() + 2, x.matches("<Item").count());
        let _ = std::fs::remove_dir_all(d);
    }

    /// A patch adds a copy of an entity to a map file's entities (a PSO resource's array): the array is one
    /// longer, `n` says so, and the virtual block grows by the item (VICERPF_GAME_DIR).
    #[test]
    #[ignore]
    fn a_patch_adds_to_a_pso_array() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let path = "levels.rpf/levels/americas/map/environment/island_01/city/suburbs_south/ss_metadata.rpf/ss_07_hd_11_104_154.zmap";
        let (a, e) = ctx.open(&format!("{}/{path}", dir.display())).unwrap();
        let e = e.unwrap();
        let data = a.read(&ctx.exe, &e).unwrap();
        let xml = crate::pso::to_xml(&data, e.virt, &crate::psin::Dict(&|_: u32| None)).unwrap().unwrap();
        let doc = Doc::parse(&xml).unwrap();
        let (steps, _) = parse_path("/*/_0xCCAB9307/Item[1]").unwrap();
        let mut item = String::new();
        doc.at(&select(&doc, &steps)[0]).write(&mut item);
        let d = tmp("pso");
        let p = patch(&d, "a", serde_json::json!({"patches": [{"xpath": "/*/_0xCCAB9307", "add": item}]}));
        let out = crate::unconvert::entry(&[], &vicerpf_core::platform::XBOX_SERIES, &data, "ss_07_hd_11_104_154.zmap", e.virt, &[(SUFFIX.to_string(), p)]).unwrap();
        assert!(out.len() > data.len());
        let back = crate::pso::to_xml(&out, e.virt + (out.len() - data.len()) as u64, &crate::psin::Dict(&|_: u32| None)).unwrap().unwrap();
        assert!(xml.contains("<_0xCCAB9307 n=\"30\">") && back.contains("<_0xCCAB9307 n=\"31\">"));
        assert_eq!(back.matches(item.lines().nth(1).unwrap().trim()).count(), 2, "the copy is there beside the original");
        let _ = std::fs::remove_dir_all(d);
    }

    /// Two mods each add a colour to the UI colour table, a map sorted by joaat: both keys go in at
    /// their places and the table reads back sorted, with 1,012 colours.
    #[test]
    #[ignore]
    fn two_patches_add_to_the_colour_table() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let (a, e) = ctx.open(&format!("{}/data.rpf/aeedada88c420773.zmt", dir.display())).unwrap();
        let e = e.unwrap();
        let data = a.read(&ctx.exe, &e).unwrap();
        let xml = crate::pso::to_xml(&data, e.virt, &crate::psin::Dict(&|_: u32| None)).unwrap().unwrap();
        let doc = Doc::parse(&xml).unwrap();
        let (steps, _) = parse_path("/*/_0x2B020DDD/Item[1]").unwrap();
        let mut item = String::new();
        doc.at(&select(&doc, &steps)[0]).write(&mut item);
        let first = item.lines().nth(1).unwrap().trim().to_string();
        let d = tmp("colours");
        let ps: Vec<_> = [0x8000_0001u32, 0x0000_0002].iter().enumerate().map(|(i, k)| {
            let new = item.replace(&first, &format!("<_0x6098A50E>0x{k:08X}</_0x6098A50E>"));
            (SUFFIX.to_string(), patch(&d, &format!("m{i}"), serde_json::json!({"patches": [{"xpath": "/*/_0x2B020DDD", "add": new}]})))
        }).collect();
        let out = crate::unconvert::entry(&[], &vicerpf_core::platform::XBOX_SERIES, &data, "aeedada88c420773.zmt", e.virt, &ps).unwrap();
        let back = crate::pso::to_xml(&out, e.virt + (out.len() - data.len()) as u64, &crate::psin::Dict(&|_: u32| None)).unwrap().unwrap();
        assert!(back.contains("<_0x2B020DDD n=\"1012\">"));
        let keys: Vec<u32> = back.lines().filter_map(|l| l.trim().strip_prefix("<_0x6098A50E>0x")).map(|k| u32::from_str_radix(&k[..8], 16).unwrap()).collect();
        assert!(keys.contains(&0x8000_0001) && keys.contains(&2));
        assert!(keys[..1012].windows(2).all(|w| w[0] < w[1]), "the map's keys are in order");
        let _ = std::fs::remove_dir_all(d);
    }
}
