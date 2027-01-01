//! The Animations tab: every animation clip of the game by category, and the one that was clicked, played (clip.rs). The categories are the
//! parts of a clip's own name (gameplay@locomotion@male_generic@…). A name without parts goes by its folder.

use crate::backend::Backend;
use crate::clip::ClipView;
use crate::search::Goto;
use crate::Texts;
use eframe::egui;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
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

#[derive(Default)]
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
        egui::Panel::left("clips").resizable(true).default_size(420.0).show(ui, |ui| self.list(ui, t));
        egui::CentralPanel::default().show(ui, |ui| {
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
                        What::Clip(i) => ui.selectable_label(self.path.as_ref() == Some(&clips[*i]), line.label.as_str()).on_hover_text(clips[*i].trim_start_matches('/')),
                    };
                    if r.clicked() {
                        click = Some(&line.what);
                    }
                });
            }
        });
        match click {
            Some(What::Clip(i)) => self.path = Some(clips[*i].clone()),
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
