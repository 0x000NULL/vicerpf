//! The other direction of `convert`: files as `convert` writes them, edited, back into the entry they
//! came from. The original entry is the template, so what a converted form leaves out (layout,
//! padding, values not shown) stays as it was, and an unedited file gives the entry's own bytes.
//!
//! - `<entry>.json` (text table): texts by label, `texttable::apply`.
//! - `<entry>.xml` (PSIN data): values, written in place, `pso::apply`.
//! - `<entry>.xml` (RBF0 data): the file written again from the XML, `rbf::apply`.
//! - `<entry>/<texture>.png` (texture dictionary): the texture's pixels, every mip level made from
//!   the image and encoded in the texture's own format and tiling, `texture::replace`. The image must
//!   have the texture's size.
//! - `<entry>.opus`, or `<entry>/<index>_<hash>.opus` when it has more than one (AWC audio): a sound's
//!   Opus packets, `awc::import`; for a music stream, one file per channel replaced. `.wav` the same
//!   way for a PCM sound's samples.

use crate::{awc, texttable, texture};
use anyhow::{bail, ensure, Context, Result};
use std::path::PathBuf;
use vicerpf_core::platform::Platform;
use vicerpf_core::plugin::{CommandPlugin, Converter};

/// The extensions of the converted forms that stand for a whole entry (`<entry>.<ext>`).
pub const WHOLE: &[&str] = &["json", "opus", "wav", "xml"];

/// `data` (the entry `name`, `virt` bytes of virtual block) rebuilt from `files`: (the file's path
/// under the entry's folder, or `.<ext>` for `<entry>.<ext>`, and where it is).
pub fn entry(plugins: &[CommandPlugin], platform: &'static Platform, data: &[u8], name: &str, virt: u64, files: &[(String, PathBuf)]) -> Result<Vec<u8>> {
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
        [(m, p)] if m == ".xml" && data.starts_with(crate::rbf::MAGIC) => {
            let xml = String::from_utf8(read(p)?).context("the XML is not UTF-8")?;
            crate::rbf::apply(&xml).with_context(|| name.to_string())
        }
        _ if name.ends_with(&platform.ext("td")) && virt > 0 => {
            let texs = texture::dictionary(platform, data, virt as usize)?;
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
            let idx = files
                .iter()
                .map(|(m, _)| if m == ".opus" || m == ".wav" { Ok(0) } else { m.split('_').next().and_then(|n| n.parse().ok()).with_context(|| format!("{m}: not a stream file as convert names them (NNN_hash.opus or NNN_hash.wav)")) })
                .collect::<Result<Vec<usize>>>()?;
            // convert's hash for a stream changed once, so a folder converted again can hold an old and a new name for
            // one stream; in different folders (two installed mods) the later one wins
            let same = |a: usize, b: usize| idx[a] == idx[b] && files[a].1.parent() == files[b].1.parent();
            if let Some((a, b)) = (0..idx.len()).flat_map(|a| (a + 1..idx.len()).map(move |b| (a, b))).find(|&(a, b)| same(a, b)) {
                bail!("{name}: two files for stream {} ({}, {}); only one can be applied", idx[a], files[a].1.display(), files[b].1.display());
            }
            let edits = idx.into_iter().zip(files).map(|(i, (_, p))| Ok((i, read(p)?))).collect::<Result<Vec<_>>>()?;
            awc::import(data, &edits)
        }
        _ => bail!("{name}: {} is not a converted form of this entry", files.iter().map(|f| f.1.display().to_string()).collect::<Vec<_>>().join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_rbf_entry_is_written_again_from_its_xml() {
        // RBF0, no version word, the element A with no attributes and nothing in it
        let d = b"RBF0\x00\x00\x01\x00A\x00\x00\x00\x00\x00\x00\xFF\xFF";
        let p = std::env::temp_dir().join(format!("vicerpf-rbf-{}.xml", std::process::id()));
        std::fs::write(&p, "<rbf><A/></rbf>").unwrap();
        let files = vec![(".xml".to_string(), p.clone())];
        let r = entry(&[], &vicerpf_core::platform::XBOX_SERIES, d, "x.zmt", 0, &files);
        std::fs::write(&p, "<rbf><A n=\"int:1\"/></rbf>").unwrap();
        let e = entry(&[], &vicerpf_core::platform::XBOX_SERIES, d, "x.zmt", 0, &files).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(r.unwrap(), d);
        assert_eq!(e.len(), d.len() + 2 + 2 + 1 + 4, "an attribute: token, name length, name, 4 bytes");
    }

    #[test]
    fn two_xml_files_for_one_entry_are_refused() {
        let files = vec![(".xml".to_string(), PathBuf::from("a/x.xml")), (".xml".to_string(), PathBuf::from("b/x.xml"))];
        let err = format!("{:#}", entry(&[], &vicerpf_core::platform::XBOX_SERIES, b"PSIN", "x.pso", 0, &files).unwrap_err());
        assert!(err.contains("more than one .xml") && err.contains("a/x.xml") && err.contains("b/x.xml"), "{err}");
    }

    #[test]
    fn an_opus_and_a_wav_file_for_one_stream_are_refused() {
        let files = vec![("000_0427cff8.opus".to_string(), PathBuf::from("s/000_0427cff8.opus")), ("000_0427cff8.wav".to_string(), PathBuf::from("s/000_0427cff8.wav"))];
        let err = format!("{:#}", entry(&[], &vicerpf_core::platform::XBOX_SERIES, b"ADAT", "s.awc", 0, &files).unwrap_err());
        assert!(err.contains("two files for stream 0"), "{err}");
    }

    #[test]
    fn two_files_for_one_stream_are_refused() {
        let files = vec![("000_0427cff8.opus".to_string(), PathBuf::from("s/000_0427cff8.opus")), ("001_aa.opus".to_string(), PathBuf::from("s/001_aa.opus")), ("000_03bdb978.opus".to_string(), PathBuf::from("s/000_03bdb978.opus"))];
        let err = format!("{:#}", entry(&[], &vicerpf_core::platform::XBOX_SERIES, b"ADAT", "s.awc", 0, &files).unwrap_err());
        assert!(err.contains("two files for stream 0") && err.contains("000_0427cff8") && err.contains("000_03bdb978"), "{err}");
        // two mods' folders: not refused here (it goes on to read the files, which do not exist)
        let files = vec![("000_a.opus".to_string(), PathBuf::from("m1/s/000_a.opus")), ("000_a.opus".to_string(), PathBuf::from("m2/s/000_a.opus"))];
        let err = format!("{:#}", entry(&[], &vicerpf_core::platform::XBOX_SERIES, b"ADAT", "s.awc", 0, &files).unwrap_err());
        assert!(!err.contains("two files") && err.contains("m1"), "{err}");
    }
}
