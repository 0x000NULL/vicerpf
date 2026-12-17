//! Browse: the package as a tree (archives are folders), an entry's details and its text, as the old window's
//! left list and preview (/api/ls, /api/info, /api/text).

use crate::backend::{enc, Backend};
use crate::Texts;
use eframe::egui;
use std::collections::HashMap;

/// One item of a folder: its name, whether it is a folder (and how many items it holds), its size.
#[derive(Clone)]
struct Item {
    name: String,
    dir: bool,
    n: u64,
    size: u64,
}

#[derive(Default)]
pub struct BrowseView {
    /// folder path -> its items, once read
    folders: HashMap<String, Result<Vec<Item>, String>>,
    open: std::collections::HashSet<String>,
    selected: Option<String>,
    info: Option<Result<serde_json::Value, String>>,
    text: Option<Result<String, String>>,
}

/// `parent` and `name` as one path (`/` is the root).
fn join(parent: &str, name: &str) -> String {
    format!("{}/{name}", parent.trim_end_matches('/'))
}

/// The items of an /api/ls reply.
fn items(v: &serde_json::Value) -> Vec<Item> {
    v.as_array().into_iter().flatten().filter_map(|i| Some(Item { name: i["name"].as_str()?.to_string(), dir: i["dir"].as_bool().unwrap_or(false), n: i["n"].as_u64().unwrap_or(0), size: i["size"].as_u64().unwrap_or(0) })).collect()
}

impl BrowseView {
    fn folder(&mut self, b: &Backend, path: &str) -> Result<Vec<Item>, String> {
        self.folders.entry(path.to_string()).or_insert_with(|| b.json(&format!("/api/ls?p={}", enc(path))).map(|v| items(&v))).clone()
    }

    pub fn select(&mut self, b: &Backend, path: String) {
        self.info = Some(b.json(&format!("/api/info?p={}", enc(&path))));
        // a text preview where the backend has one (XML, JSON, text); none is not an error to show
        self.text = b.get(&format!("/api/text?p={}", enc(&path))).ok().map(|t| Ok(String::from_utf8_lossy(&t).into_owned()));
        self.selected = Some(path);
    }

    fn tree(&mut self, ui: &mut egui::Ui, b: &Backend, t: &Texts, path: &str) {
        let list = match self.folder(b, path) {
            Ok(l) => l,
            Err(e) => {
                ui.colored_label(egui::Color32::LIGHT_RED, format!("{} {e}", t.t("Could not read it:")));
                return;
            }
        };
        for it in list {
            let p = join(path, &it.name);
            if it.dir {
                let open = self.open.contains(&p);
                let r = ui.selectable_label(false, format!("{} {}  ({})", if open { "▾" } else { "▸" }, it.name, it.n));
                if r.clicked() {
                    if open {
                        self.open.remove(&p);
                    } else {
                        self.open.insert(p.clone());
                    }
                }
                if open {
                    ui.indent(&p, |ui| self.tree(ui, b, t, &p));
                }
            } else if ui.selectable_label(self.selected.as_deref() == Some(&p), format!("{}  {}", it.name, size(it.size))).clicked() {
                self.select(b, p);
            }
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, b: &Backend, t: &Texts) {
        egui::Panel::left("tree").resizable(true).default_size(420.0).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| self.tree(ui, b, t, "/"));
        });
        egui::CentralPanel::default().show(ui, |ui| {
            let Some(p) = &self.selected else {
                ui.label(t.t("Choose an entry on the left."));
                return;
            };
            ui.heading(p.rsplit('/').next().unwrap_or(p));
            ui.label(p);
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                match &self.info {
                    Some(Ok(v)) => {
                        ui.collapsing(t.t("Details"), |ui| ui.monospace(serde_json::to_string_pretty(v).unwrap_or_default()));
                    }
                    Some(Err(e)) => {
                        ui.colored_label(egui::Color32::LIGHT_RED, e);
                    }
                    None => {}
                }
                if let Some(Ok(text)) = &self.text {
                    ui.separator();
                    // a long text is cut, as a preview
                    let shown: String = text.chars().take(200_000).collect();
                    ui.monospace(shown);
                }
            });
        });
    }
}

/// A size in B, KB, MB or GB.
fn size(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{:.1} GB", n as f64 / (1u64 << 30) as f64),
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1u64 << 20) as f64),
        n if n >= 1 << 10 => format!("{:.1} KB", n as f64 / 1024.0),
        n => format!("{n} B"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_reply_gives_its_items_and_paths_join() {
        let v = serde_json::json!([{ "name": "data.rpf", "dir": true, "n": 3 }, { "name": "x.ttpf", "dir": false, "size": 2048, "store": true }]);
        let l = items(&v);
        assert_eq!((l[0].name.as_str(), l[0].dir, l[0].n, l[1].size), ("data.rpf", true, 3, 2048));
        assert_eq!((join("/", "a"), join("/a", "b")), ("/a".to_string(), "/a/b".to_string()));
        assert_eq!((size(2048), size(3 << 20)), ("2.0 KB".to_string(), "3.0 MB".to_string()));
    }
}
