//! The sound of an added car. The game looks a vehicle's sound up by the car's own name, and a name without settings gets
//! a default sound. So a car's package says which of the game's vehicles it sounds like (`FILE`), and an install makes one
//! small archive (`ARCHIVE`) with a copy of that vehicle's settings under the name of each added car. The game loads it
//! beside its own settings, as it does the story pack's (docs/FORMAT.md, audio settings). Nothing in audio.rpf changes.

use crate::{audiosettings, modpack, newcar, Ctx};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use vicerpf_core::hash::{joaat, name64};
use vicerpf_core::rpf::Archive;
use vicerpf_core::write;

/// The file in a car's folder that names the vehicle it sounds like: `{"like": "banshee"}`.
pub const FILE: &str = "sound.json";
/// The archive with the added cars' settings, in `modpack::SCRIPT`.
pub const ARCHIVE: &str = "vicerpf/addon/vicerpf_sounds.rpf";
/// The game's archive with the settings, and in it the archive and the file they are in.
const AUDIO: &str = "audio.rpf";
const STOCK: &str = "core.metadata.rpf";
const SETTINGS: &str = "config/game_common.dat581.rel";
/// The list of an archive's settings files, one `<part>:<file>:<type>` a line, and what it and the file are called here.
/// The game refuses a file whose name it has loaded already, so no other may have this one.
const LIST: &str = "config/chunklist.txt";
const LINE: &str = "VicerpfCars:vicerpf_cars:GameObjects\r\n";
const OURS: &str = "config/vicerpf_cars.dat581.rel";

/// What `FILE` holds for a car that sounds like `car`.
pub fn like(car: &str) -> serde_json::Value {
    serde_json::json!({ "like": car })
}

/// The car whose `FILE` the mod file `path` is (a path as in the game).
pub fn car_of(path: &str) -> Option<&str> {
    let (at, rest) = path.split_at_checked(newcar::METADATA.len())?;
    let (car, file) = rest.strip_prefix('/')?.split_once('/')?;
    (at.eq_ignore_ascii_case(newcar::METADATA) && file.eq_ignore_ascii_case(FILE)).then_some(car)
}

/// Takes the `FILE`s out of `cars`, the mod files that go into the car lists: each car and its file. Of two for one car the
/// last counts.
pub fn take(cars: &mut Vec<(Vec<String>, PathBuf)>) -> BTreeMap<String, PathBuf> {
    let (own, rest): (Vec<_>, Vec<_>) = std::mem::take(cars).into_iter().partition(|(p, _)| p.len() == 2 && p[1].eq_ignore_ascii_case(FILE));
    *cars = rest;
    own.into_iter().map(|(mut p, file)| (p.swap_remove(0).to_ascii_lowercase(), file)).collect()
}

/// The vehicle that `FILE` names.
pub fn read(file: &Path) -> Result<String> {
    let text = std::fs::read_to_string(file).with_context(|| format!("reading {}", file.display()))?;
    let name = || -> Result<String> {
        let v = serde_json::from_str(text.trim_start_matches('\u{FEFF}'))?;
        let like = audiosettings::members(&v, &["like"])?["like"].as_str().filter(|s| !s.is_empty());
        Ok(like.context("\"like\" is not the name of a car")?.to_string())
    };
    name().with_context(|| format!("{}: it has to be {}", file.display(), like("banshee")))
}

/// `ARCHIVE` with the settings of `cars` (`take`), and a warning for each car that gets none. None when no car gets any.
/// Only a wrong `FILE` is an error. When the game's own settings can't be used, as after an update of the game, the cars go
/// in without a sound.
pub fn archive(ctx: &Ctx, game: &Path, cars: &BTreeMap<String, PathBuf>, stored: bool) -> Result<(Option<Vec<u8>>, Vec<String>)> {
    let wanted = cars.iter().map(|(car, file)| Ok((car.clone(), read(file)?))).collect::<Result<Vec<_>>>()?;
    if wanted.is_empty() {
        return Ok((None, Vec::new()));
    }
    Ok(from_game(ctx, game, wanted, stored).unwrap_or_else(|e| {
        (None, vec![format!("the added cars get the game's default sound, because the game's own sound settings in {AUDIO}/{STOCK} can't be used: {e:#}")])
    }))
}

/// `archive` for the cars `wanted`, each with the vehicle it sounds like.
fn from_game(ctx: &Ctx, game: &Path, wanted: Vec<(String, String)>, stored: bool) -> Result<(Option<Vec<u8>>, Vec<String>)> {
    let mut left = Vec::new();
    let Some(stock) = stock(ctx, game)? else {
        left.push(format!("the game folder has no {AUDIO}/{STOCK} with {SETTINGS}, so the added cars get the game's default sound"));
        return Ok((None, left));
    };
    let e = stock.entries.iter().find(|e| ctx.names_entry(SETTINGS, e)).unwrap();
    let all = stock.read(&ctx.exe, e)?;
    let known: HashSet<u32> = audiosettings::read(&all)?.items.iter().map(|i| i.hash).collect();
    let mut new: Vec<(String, String)> = Vec::new();
    for (car, like) in wanted {
        if known.contains(&joaat(&car)) {
            left.push(format!("{car}: the game has a sound under this name already, so the car gets that one"));
        } else if !known.contains(&joaat(&like)) {
            left.push(format!("{car}: the game has no sound for {like}, so the car gets the game's default sound. Name one of the game's cars in its {FILE}"));
        } else {
            new.push((car, like));
        }
    }
    if new.is_empty() {
        return Ok((None, left));
    }
    let bytes = audiosettings::own_file(&all, &new)?;
    Ok((Some(small(ctx, &stock, vec![(LIST, LINE.as_bytes().to_vec()), (OURS, bytes)], stored)?), left))
}

/// The game's archive of audio settings, when the game folder has it.
fn stock(ctx: &Ctx, game: &Path) -> Result<Option<Archive>> {
    let audio = game.join(AUDIO);
    if !audio.is_file() {
        return Ok(None);
    }
    let a = Archive::open(&ctx.exe, &audio)?;
    let Some(e) = a.entries.iter().find(|e| ctx.names_entry(STOCK, e) && a.is_archive(e)) else { return Ok(None) };
    let inner = a.nested(&ctx.exe, e, &ctx.name(e))?;
    Ok(inner.entries.iter().any(|e| ctx.names_entry(SETTINGS, e)).then_some(inner))
}

/// An archive of the same form as `like` with only `files`.
fn small(ctx: &Ctx, like: &Archive, files: Vec<(&str, Vec<u8>)>, stored: bool) -> Result<Vec<u8>> {
    let ours: HashSet<u64> = files.iter().map(|f| name64(f.0)).collect();
    let edits = write::Edits { delete: like.entries.iter().filter(|e| !ours.contains(&e.name)).map(|e| (e.name, e.ty)).collect(), ..Default::default() };
    let changes = files.into_iter().map(|(n, bytes)| write::Change { virt: None, name: name64(n), hash32: Some(joaat(n)), ty: None, bytes, raw: stored }).collect();
    let mut out = Vec::new();
    write::rebuild_edits(&ctx.exe, like, changes, &edits, &mut out)?;
    // the game has the one it was made from open too, so it gets an id of its own. The signature does not cover it
    out[0x10..0x18].copy_from_slice(&name64(ARCHIVE).to_le_bytes());
    Ok(out)
}

/// `set`, a change set whose item ends after the byte `at`, with an item after it that loads `ARCHIVE`. None when no item
/// ends there.
pub fn item(set: &[u8], at: usize) -> Option<Vec<u8>> {
    const END: &[u8] = b"</Item>";
    let end = at + set[at..].windows(END.len()).position(|w| w == END)? + END.len();
    let new = format!("\r\n    <Item>\r\n      <filename>$(target)/{ARCHIVE}</filename>\r\n      <fileType>AUDIO_RPF_FILE</fileType>\r\n      <flags>Persistent</flags>\r\n      <contents>CONTENTS_AUDIO_METADATA</contents>\r\n    </Item>");
    Some([&set[..end], new.as_bytes(), &set[end..]].concat())
}

/// The entry of `modpack::SCRIPT` that holds `bytes`, an archive made by `archive`.
pub fn entry(ctx: &Ctx, bytes: Vec<u8>) -> (String, write::Change) {
    let (name, ty, hash32) = write::naming(&ctx.exe, ARCHIVE);
    (format!("{}/{ARCHIVE}", modpack::SCRIPT), write::Change { virt: None, name, hash32, ty: ty.or(Some(0)), bytes, raw: true })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::modpack::tests::archive as an_archive;
    use vicerpf_core::rpf::{COL_LOC, COL_NAME};

    /// A game's audio.rpf with the settings of `a_car` and `a_van`.
    pub(crate) fn audio(ctx: &Ctx, game: &Path) {
        let mut d = audiosettings::tests::cars();
        // (the part after the groups is empty in the game's file)
        d[audiosettings::tests::after_groups(&audiosettings::tests::cars())] = 0;
        audio_with(ctx, game, d);
    }

    /// Makes a game's audio.rpf that can't be used, each time in another way, and what an install says of it.
    pub(crate) const UNUSABLE: [(fn(&Ctx, &Path), &str); 3] = [
        (|ctx, game| audio_with(ctx, game, audiosettings::tests::cars()), "the part after the groups is not empty"),
        (|ctx, game| audio_with(ctx, game, [&999u32.to_le_bytes()[..], &audiosettings::tests::cars()[4..]].concat()), "audio settings of type 999 are not known"),
        (|_, game| std::fs::write(game.join(AUDIO), b"no archive").unwrap(), "audio.rpf"),
    ];

    /// A game's audio.rpf with the settings file `d`.
    fn audio_with(ctx: &Ctx, game: &Path, d: Vec<u8>) {
        let (cols, inner) = ([(COL_LOC, 24), (COL_NAME, 8)], game.with_file_name("core.rpf"));
        an_archive(ctx, &inner, &cols, vec![(SETTINGS, None, d), (LIST, None, b"Core:game_common:GameObjects\r\n".to_vec()), ("config/other.dat", None, b"o".to_vec())]);
        an_archive(ctx, &game.join(AUDIO), &cols, vec![("core.metadata", Some(0), std::fs::read(&inner).unwrap()), ("other.txt", None, b"o".to_vec())]);
        std::fs::remove_file(inner).unwrap();
    }

    /// The names (joaat) of the cars that have a sound in `a`, which is `ARCHIVE`.
    pub(crate) fn names(ctx: &Ctx, a: &Archive) -> Vec<u32> {
        let of = |n: &str| a.read(&ctx.exe, a.entries.iter().find(|e| e.name == name64(n)).unwrap()).unwrap();
        assert_eq!((a.entries.len(), of(LIST)), (2, LINE.as_bytes().to_vec()));
        let d = of(OURS);
        let mut all: Vec<u32> = audiosettings::read(&d).unwrap().items.iter().map(|i| i.hash).collect();
        all.sort();
        all
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vicerpf-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("game")).unwrap();
        dir
    }

    #[test]
    fn the_file_that_names_a_sound_is_read() {
        let dir = folder("carsound-file");
        let file = dir.join(FILE);
        let said = |text: &str| {
            std::fs::write(&file, text).unwrap();
            read(&file).map_err(|e| format!("{e:#}"))
        };
        assert_eq!(said(&like("banshee").to_string()), Ok("banshee".into()));
        assert_eq!(said("\u{FEFF}{ \"like\": \"Banshee\" }\r\n"), Ok("Banshee".into()));
        for bad in ["", "{", "{}", "[]", "\"banshee\"", "{\"like\": \"\"}", "{\"like\": 5}", "{\"like\": \"a\", \"volume\": 1}"] {
            let e = said(bad).unwrap_err();
            assert!(e.contains("sound.json: it has to be {\"like\":\"banshee\"}"), "{bad}: {e}");
        }
        std::fs::remove_dir_all(dir).unwrap();

        let at = |rest: &str| format!("{}{rest}", newcar::METADATA);
        assert_eq!(car_of(&at("/vrone/sound.json")), Some("vrone"));
        assert_eq!(car_of(&at("/VROne/Sound.JSON").to_uppercase()), Some("VRONE"));
        for other in [at("/sound.json"), at("/vrone/more/sound.json"), at("/vrone/vehicleinfo.zmt"), at("x/vrone/sound.json"), "a.rpf/vrone/sound.json".into(), "\u{e9}".repeat(60)] {
            assert_eq!(car_of(&other), None, "{other}");
        }
        let f = |p: &[&str], file: &str| (p.iter().map(|p| p.to_string()).collect::<Vec<_>>(), PathBuf::from(file));
        let mut cars = vec![f(&["VrOne", "sound.json"], "1"), f(&["vrone", "vehicleinfo.zmt"], "2"), f(&["vrone", "SOUND.json"], "3"), f(&["sound.json"], "4")];
        assert_eq!(take(&mut cars), BTreeMap::from([("vrone".to_string(), PathBuf::from("3"))]));
        assert_eq!(cars.iter().map(|c| c.1.to_str().unwrap()).collect::<Vec<_>>(), ["2", "4"]);
    }

    /// The archive has the settings of every added car and nothing of the game's, and a car that gets none is named.
    #[test]
    fn the_added_cars_sounds_are_an_archive_of_their_own() {
        let dir = folder("carsound-archive");
        let (ctx, game) = (crate::mods::tests::car_game(&dir).0, dir.join("game"));
        let cars = |list: &[(&str, &str)]| -> BTreeMap<String, PathBuf> {
            list.iter().map(|(car, sound)| {
                let file = dir.join(format!("{car}.json"));
                std::fs::write(&file, like(sound).to_string()).unwrap();
                (car.to_string(), file)
            }).collect()
        };
        let none = archive(&ctx, &game, &cars(&[("vrone", "a_car")]), false).unwrap();
        assert!(none.0.is_none() && none.1.len() == 1 && none.1[0].contains("the game folder has no audio.rpf/core.metadata.rpf"), "{:?}", none.1);
        audio(&ctx, &game);
        let before = std::fs::read(game.join(AUDIO)).unwrap();
        assert_eq!(archive(&ctx, &game, &BTreeMap::new(), false).unwrap(), (None, vec![]));
        for stored in [false, true] {
            let (bytes, left) = archive(&ctx, &game, &cars(&[("vrone", "a_car"), ("vrtwo", "A_Van"), ("a_van", "a_car"), ("vrthree", "nothing")]), stored).unwrap();
            assert_eq!(left.len(), 2, "{left:?}");
            assert!(left[0].starts_with("a_van: the game has a sound under this name already") && left[1].starts_with("vrthree: the game has no sound for nothing"), "{left:?}");
            let at = dir.join("made.rpf");
            let bytes = bytes.unwrap();
            // its id is its own
            assert_eq!(bytes[0x10..0x18], name64(ARCHIVE).to_le_bytes());
            assert!(!before.windows(8).any(|w| *w == bytes[0x10..0x18]));
            std::fs::write(&at, bytes).unwrap();
            let a = Archive::open(&ctx.exe, &at).unwrap();
            let mut want = [joaat("vrone"), joaat("vrtwo")];
            want.sort();
            assert_eq!(names(&ctx, &a), want);
        }
        let (bytes, left) = archive(&ctx, &game, &cars(&[("vrthree", "nothing")]), false).unwrap();
        assert!(bytes.is_none() && left.len() == 1);
        assert!(std::fs::read(game.join(AUDIO)).unwrap() == before);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_change_set_gets_an_item_after_the_car_lists() {
        let set = "<a>\r\n  <Item>\r\n    <filename>lists</filename>\r\n  </Item>\r\n  <Item>next</Item>\r\n</a>";
        let new = String::from_utf8(item(set.as_bytes(), set.find("lists").unwrap()).unwrap()).unwrap();
        let (start, rest) = new.split_at(set.find("</Item>").unwrap() + 7);
        assert!(set.starts_with(start) && rest.ends_with(&set[start.len()..]), "{new}");
        let doc = roxmltree::Document::parse(&new).unwrap();
        let items: Vec<_> = doc.root_element().children().filter(|n| n.is_element()).collect();
        let text = |n: &str| items[1].children().find(|c| c.has_tag_name(n)).and_then(|c| c.text()).unwrap();
        assert_eq!((items.len(), text("filename"), text("fileType"), text("flags"), text("contents")), (3, "$(target)/vicerpf/addon/vicerpf_sounds.rpf", "AUDIO_RPF_FILE", "Persistent", "CONTENTS_AUDIO_METADATA"));
        assert_eq!(item(set.as_bytes(), set.find("next").unwrap() + 11), None);
    }
}
