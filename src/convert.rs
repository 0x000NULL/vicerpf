//! `vicerpf convert`: entries to formats other tools read, with decoders that exist already.
//!
//! - PSIN (compiled game data) to XML, with forge9's parser (src/psin.rs): the document when the
//!   entry is a binary-XML DOM, else its schema (structs, members, enums). Names are resolved through
//!   the joaat hashes of the executable's strings.
//!
//! Textures (resource dictionaries in the archives, not the RDS5 stores bcpack-rs reads), AWC audio and
//! text tables have no Rust decoder for GTA VI yet, so they are not converted.

use crate::psin::{Dict, PsinContainer};
use crate::Ctx;
use anyhow::{Context, Result};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::Path;
use vicerpf_core::{hash, names, rpf::Archive};

/// joaat -> string, for every string of the executable that could be a name.
fn joaat_names(exe: &Path) -> Result<HashMap<u32, String>> {
    let data = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
    let mut map = HashMap::new();
    names::tokens(&data, |t| {
        if t.len() < 64 && !t.contains(' ') {
            map.entry(hash::joaat(t)).or_insert_with(|| t.to_string());
        }
    });
    Ok(map)
}

fn xml_attr(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

/// The XML of a PSIN entry.
pub fn psin_xml(data: &[u8], dict: &Dict) -> Result<String> {
    let c = PsinContainer::parse(data)?;
    if let Some(dom) = &c.dom {
        return Ok(dom.to_xml(dict));
    }
    let name = |h: u32| xml_attr(&(dict.0)(h).unwrap_or_else(|| format!("0x{h:08X}")));
    let mut x = String::from("<?xml version=\"1.0\"?>\n<!-- PSIN schema: the instance data is not decoded -->\n<psin>\n");
    for s in &c.structs {
        let _ = writeln!(x, "  <struct name=\"{}\" size=\"{}\">", name(s.name_hash), s.size);
        for m in &s.members {
            let _ = writeln!(x, "    <member name=\"{}\" offset=\"{}\" type=\"{}\" />", name(m.name_hash), m.offset, m.type_code);
        }
        x.push_str("  </struct>\n");
    }
    for e in &c.enums {
        let _ = writeln!(x, "  <enum name=\"{}\">", name(e.name_hash));
        for (v, n) in &e.values {
            let _ = writeln!(x, "    <value name=\"{}\" value=\"{v}\" />", name(*n as u32));
        }
        x.push_str("  </enum>\n");
    }
    x.push_str("</psin>\n");
    Ok(x)
}

pub fn run(ctx: &Ctx, exe: &Path, path: &str, out: &Path, recursive: bool) -> Result<()> {
    let (a, e) = ctx.open(path)?;
    let mut jobs: Vec<(Archive, Vec<usize>)> = Vec::new();
    match e {
        Some(e) => {
            let i = a.entries.iter().position(|x| x.name == e.name).unwrap();
            jobs.push((a, vec![i]));
        }
        None => {
            let mut all = Vec::new();
            if recursive { ctx.nested_all(a, &mut all) } else { all.push(a) }
            for a in all {
                let idx = (0..a.entries.len()).collect();
                jobs.push((a, idx));
            }
        }
    }
    let names = joaat_names(exe)?;
    let lookup = |h: u32| names.get(&h).cloned();
    let dict = Dict(&lookup);
    let (mut done, mut skipped, mut failed) = (0, 0, 0);
    for (a, idx) in &jobs {
        for &i in idx {
            let e = &a.entries[i];
            if a.is_archive(e) {
                continue;
            }
            let Ok(data) = a.read(&ctx.exe, e) else { failed += 1; continue };
            if !data.starts_with(b"PSIN") {
                skipped += 1;
                continue;
            }
            let mut p = out.to_path_buf();
            for part in a.label.split('/').chain(ctx.name(e).split('/')) {
                p.push(crate::safe(part));
            }
            p.set_extension(p.extension().map_or("xml".to_string(), |x| format!("{}.xml", x.to_string_lossy())));
            match psin_xml(&data, &dict) {
                Ok(x) => {
                    std::fs::create_dir_all(p.parent().unwrap())?;
                    std::fs::write(&p, x)?;
                    done += 1;
                }
                Err(err) => {
                    eprintln!("{}/{}: {err:#}", a.label, ctx.name(e));
                    failed += 1;
                }
            }
        }
    }
    if ctx.json {
        println!("{}", serde_json::json!({ "converted": done, "skipped": skipped, "failed": failed }));
    } else {
        println!("{done} converted to XML, {skipped} not PSIN (skipped), {failed} failed");
    }
    Ok(())
}
