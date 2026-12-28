//! The system's fonts for Chinese, Japanese and Korean, behind egui's own, which have none of these characters. The same
//! Han character is drawn differently in each of the four scripts, so the font of the language chosen comes first.

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Script {
    Simplified,
    Traditional,
    Japanese,
    Korean,
}

use Script::*;

const NOTO: [&str; 3] = [
    "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
    "/usr/share/fonts/google-noto-cjk/NotoSansCJK-Regular.ttc",
];

impl Script {
    /// Where its font can be, the best first: the file and the face in it.
    fn places(self) -> Vec<(String, u32)> {
        let (windows, mac, noto): (&[&str], &[&str], u32) = match self {
            Simplified => (&["msyh.ttc", "simsun.ttc"], &["/System/Library/Fonts/PingFang.ttc", "/System/Library/Fonts/STHeiti Medium.ttc"], 2),
            Traditional => (&["msjh.ttc"], &[], 3),
            Japanese => (&["YuGothM.ttc", "meiryo.ttc", "msgothic.ttc"], &["/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc"], 0),
            Korean => (&["malgun.ttf", "gulim.ttc"], &["/System/Library/Fonts/AppleSDGothicNeo.ttc"], 1),
        };
        let dir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
        let windows = windows.iter().map(|f| (format!("{dir}\\Fonts\\{f}"), 0));
        windows.chain(mac.iter().map(|f| (f.to_string(), 0))).chain(NOTO.iter().map(|f| (f.to_string(), noto))).collect()
    }

    /// The first of its fonts that is on this PC. Each file is read once and stays in memory until the app ends.
    fn font(self) -> Option<FontData> {
        static READ: OnceLock<Mutex<HashMap<String, &'static [u8]>>> = OnceLock::new();
        let mut read = READ.get_or_init(Default::default).lock().unwrap();
        self.places().into_iter().find_map(|(path, index)| {
            let bytes = match read.get(&path) {
                Some(b) => *b,
                None => {
                    let b: &'static [u8] = std::fs::read(&path).ok()?.leak();
                    read.insert(path, b);
                    b
                }
            };
            Some(FontData { index, ..FontData::from_static(bytes) })
        })
    }
}

/// The scripts a language needs, its own first. Simplified Chinese and Korean are always there: between them they have what
/// the language menu's names and most file names need, and each font takes 10 to 20 MB.
fn scripts(lang: &str) -> Vec<Script> {
    let own = match lang {
        "ja" => Some(Japanese),
        "zh-TW" => Some(Traditional),
        "ko" => Some(Korean),
        _ => None,
    };
    let mut all: Vec<Script> = own.into_iter().collect();
    all.extend([Simplified, Korean].into_iter().filter(|s| Some(*s) != own));
    all
}

fn definitions(lang: &str) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    for s in scripts(lang) {
        let Some(data) = s.font() else { continue };
        let name = format!("{s:?}");
        fonts.font_data.insert(name.clone(), Arc::new(data));
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            fonts.families.entry(family).or_default().push(name.clone());
        }
    }
    fonts
}

/// Sets the fonts for the window's language. They count from the next frame on.
pub fn set(ctx: &egui::Context, lang: &str) {
    ctx.set_fonts(definitions(lang));
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{FontId, RawInput};

    /// A language's code, its own name and every character of its texts.
    fn languages() -> Vec<(String, String, String)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lang");
        let mut all = Vec::new();
        for f in std::fs::read_dir(dir).unwrap() {
            let p = f.unwrap().path();
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
            let texts = v.as_object().unwrap().values().find_map(|t| t.as_object()).unwrap();
            let used = texts.values().map(|t| t.as_str().unwrap()).collect::<String>();
            all.push((p.file_stem().unwrap().to_str().unwrap().to_string(), v["name"].as_str().unwrap().to_string(), used));
        }
        assert!(all.len() >= 12, "{} languages", all.len());
        all
    }

    /// The characters no font of the window has, with `lang` chosen.
    fn missing(lang: &str, text: &str) -> String {
        let ctx = egui::Context::default();
        set(&ctx, lang);
        let _ = ctx.run_ui(RawInput::default(), |_| {});
        let mut none: Vec<char> = text.chars().filter(|c| !c.is_control()).collect();
        none.sort_unstable();
        none.dedup();
        ctx.fonts_mut(|f| none.retain(|c| !f.has_glyph(&FontId::proportional(14.0), *c)));
        none.into_iter().collect()
    }

    #[test]
    fn every_language_has_all_its_characters() {
        let gone = |lang: &str| scripts(lang).into_iter().filter(|s| s.font().is_none()).collect::<Vec<_>>();
        let all = languages();
        let names: String = all.iter().map(|l| l.1.as_str()).collect();
        for (code, _, used) in &all {
            // a PC without the fonts, like a build server, can only show the others
            if !gone(code).is_empty() {
                println!("{code} not checked: no font here for {:?}", gone(code));
                continue;
            }
            assert_eq!(missing(code, used), "", "{code}: its texts");
            assert_eq!(missing(code, &names), "", "{code}: the names in the language menu");
        }
        // the check can fail: no font here has a private character
        assert_eq!(missing("en", "a\u{f0f0f}"), "\u{f0f0f}");
    }

    #[test]
    fn a_languages_own_font_comes_first() {
        assert_eq!(scripts("ja"), [Japanese, Simplified, Korean]);
        assert_eq!(scripts("zh-TW"), [Traditional, Simplified, Korean]);
        assert_eq!(scripts("ko"), [Korean, Simplified]);
        for l in ["en", "de", "zh-CN", "a language of the user's own"] {
            assert_eq!(scripts(l), [Simplified, Korean], "{l}");
        }
        // and in the same order in both families, after egui's own
        let own = FontDefinitions::default();
        for l in ["en", "ja", "ko", "zh-CN", "zh-TW"] {
            let here: Vec<String> = scripts(l).into_iter().filter(|s| s.font().is_some()).map(|s| format!("{s:?}")).collect();
            let d = definitions(l);
            for (family, before) in &own.families {
                assert_eq!(d.families[family][..before.len()], before[..], "{l}");
                assert_eq!(d.families[family][before.len()..], here[..], "{l}");
            }
        }
    }

    /// In a collection the face for the script is taken, not the first one, and on Windows the fonts are where Windows has them.
    #[test]
    fn a_shared_file_gives_each_script_its_face() {
        let face = |s: Script| s.places().into_iter().filter(|p| p.0.contains("Noto")).map(|p| p.1).collect::<Vec<_>>();
        assert_eq!([Japanese, Korean, Simplified, Traditional].map(face), [[0; 3], [1; 3], [2; 3], [3; 3]]);
        if cfg!(windows) {
            for s in [Simplified, Traditional, Japanese, Korean] {
                assert!(s.places()[0].0.to_lowercase().contains("\\fonts\\"), "{:?}", s.places()[0]);
            }
        }
    }
}
