//! `vicerpf hash` (text -> the game's hashes) and `vicerpf whatis` (hash -> the names that give it).

use anyhow::{bail, Context, Result};
use serde_json::json;
use std::path::Path;
use vicerpf_core::{hash, names::{self, Names}};

/// The one hash a kind word asks for, as printed bare.
fn one(kind: &str, t: &str) -> (String, String) {
    if kind == "joaat" { ("joaat".into(), format!("0x{:08X}", hash::joaat(t))) } else { ("name64".into(), format!("0x{:016X}", hash::name64(t))) }
}

pub fn hash(texts: &[String], json_out: bool) {
    // `joaat|murmur|name64 <text>...`: one bare hash line per text, so it can be piped; a single word is always text
    if let Some((kind, rest)) = texts.split_first().filter(|(k, r)| !r.is_empty() && ["joaat", "murmur", "name64"].contains(&k.as_str())) {
        for t in rest {
            let (name, hex) = one(kind, t);
            if json_out {
                let mut v = json!({ "text": t, name: hex });
                if kind == "joaat" { v["joaat_signed"] = (hash::joaat(t) as i32).into() }
                println!("{v}")
            } else {
                println!("{hex}")
            }
        }
        return;
    }
    for t in texts {
        let (j, m) = (hash::joaat(t), hash::name64(t));
        if json_out {
            println!("{}", json!({ "text": t, "joaat": format!("0x{j:08X}"), "joaat_signed": j as i32, "name64": format!("0x{m:016X}") }));
        } else {
            println!("{t}\n  joaat   0x{j:08X}  ({}, {} signed)\n  name64  0x{m:016X}  (MurmurHash3 x64 low 64: entry names)", j, j as i32);
        }
    }
}

/// A hash as typed: 0x-prefixed or 8/16-digit hex, else decimal (negative: a signed joaat).
fn parse(s: &str) -> Result<u64> {
    let h = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X"));
    if let Some(h) = h.or(((s.len() == 8 || s.len() == 16) && s.chars().all(|c| c.is_ascii_hexdigit())).then_some(s)) {
        return u64::from_str_radix(h, 16).with_context(|| format!("{s}: not a hex number"));
    }
    match s.parse::<i64>() {
        Ok(v) if v < 0 && v >= i32::MIN as i64 => Ok(v as i32 as u32 as u64),
        Ok(v) if v >= 0 => Ok(v as u64),
        _ => bail!("{s}: not a hash (hex like 0x7C407083, or decimal)"),
    }
}

/// The names (name list, and the executable's strings when given) whose joaat or name64 is `h`.
pub fn whatis(h: &str, names: &Names, exe: Option<&Path>, json_out: bool) -> Result<()> {
    let v = parse(h)?;
    let mut found: Vec<(String, &str, &str)> = Vec::new();
    if let Some(n) = names.get(v) {
        found.push((n.to_string(), "name64", "name list"));
    }
    if v <= u32::MAX as u64 {
        for n in names.all() {
            if hash::joaat(n) as u64 == v {
                found.push((n.to_string(), "joaat", "name list"));
            }
        }
        if let Some(exe) = exe {
            let data = std::fs::read(exe).with_context(|| format!("reading {}", exe.display()))?;
            names::tokens(&data, |t| {
                if hash::joaat(t) as u64 == v && !found.iter().any(|f| f.0.eq_ignore_ascii_case(t)) {
                    found.push((t.to_string(), "joaat", "executable"));
                }
            });
        }
    }
    for (n, kind, src) in &found {
        if json_out {
            println!("{}", json!({ "hash": format!("0x{v:X}"), "name": n, "kind": kind, "source": src }));
        } else {
            println!("{n}  ({kind}, {src})");
        }
    }
    if found.is_empty() {
        bail!("0x{v:X}: no known name{}", if exe.is_none() { " (with --exe, the executable's strings are searched too)" } else { "" });
    }
    Ok(())
}

/// `names export`: the name list as `name<TAB>source` lines under a `#` header (ViceViewerVI's layout),
/// sorted, gzip-compressed when `out` ends in .gz; with `missing_from`, only names that list lacks.
pub fn export(names: &Names, out: &Path, missing_from: Option<&Path>) -> Result<()> {
    use std::io::{Read, Write};
    let mut have = std::collections::HashSet::new();
    if let Some(p) = missing_from {
        let raw = std::fs::read(p).with_context(|| format!("reading {}", p.display()))?;
        let mut text = Vec::new();
        if raw.starts_with(&[0x1F, 0x8B]) {
            flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut text)?;
        } else {
            text = raw;
        }
        for l in String::from_utf8_lossy(&text).lines().filter(|l| !l.starts_with('#')) {
            let n = l.split('\t').next().unwrap_or("").trim();
            // their names keep the extension: compare as entries are hashed, without it
            have.insert(hash::name64(n.rsplit_once('.').filter(|(_, x)| !x.contains('/')).map_or(n, |(s, _)| s)));
            have.insert(hash::name64(n));
        }
    }
    let mut list: Vec<&str> = names.all().filter(|n| !have.contains(&hash::name64(n))).collect();
    list.sort_unstable();
    let mut text = String::from("# name list from vicerpf names build: path<TAB>where the path string was found\n");
    for n in &list {
        text.push_str(n);
        text.push_str("\tvicerpf names build\n");
    }
    let bytes = if out.extension().is_some_and(|x| x == "gz") {
        let mut z = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        z.write_all(text.as_bytes())?;
        z.finish()?
    } else {
        text.into_bytes()
    };
    if let Some(d) = out.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).with_context(|| format!("creating {}", d.display()))?;
    }
    std::fs::write(out, bytes).with_context(|| format!("writing {}", out.display()))?;
    println!("{} names written to {}", list.len(), out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_kind_word_hashes_each_text_alone() {
        assert_eq!(super::one("joaat", "a b").1, "0x".to_string() + &format!("{:08X}", vicerpf_core::hash::joaat("a b")));
        assert_eq!(super::one("murmur", "x").0, "name64");
    }

    #[test]
    fn hashes_parse_as_typed() {
        assert_eq!(super::parse("0x7C407083").unwrap(), 0x7C40_7083);
        assert_eq!(super::parse("7c407083").unwrap(), 0x7C40_7083);
        assert_eq!(super::parse("-1").unwrap(), 0xFFFF_FFFF);
        assert_eq!(super::parse("12345").unwrap(), 12345);
        assert!(super::parse("hello").is_err());
    }
}
