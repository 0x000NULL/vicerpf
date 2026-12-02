//! The other direction of `convert`: files as `convert` writes them, edited, back into the entry they
//! came from. The original entry is the template, so what a converted form leaves out (layout,
//! padding, values not shown) stays as it was, and an unedited file gives the entry's own bytes.
//!
//! - `<entry>.json` (text table): texts by label, `texttable::apply`.
//! - `<entry>/<texture>.png` (texture dictionary): the texture's pixels, every mip level made from
//!   the image and encoded in the texture's own format and tiling, `texture::replace`. The image must
//!   have the texture's size.

use crate::{texttable, texture};
use anyhow::{bail, ensure, Context, Result};
use std::path::PathBuf;

/// The extensions of the converted forms that stand for a whole entry (`<entry>.<ext>`).
pub const WHOLE: &[&str] = &["json"];

/// `data` (the entry `name`, `virt` bytes of virtual block) rebuilt from `files`: (the file's path
/// under the entry's folder, or `.<ext>` for `<entry>.<ext>`, and where it is).
pub fn entry(data: &[u8], name: &str, virt: u64, files: &[(String, PathBuf)]) -> Result<Vec<u8>> {
    let read = |p: &PathBuf| std::fs::read(p).with_context(|| format!("reading {}", p.display()));
    match files {
        [(m, p)] if m == ".json" && texttable::is_table(data) => texttable::apply(data, &texttable::from_json(&read(p)?)?),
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
        _ => bail!("{name}: {} is not a converted form of this entry", files.iter().map(|f| f.1.display().to_string()).collect::<Vec<_>>().join(", ")),
    }
}
