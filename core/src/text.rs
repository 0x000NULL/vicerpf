//! Text files a modder saved.

use anyhow::{bail, Result};
use std::path::Path;

/// A text file a modder saved, as UTF-8: a leading byte order mark (Notepad and PowerShell write one) is
/// skipped; UTF-16 and other encodings are refused with what to do.
pub fn utf8(b: &[u8], p: &Path) -> Result<String> {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    // UTF-16 has a NUL beside every ASCII character, and text has none
    let utf16 = b.starts_with(b"\xFF\xFE") || b.starts_with(b"\xFE\xFF") || b.contains(&0);
    match std::str::from_utf8(b) {
        Ok(s) if !utf16 => Ok(s.to_string()),
        _ => bail!("{} is {}: save it as UTF-8", p.display(), if utf16 { "UTF-16 (Unicode)" } else { "not UTF-8 (another encoding)" }),
    }
}
