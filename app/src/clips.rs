//! The Animations tab: every animation clip of the game by category, and the one that was clicked, played (clip.rs). The categories are the
//! parts of a clip's own name (gameplay@locomotion@male_generic@…). A name without parts goes by its folder. A .glb file of the user's own
//! can be opened there too (file.rs).

use crate::backend::Backend;
use crate::clip::ClipView;
use crate::file::FileView;
use crate::search::Goto;
use crate::Texts;
use eframe::egui;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

/// With a filter that leaves at most this many, every category is open.
const ALL_OPEN: usize = 200;

/// A category: those in it by name, the clips right in it (what is left of the name, and which of the list it is), and how many it has in
/// all.
#[derive(Default)]
struct Category {
    kids: BTreeMap<String, Category>,
    own: Vec<(String, usize)>,
    n: usize,
}

/// A line of the list.
#[derive(Debug, PartialEq)]
struct Line {
    depth: usize,
    label: String,
    what: What,
}

#[derive(Debug, PartialEq)]
enum What {
    /// a category by its whole name: how many clips it has, and whether it is open
    Category(String, usize, bool),
    /// a clip of the list
    Clip(usize),
}

pub struct ClipsView {
    rx: Option<Receiver<Result<Vec<String>, String>>>,
    /// every clip's path, once read
    clips: Option<Result<Vec<String>, String>>,
    filter: String,
    /// the lines as they are drawn (None: to be made again), and how many clips the filter leaves
    lines: Option<Vec<Line>>,
    hits: usize,
    /// the categories that were clicked: open when they would be closed, and the other way round
    clicked: HashSet<String>,
    /// the clip that is played
    path: Option<String>,
    view: ClipView,
    /// the .glb file that is shown in place of a clip
    file: Option<FileView>,
    pick_glb: Box<dyn FnMut() -> Option<PathBuf>>,
}

impl Default for ClipsView {
    fn default() -> Self {
        ClipsView { rx: None, clips: None, filter: String::new(), lines: None, hits: 0, clicked: HashSet::new(), path: None, view: ClipView::default(), file: None, pick_glb: Box::new(|| rfd::FileDialog::new().add_filter("glTF", &["glb"]).pick_file()) }
    }
}

/// The paths of an /api/clips reply: `[["/folder", ["name.zcd", ..]], ..]`.
fn paths(v: &Value) -> Vec<String> {
    v.as_array().into_iter().flatten().flat_map(|f| crate::browse::strings(&f[1]).into_iter().map(|n| format!("{}/{n}", f[0].as_str().unwrap_or("")))).collect()
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The categories a clip is in, and last what it is called there.
fn parts(path: &str) -> Vec<&str> {
    let name = name(path);
    let stem = name.rsplit_once('.').map_or(name, |n| n.0);
    if stem.contains('@') {
        return stem.split('@').collect();
    }
    let folders = path.strip_suffix(name).unwrap_or("").split('/').filter(|p| !p.is_empty());
    folders.chain([stem]).collect()
}

fn by_category(clips: &[String], hits: &[usize]) -> Category {
    let mut top = Category::default();
    for &i in hits {
        let mut parts = parts(&clips[i]);
        let last = parts.pop().unwrap_or_default();
        let mut at = &mut top;
        at.n += 1;
        for p in parts {
            at = at.kids.entry(p.to_string()).or_default();
            at.n += 1;
        }
        at.own.push((last.to_string(), i));
    }
    top
}

/// The lines of category `c`, whose own whole name is `key`.
fn lines(c: &Category, key: &str, depth: usize, all: bool, clicked: &HashSet<String>, out: &mut Vec<Line>) {
    for (label, mut kid) in &c.kids {
        let mut label = label.clone();
        // a category with only one in it is shown as one line
        while kid.own.is_empty() && kid.kids.len() == 1 {
            let Some((k, only)) = kid.kids.first_key_value() else { break };
            label = format!("{label}@{k}");
            kid = only;
        }
        if let (1, Some((last, i))) = (kid.n, kid.own.first()) {
            out.push(Line { depth, label: format!("{label}@{last}"), what: What::Clip(*i) });
            continue;
        }
        let key = format!("{key}@{label}");
        let open = all != clicked.contains(&key);
        out.push(Line { depth, label, what: What::Category(key.clone(), kid.n, open) });
        if open {
            lines(kid, &key, depth + 1, all, clicked, out);
        }
    }
    let mut own: Vec<_> = c.own.iter().collect();
    own.sort();
    out.extend(own.into_iter().map(|(label, i)| Line { depth, label: label.clone(), what: What::Clip(*i) }));
}

impl ClipsView {
    pub fn ui(&mut self, ui: &mut egui::Ui, b: &Backend, t: &Texts, goto: &mut Option<Goto>) {
        if self.clips.is_none() && self.rx.is_none() {
            match b.api() {
                Ok(api) => {
                    let (tx, rx) = channel();
                    let ctx = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let _ = tx.send(api.json("/api/clips").map(|v| paths(&v)));
                        ctx.request_repaint();
                    });
                    self.rx = Some(rx);
                }
                Err(e) => self.clips = Some(Err(e)),
            }
        }
        if let Some(r) = self.rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
            (self.clips, self.rx) = (Some(r), None);
        }
        egui::Panel::left("clips").resizable(true).default_size(420.0).show(ui, |ui| {
            if ui.button(t.t("Open a .glb file…")).on_hover_text(t.t("A file of your own, with its animations. You can also drop it here.")).clicked() {
                if let Some(p) = (self.pick_glb)() {
                    self.file = Some(FileView::new(ui.ctx(), p));
                }
            }
            self.list(ui, t)
        });
        // (a .zip does not come here: it is a mod)
        if let Some(p) = ui.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).find(|p| p.is_file())) {
            self.file = Some(FileView::new(ui.ctx(), p));
        }
        egui::CentralPanel::default().show(ui, |ui| {
            if let Some(f) = &mut self.file {
                f.ui(ui, t);
                return;
            }
            let Some(p) = &self.path else {
                ui.label(t.t("Click an animation on the left to see it."));
                return;
            };
            ui.heading(name(p));
            // it can be extracted and replaced there
            if ui.link(p.as_str()).clicked() {
                *goto = Some(p.clone().into());
            }
            self.view.ui(ui, b, t, p, None);
        });
    }

    fn list(&mut self, ui: &mut egui::Ui, t: &Texts) {
        if ui.add(egui::TextEdit::singleline(&mut self.filter).id_salt("clips-filter").hint_text(t.t("Filter by words of the name (walk female)…")).desired_width(f32::INFINITY)).accessible_name(t.t("Filter by words of the name (walk female)…")).changed() {
            self.lines = None;
            self.clicked.clear();
        }
        let clips = match &self.clips {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t.t("Reading the list…"));
                });
                return;
            }
            Some(Err(e)) => {
                ui.colored_label(egui::Color32::LIGHT_RED, e.as_str());
                if ui.button(t.t("Try again")).clicked() {
                    self.clips = None;
                }
                return;
            }
            Some(Ok(c)) => c,
        };
        let words: Vec<String> = self.filter.split_whitespace().map(str::to_lowercase).collect();
        if self.lines.is_none() {
            let hits: Vec<usize> = (0..clips.len())
                .filter(|&i| {
                    let name = name(&clips[i]).to_lowercase();
                    words.iter().all(|w| name.contains(w))
                })
                .collect();
            self.hits = hits.len();
            let mut l = Vec::new();
            lines(&by_category(clips, &hits), "", 0, !words.is_empty() && hits.len() <= ALL_OPEN, &self.clicked, &mut l);
            self.lines = Some(l);
        }
        let all = clips.len().to_string();
        ui.label(if clips.is_empty() {
            t.t("This game folder has no animations.").to_string()
        } else if words.is_empty() {
            t.t("{m} animations").replace("{m}", &all)
        } else {
            t.t("{n} of {m} animations").replace("{n}", &self.hits.to_string()).replace("{m}", &all)
        });
        let l = self.lines.as_deref().unwrap_or_default();
        let mut click = None;
        let h = ui.spacing().interact_size.y;
        egui::ScrollArea::both().auto_shrink(false).show_rows(ui, h, l.len(), |ui, rows| {
            for line in &l[rows] {
                ui.horizontal(|ui| {
                    ui.add_space(14.0 * line.depth as f32);
                    let r = match &line.what {
                        What::Category(_, n, open) => ui.selectable_label(false, format!("{} {}  ({n})", if *open { "−" } else { "+" }, line.label)),
                        What::Clip(i) => ui.selectable_label(self.file.is_none() && self.path.as_ref() == Some(&clips[*i]), line.label.as_str()).on_hover_text(clips[*i].trim_start_matches('/')),
                    };
                    if r.clicked() {
                        click = Some(&line.what);
                    }
                });
            }
        });
        match click {
            Some(What::Clip(i)) => (self.path, self.file) = (Some(clips[*i].clone()), None),
            Some(What::Category(key, ..)) => {
                if !self.clicked.remove(key) {
                    self.clicked.insert(key.clone());
                }
                self.lines = None;
            }
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::tests::server;
    use crate::clip::tests::{plays, Page};
    use crate::scene::tests as made;

    #[test]
    fn clips_are_in_categories_by_their_names() {
        let v = serde_json::json!([["/x/anim", ["walk@man@b.zcd", "walk@man@a.zcd", "walk@dog@fast@run.zcd", "idle@one.zcd"]], ["/y", ["plain.zcd"]]]);
        let clips = paths(&v);
        assert_eq!((clips.len(), clips[0].as_str(), clips[4].as_str()), (5, "/x/anim/walk@man@b.zcd", "/y/plain.zcd"));
        let show = |clicked: &[&str], all| {
            let mut l = Vec::new();
            lines(&by_category(&clips, &[0, 1, 2, 3, 4]), "", 0, all, &clicked.iter().map(|c| c.to_string()).collect(), &mut l);
            l.iter()
                .map(|l| match &l.what {
                    What::Category(_, n, open) => format!("{}{}{} {n}", " ".repeat(l.depth), if *open { "-" } else { "+" }, l.label),
                    What::Clip(i) => format!("{}{} #{i}", " ".repeat(l.depth), l.label),
                })
                .collect::<Vec<_>>()
        };
        // a category of one clip is that clip, also where it is deep
        assert_eq!(show(&[], false), ["idle@one #3", "+walk 3", "y@plain #4"]);
        assert_eq!(show(&["@walk"], false), ["idle@one #3", "-walk 3", " dog@fast@run #2", " +man 2", "y@plain #4"]);
        assert_eq!(show(&["@walk@man"], true), ["idle@one #3", "-walk 3", " dog@fast@run #2", " +man 2", "y@plain #4"]);
        assert_eq!(show(&[], true)[3..6], [" -man 2", "  a #1", "  b #0"]);
    }

    /// The list is filtered by words, and the clip that is clicked is played.
    #[test]
    fn a_clicked_clip_is_played() {
        let info = r#"{"clip":{"ped":"man","animals":[],"unknown":[]}}"#;
        let (b, all) = server(&[("/api/clips", 200, r#"[["/x",["walk@man@b.zcd","walk@man@a.zcd","run@man.zcd"]]]"#), ("/api/info?p=/x/walk%40man%40a.zcd", 200, info)]);
        plays(&all, "/x/walk%40man%40a.zcd", "");
        let mut p = Page::new((ClipsView::default(), b, None), |(v, b, goto), ui| v.ui(ui, b, &Texts::default(), goto));
        p.until("3 animations", |_, now| now.iter().any(|t| t.0 == "3 animations"));
        p.click("Filter by words of the name (walk female)…");
        let now = p.frame(vec![egui::Event::Text("MAN wal".into())]);
        assert!(!now.iter().any(|t| t.0 == "3 animations"));
        let now = p.frame(vec![]);
        // (so few are all open)
        for text in ["2 of 3 animations", "− walk@man  (2)", "a", "b"] {
            assert!(now.iter().any(|t| t.0 == text), "{text}: {now:?}");
        }
        p.click("a");
        p.until("the clip", |_, now| now.iter().any(|t| t.0 == "walk@man@a.zcd") && now.iter().any(|t| t.0 == "Pause"));
        p.click("/x/walk@man@a.zcd");
        assert!(p.v.2.is_some());
        p.click("− walk@man  (2)");
        let now = p.frame(vec![]);
        assert!(now.iter().any(|t| t.0 == "+ walk@man  (2)") && !now.iter().any(|t| t.0 == "b"), "{now:?}");
    }

    /// A file of the user's own is picked or dropped, plays, and makes room for a clip that is clicked.
    #[test]
    fn a_file_of_one_s_own_is_played() {
        let info = r#"{"clip":{"ped":"man","animals":[],"unknown":[]}}"#;
        let (b, all) = server(&[("/api/clips", 200, r#"[["/x",["idle@one.zcd"]]]"#), ("/api/info?p=/x/idle%40one.zcd", 200, info)]);
        plays(&all, "/x/idle%40one.zcd", "");
        let dir = std::env::temp_dir().join(format!("vicerpf-app-glb-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |name: &str, b: &[u8]| {
            std::fs::write(dir.join(name), b).unwrap();
            dir.join(name)
        };
        let face = file("face.glb", &made::talking("LINEAR"));
        let mut p = Page::new((ClipsView::default(), b, None), |(v, b, goto), ui| v.ui(ui, b, &Texts::default(), goto));
        let has = |now: &[(String, egui::Rect)], text: &str| now.iter().any(|t| t.0 == text);

        // nothing picked: nothing changes
        p.v.0.pick_glb = Box::new(|| None);
        p.click("Open a .glb file…");
        assert!(has(&p.frame(vec![]), "Click an animation on the left to see it."));
        let picked = face.clone();
        p.v.0.pick_glb = Box::new(move || Some(picked.clone()));
        p.click("Open a .glb file…");
        let now = p.until("the file", |_, now| has(now, "Pause"));
        assert!(has(&now, "face.glb") && has(&now, "talk") && now.iter().any(|t| t.0.ends_with(" / 2.00 s")), "{now:?}");
        p.click("talk");
        p.click("turn");
        p.click("Pause");
        // saved again with one more animation before the others, it is read again from where it is and stays at its moment
        p.v.0.file.as_mut().unwrap().play.now = 1.25;
        file("face.glb", &made::faces("LINEAR", |j| {
            let talk = j["animations"][0].clone();
            j["animations"].as_array_mut().unwrap().insert(0, talk);
            j["animations"][0]["name"] = "blink".into();
        }));
        p.click("Read again");
        p.until("the file with one more", |v, _| v.0.file.as_ref().unwrap().play.take == 2);
        let now = p.frame(vec![]);
        assert!(has(&now, "turn") && has(&now, "Play") && has(&now, "1.25 / 2.00 s"), "{now:?}");
        // and saved again without an animation
        file("face.glb", &made::faces("LINEAR", |j| j["animations"] = serde_json::json!([])));
        p.click("Read again");
        let now = p.until("the file again", |_, now| has(now, "This file has no animation."));
        assert!(!has(&now, "Play") && !has(&now, "Pause"), "{now:?}");

        p.click("idle@one");
        let now = p.until("the clip", |_, now| has(now, "idle@one.zcd") && has(now, "Pause"));
        assert!(!has(&now, "face.glb"));

        // one that is no .glb, one whose indices are of a type that the reader gives up on, and one that was mended
        for (name, bytes, why) in [
            ("face.gltf", b"{}".to_vec(), "This is not a .glb file. In Blender, export as glTF 2.0 and pick the format glTF Binary (.glb)."),
            ("bad.glb", b"glTF".to_vec(), "It could not be read: "),
            ("short.glb", made::faces("LINEAR", |j| j["meshes"][0]["primitives"][0]["indices"] = 5.into()), "It could not be read: the file is damaged"),
        ] {
            p.drop = Some(file(name, &bytes));
            p.until(name, |_, now| has(now, name) && now.iter().any(|t| t.0.starts_with(why)));
        }
        // (and a chain of many nodes, as a rope can have)
        file("short.glb", &made::faces("LINEAR", |j| {
            let nodes = j["nodes"].as_array_mut().unwrap();
            nodes.extend((4..=8000).map(|i| serde_json::json!({ "children": [i] })).chain([serde_json::json!({})]));
            j["scenes"][0]["nodes"] = serde_json::json!([0, 1, 2, 3]);
        }));
        p.click("Try again");
        p.until("the mended one", |_, now| has(now, "Pause"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What went wrong is there with a way to ask again.
    #[test]
    fn a_list_that_did_not_come_is_asked_again() {
        let (b, all) = server(&[("/api/clips", 500, "the index is broken")]);
        let mut p = Page::new((ClipsView::default(), b, None), |(v, b, goto), ui| v.ui(ui, b, &Texts::default(), goto));
        p.until("why", |_, now| now.iter().any(|t| t.0 == "the index is broken"));
        all.lock().unwrap().insert("/api/clips".into(), (200, b"[]".to_vec()));
        p.click("Try again");
        p.until("none", |_, now| now.iter().any(|t| t.0 == "This game folder has no animations."));
    }
}
