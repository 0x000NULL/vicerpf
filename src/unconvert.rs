//! The other direction of `convert`: files as `convert` writes them, edited, back into the entry they
//! came from. The original entry is the template, so what a converted form leaves out (layout,
//! padding, values not shown) stays as it was, and an unedited file gives the entry's own bytes.
//!
//! - `<entry>.json` (text table): texts by label, `texttable::apply`.
//! - `<entry>.xml` (PSIN data): values, written in place, `pso::apply`.
//! - `<entry>/<texture>.png` (texture dictionary): the texture's pixels, every mip level made from
//!   the image and encoded in the texture's own format and tiling, `texture::replace`. The image must
//!   have the texture's size.
//! - `<entry>.opus`, or `<entry>/<index>_<hash>.opus` when it has more than one (AWC audio): a sound's
//!   Opus packets, `awc::import`; for a music stream, one file per channel replaced.

use crate::{awc, texttable, texture};
use anyhow::{bail, ensure, Context, Result};
use std::path::PathBuf;
use vicerpf_core::plugin::{CommandPlugin, Converter};

/// The extensions of the converted forms that stand for a whole entry (`<entry>.<ext>`).
pub const WHOLE: &[&str] = &["json", "opus", "xml"];

/// `data` (the entry `name`, `virt` bytes of virtual block) rebuilt from `files`: (the file's path
/// under the entry's folder, or `.<ext>` for `<entry>.<ext>`, and where it is).
pub fn entry(plugins: &[CommandPlugin], data: &[u8], name: &str, virt: u64, files: &[(String, PathBuf)]) -> Result<Vec<u8>> {
    let read = |p: &PathBuf| std::fs::read(p).with_context(|| format!("reading {}", p.display()));
    // a plugin that makes this extension of this entry, and converts back
    if let [(m, p)] = files {
        if let Some(pl) = plugins.iter().find(|pl| m.strip_prefix('.') == Some(pl.ext()) && pl.handles(name, data)) {
            if let Some(r) = pl.back(name, data, &read(p)?) {
                return r;
            }
            bail!("{name}: plugin {} does not convert back", pl.name());
        }
    }
    match files {
        // PSIN values are written in place from one file; two would leave the first one's edits out
        _ if files.iter().filter(|f| f.0 == ".xml").count() > 1 => bail!("{name}: more than one .xml file for this entry ({}); only one can be applied", files.iter().map(|f| f.1.display().to_string()).collect::<Vec<_>>().join(", ")),
        // several (one per mod): applied in order, each changing only the texts it differs from the game in
        _ if files.iter().all(|f| f.0 == ".json") && texttable::is_table(data) => {
            let mut edits = Vec::new();
            for (_, p) in files {
                edits.extend(texttable::from_json(&read(p)?).with_context(|| format!("reading {}", p.display()))?);
            }
            texttable::apply(data, &edits)
        }
        [(m, p)] if m == ".xml" && data.starts_with(b"PSIN") => {
            let xml = String::from_utf8(read(p)?).context("the XML is not UTF-8")?;
            crate::pso::apply(data, &xml)
        }
        _ if name.ends_with(".ztd") && virt > 0 => {
            let texs = texture::dictionary(data, virt as usize)?;
            let mut out = data.to_vec();
            for (m, p) in files {
                let stem = m.strip_suffix(".png").with_context(|| format!("{m}: a texture is replaced by a .png"))?;
                let t = texs.iter().find(|t| crate::safe(&t.name) == stem).with_context(|| format!("{name} has no texture {stem}"))?;
                let img = texture::read_png(&read(p)?).with_context(|| format!("reading {}", p.display()))?;
                texture::replace(&mut out, t, &img).with_context(|| format!("{name}/{stem}"))?;
            }
            ensure!(out.len() == data.len());
            Ok(out)
        }
        _ if data.starts_with(b"ADAT") => {
            let edits = files
                .iter()
                .map(|(m, p)| {
                    let i = if m == ".opus" { 0 } else { m.split('_').next().and_then(|n| n.parse().ok()).with_context(|| format!("{m}: not a stream file as convert names them (NNN_hash.opus)"))? };
                    Ok((i, read(p)?))
                })
                .collect::<Result<Vec<_>>>()?;
            awc::import(data, &edits)
        }
        _ => bail!("{name}: {} is not a converted form of this entry", files.iter().map(|f| f.1.display().to_string()).collect::<Vec<_>>().join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_xml_files_for_one_entry_are_refused() {
        let files = vec![(".xml".to_string(), PathBuf::from("a/x.xml")), (".xml".to_string(), PathBuf::from("b/x.xml"))];
        let err = format!("{:#}", entry(&[], b"PSIN", "x.pso", 0, &files).unwrap_err());
        assert!(err.contains("more than one .xml") && err.contains("a/x.xml") && err.contains("b/x.xml"), "{err}");
    }
}
