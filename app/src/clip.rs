//! An animation clip played on a ped, or on the animal it is for: the glTF binary of both that the backend makes (/api/glb?p=<clip>&ped=).
//! Browse shows it for a clip, and so does the Animations tab (clips.rs).

use crate::backend::{enc, Api, Backend};
use crate::model::canvas;
use crate::scene::{frame, read, Eye, Scene};
use crate::Texts;
use eframe::egui;
use egui::containers::menu::{MenuButton, MenuConfig};
use egui::{Color32, PopupCloseBehavior};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// What can be left out of a person, as the backend calls it, and its label.
pub(crate) const PARTS: [(&str, &str); 4] = [("clothes", "Clothes"), ("accessories", "Accessories"), ("hair", "Hair"), ("body hair", "Beard and body hair")];
const SPEEDS: [f32; 5] = [0.1, 0.25, 0.5, 1.0, 2.0];

/// Who moves in a clip, as /api/info says.
#[derive(Debug, Clone, Default, PartialEq)]
struct Cast {
    /// the person it is for: `woman`, `man`, or `skeleton` for a child. None: nobody
    ped: Option<String>,
    animals: Vec<String>,
    /// those the game has no skeleton of
    unknown: Vec<String>,
}

/// What of a clip is asked for.
#[derive(Debug, Clone, Default, PartialEq)]
struct Ask {
    /// for `ped=` of /api/glb, and the same one's skeleton
    ped: String,
    bare: String,
    /// the animal, or empty for a person
    animal: String,
    /// the person, as they are kept in `ClipView::no_ped`
    person: String,
    child: bool,
    /// it is a skeleton that is asked for
    alone: bool,
}

/// The clip on the screen.
struct On {
    scene: Arc<Scene>,
    ask: Ask,
    /// the middle of what the animation reaches, and how far around it
    about: ([f32; 3], f32),
}

enum Got {
    Cast(Result<Cast, String>),
    /// the scene, and why it is the skeleton when that was not asked for
    Clip(Ask, Result<(Scene, Option<String>), String>),
    /// Export glTF: the file, or why not
    Saved(Result<String, String>),
}

pub struct ClipView {
    /// the clip shown (or being read)
    path: String,
    cast: Option<Cast>,
    on: Option<Result<On, String>>,
    /// a ped is on its way
    asked: bool,
    /// start the next one from its beginning
    anew: bool,
    /// the animal that was picked for this clip, or empty for a person
    pick: Option<String>,
    /// why there is only the skeleton of this clip's animal
    bare: Option<String>,
    /// who was picked, `woman` or `man`, kept from clip to clip. Empty: the ped a clip is for
    person: String,
    /// why there is no woman or no man in this game folder, once that is known
    no_ped: HashMap<String, String>,
    /// what of a ped is not shown, kept from clip to clip: some of PARTS, or `ped`, which leaves its skeleton
    off: HashSet<&'static str>,
    /// kept from clip to clip
    eye: Eye,
    play: Playing,
    saving: bool,
    note: Option<Result<String, String>>,
    tx: Sender<(u64, Got)>,
    rx: Receiver<(u64, Got)>,
    /// counts what was asked for: a reply for an earlier one is dropped
    gen: u64,
}

impl Default for ClipView {
    fn default() -> Self {
        let (tx, rx) = channel();
        ClipView {
            path: String::new(),
            cast: None,
            on: None,
            asked: false,
            anew: true,
            pick: None,
            bare: None,
            person: String::new(),
            no_ped: HashMap::new(),
            off: HashSet::new(),
            // from the front, a little to its side
            eye: Eye { yaw: std::f32::consts::PI - 0.6, pitch: 0.15, zoom: 1.0 },
            play: Playing::default(),
            saving: false,
            note: None,
            tx,
            rx,
            gen: 0,
        }
    }
}

impl Cast {
    /// From an /api/info reply.
    fn of(info: &Value) -> Cast {
        let c = &info["clip"];
        Cast { ped: c["ped"].as_str().map(String::from), animals: crate::browse::strings(&c["animals"]), unknown: crate::browse::strings(&c["unknown"]) }
    }
}

/// The scene that `ask` is, from the clip `path`. When the game folder has no such ped, its skeleton, and why.
fn fetch(api: &Api, path: &str, ask: &Ask) -> Result<(Scene, Option<String>), String> {
    let get = |ped: &str| api.answer(&format!("/api/glb?p={}&ped={}", enc(path), enc(ped)));
    // (Export glTF asks for another file, so this one is not kept)
    let read = |glb| read(glb).map(|mut s| {
        s.glb = Vec::new();
        s
    });
    match get(&ask.ped) {
        Ok(d) => Ok((read(d)?, None)),
        // 400: it is the clip that cannot be shown. No status: there was no answer, which says nothing of the ped
        Err((Some(status), why)) if status != 400 && !ask.alone => Ok((read(get(&ask.bare).map_err(|e| e.1)?)?, Some(why))),
        Err((_, why)) => Err(why),
    }
}

impl ClipView {
    fn go(&mut self, ctx: &egui::Context, b: &Backend, work: impl FnOnce(&Api) -> Got + Send + 'static) -> Result<(), String> {
        let (api, tx, ctx, gen) = (b.api()?, self.tx.clone(), ctx.clone(), self.gen);
        std::thread::spawn(move || {
            let _ = tx.send((gen, work(&api)));
            ctx.request_repaint();
        });
        Ok(())
    }

    /// Who the clip is to be shown on now.
    fn who(&self) -> Ask {
        let none = Cast::default();
        let c = self.cast.as_ref().unwrap_or(&none);
        let animal = self.pick.clone().unwrap_or_else(|| if c.ped.is_some() { String::new() } else { c.animals.first().cloned().unwrap_or_default() });
        let person = if self.person.is_empty() { c.ped.clone().unwrap_or_default() } else { self.person.clone() };
        // a child's movement comes on the child's skeleton
        let child = animal.is_empty() && person == "skeleton";
        let known = if animal.is_empty() { self.no_ped.contains_key(&person) } else { self.bare.is_some() };
        let alone = child || known || self.off.contains("ped");
        let (whole, bare) = if animal.is_empty() { (self.person.clone(), "skeleton".into()) } else { (animal.clone(), format!("{animal} skeleton")) };
        Ask { ped: if alone { bare.clone() } else { whole }, bare, animal, person, child, alone }
    }

    /// Reads the clip on who it is to be shown on. The one on the screen stays until it is there.
    fn load(&mut self, ctx: &egui::Context, b: &Backend) {
        self.gen += 1;
        let (path, ask) = (self.path.clone(), self.who());
        match self.go(ctx, b, move |api| {
            let r = fetch(api, &path, &ask);
            Got::Clip(ask, r)
        }) {
            Ok(()) => self.asked = true,
            Err(e) => self.on = Some(Err(e)),
        }
    }

    fn got(&mut self, ctx: &egui::Context, b: &Backend, t: &Texts) {
        while let Ok((gen, got)) = self.rx.try_recv() {
            match got {
                Got::Saved(r) => {
                    self.saving = false;
                    self.note = Some(r.map(|f| format!("{} {f}", t.t("Saved:"))).map_err(|e| format!("{} {e}", t.t("Not saved:"))));
                }
                _ if gen != self.gen => {}
                Got::Cast(Ok(c)) => {
                    self.cast = Some(c);
                    self.load(ctx, b);
                }
                Got::Cast(Err(e)) => self.on = Some(Err(e)),
                Got::Clip(ask, r) => {
                    self.asked = false;
                    self.on = Some(r.map(|(scene, why)| {
                        if let Some(why) = why {
                            if ask.animal.is_empty() {
                                self.no_ped.insert(ask.person.clone(), why);
                            } else {
                                self.bare = Some(why);
                            }
                        }
                        if std::mem::take(&mut self.anew) {
                            (self.play.take, self.play.now, self.play.runs) = (0, 0.0, true);
                        }
                        self.play.take = self.play.take.min(scene.takes.len().saturating_sub(1));
                        self.play.now = self.play.now.min(seconds(&scene, self.play.take));
                        On { about: about(&scene, self.play.take), scene: Arc::new(scene), ask }
                    }));
                }
            }
        }
    }

    /// The clip `path`, played in the space `ui` gives. `info` is its /api/info when that was read already.
    pub fn ui(&mut self, ui: &mut egui::Ui, b: &Backend, t: &Texts, path: &str, info: Option<&Value>) {
        if path != self.path {
            (self.path, self.cast, self.on, self.asked, self.anew, self.pick, self.bare, self.play.speed, self.note) = (path.to_string(), None, None, false, true, None, None, 1.0, None);
            self.gen += 1;
            if let Some(i) = info {
                self.cast = Some(Cast::of(i));
                self.load(ui.ctx(), b);
            } else {
                let q = format!("/api/info?p={}", enc(path));
                if let Err(e) = self.go(ui.ctx(), b, move |api| Got::Cast(api.json(&q).map(|v| Cast::of(&v)))) {
                    self.on = Some(Err(e));
                }
            }
        }
        self.got(ui.ctx(), b, t);
        match &self.on {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t.t("Putting a ped together for the clip…"));
                });
            }
            Some(Err(e)) => {
                ui.colored_label(Color32::LIGHT_RED, e.as_str());
                if self.asked {
                    ui.spinner();
                } else if ui.button(t.t("Try again")).clicked() {
                    self.path.clear();
                }
            }
            Some(Ok(on)) => {
                let (scene, about) = (on.scene.clone(), on.about);
                self.controls(ui, b, t, &scene);
                self.notes(ui, t);
                canvas(ui, t, &mut self.eye, &scene, about, (self.play.take, self.play.now), &self.off);
            }
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui, b: &Backend, t: &Texts, scene: &Arc<Scene>) {
        self.play.go(ui, scene);
        let (mut other, mut again, mut save) = (false, false, false);
        ui.horizontal_wrapped(|ui| {
            other = self.play.buttons(ui, t, scene);
            ui.add_enabled_ui(!self.asked, |ui| {
                again |= self.pick_who(ui, t);
                again |= self.pick_parts(ui, t);
            });
            if self.asked {
                ui.spinner();
            }
            save = ui.add_enabled(!self.saving, egui::Button::new(t.t("Export glTF"))).clicked();
            if self.saving {
                ui.spinner();
            }
            match &self.note {
                Some(Ok(n)) => drop(ui.label(n)),
                Some(Err(n)) => drop(ui.colored_label(Color32::LIGHT_RED, n)),
                None => {}
            }
        });
        if let (true, Some(Ok(on))) = (other, &mut self.on) {
            on.about = about(scene, self.play.take);
        }
        if again {
            // (what was known of a ped that is not there is asked again)
            self.bare = None;
            self.no_ped.clear();
            self.load(ui.ctx(), b);
        }
        if save {
            self.export(ui.ctx(), b);
        }
        self.play.bar(ui, scene);
    }

    /// The list of who the clip can be shown on. Whether another one was picked.
    fn pick_who(&mut self, ui: &mut egui::Ui, t: &Texts) -> bool {
        let (Some(c), ask) = (&self.cast, self.who()) else { return false };
        let child = c.ped.as_deref() == Some("skeleton");
        // (what is picked, whether it is an animal, and its label)
        let mut all: Vec<(&str, bool, &str)> = Vec::new();
        if c.ped.is_some() {
            all.extend([("woman", false, t.t("Woman")), ("man", false, t.t("Man"))]);
        }
        if child {
            all.push(("skeleton", false, t.t("Child")));
        }
        all.extend(c.animals.iter().map(|a| (a.as_str(), true, a.as_str())));
        let now = if ask.animal.is_empty() { (ask.person.as_str(), false) } else { (ask.animal.as_str(), true) };
        let label = all.iter().find(|a| (a.0, a.1) == now).map_or("", |a| a.2);
        let mut picked = None;
        egui::ComboBox::from_id_salt("clip-ped").selected_text(label).show_ui(ui, |ui| {
            for (who, animal, label) in all {
                if ui.selectable_label((who, animal) == now, label).clicked() && (who, animal) != now {
                    picked = Some((who.to_string(), animal));
                }
            }
        }).response.on_hover_text(t.t("Who the clip is shown on")).accessible_name(t.t("Who the clip is shown on"));
        let Some((who, animal)) = picked else { return false };
        if animal {
            // an animal is for this clip only, and a ped for the next ones too
            self.pick = Some(who);
        } else {
            self.pick = Some(String::new());
            self.person = if who == "skeleton" { String::new() } else { who };
        }
        self.anew = true;
        true
    }

    /// The menu of what is shown of the ped. Whether another file has to be read for it.
    fn pick_parts(&mut self, ui: &mut egui::Ui, t: &Texts) -> bool {
        let ask = self.who();
        let mut again = false;
        // it stays open for more than one tick
        MenuButton::new(t.t("What is shown")).config(MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside)).ui(ui, |ui| {
            let mut ped = !ask.alone;
            if ui.add_enabled(!ask.child, egui::Checkbox::new(&mut ped, t.t(if ask.animal.is_empty() { "Ped" } else { "Animal" }))).changed() {
                if ped { self.off.remove("ped") } else { self.off.insert("ped") };
                again = true;
            }
            for (part, label) in PARTS.into_iter().filter(|_| ask.animal.is_empty()) {
                let mut on = !self.off.contains(part);
                if ui.add_enabled(!ask.alone, egui::Checkbox::new(&mut on, t.t(label))).changed() {
                    if on { self.off.remove(part) } else { self.off.insert(part) };
                }
            }
        });
        again
    }

    fn notes(&self, ui: &mut egui::Ui, t: &Texts) {
        let (Some(Ok(on)), Some(c)) = (&self.on, &self.cast) else { return };
        let mut l = vec![t.t("Drag to turn, wheel to zoom.").to_string(), t.t("The ped stays in its place: the clip's own way through the world is left out.").to_string()];
        // (what is on the screen, not what was picked meanwhile)
        let why = if on.ask.animal.is_empty() { self.no_ped.get(&on.ask.person) } else { self.bare.as_ref() };
        if on.ask.alone || why.is_some() {
            l.push(t.t("Blue is its left side, orange its right.").to_string());
        }
        if !c.unknown.is_empty() {
            l.push(t.t("Also in this clip, but the game has no skeleton of it: {who}.").replace("{who}", &c.unknown.join(", ")));
        }
        if let Some(why) = why {
            l.push(t.t("This is the skeleton alone, because {why}.").replace("{why}", why));
        }
        ui.add(egui::Label::new(l.join(" ")).wrap());
    }

    /// Saves the file to edit: the clip with everybody's animations, as it takes them all to go back in.
    fn export(&mut self, ctx: &egui::Context, b: &Backend) {
        let name = format!("{}.glb", self.path.rsplit('/').next().unwrap_or("clip"));
        if let Some(to) = rfd::FileDialog::new().set_file_name(name).add_filter("glTF", &["glb"]).save_file() {
            self.save(ctx, b, to);
        }
    }

    fn save(&mut self, ctx: &egui::Context, b: &Backend, to: PathBuf) {
        let Some(Ok(on)) = &self.on else { return };
        // on what is on the screen: the skeleton when there is no such ped
        let known = if on.ask.animal.is_empty() { self.no_ped.contains_key(&on.ask.person) } else { self.bare.is_some() };
        let q = format!("/api/glb?p={}&ped={}&whole=1", enc(&self.path), enc(if known { &on.ask.bare } else { &on.ask.ped }));
        let r = self.go(ctx, b, move |api| Got::Saved(api.get(&q).and_then(|d| crate::put(&to, &d).map_err(|e| e.to_string())).map(|()| to.display().to_string())));
        (self.saving, self.note) = (r.is_ok(), r.err().map(Err));
    }
}

/// Which animation of a scene is on the screen, where it is, and whether and how fast it runs.
pub(crate) struct Playing {
    pub take: usize,
    pub now: f32,
    pub runs: bool,
    speed: f32,
}

impl Default for Playing {
    fn default() -> Self {
        Playing { take: 0, now: 0.0, runs: true, speed: 1.0 }
    }
}

impl Playing {
    /// Moves it on by the time since the last frame.
    pub fn go(&mut self, ui: &egui::Ui, scene: &Scene) {
        let total = seconds(scene, self.take);
        if self.runs && total > 0.0 {
            self.now = (self.now + ui.input(|i| i.stable_dt) * self.speed) % total;
            ui.ctx().request_repaint();
        }
    }

    /// Play or Pause, the speed, and the list of the animations when there are more. Whether another one was picked.
    pub fn buttons(&mut self, ui: &mut egui::Ui, t: &Texts, scene: &Scene) -> bool {
        // (as wide for both words, so that what is beside it stays where it is)
        if ui.add_sized([64.0, ui.spacing().interact_size.y], egui::Button::new(t.t(if self.runs { "Pause" } else { "Play" }))).clicked() {
            self.runs = !self.runs;
        }
        egui::ComboBox::from_id_salt("clip-speed").width(56.0).selected_text(format!("{}×", self.speed)).show_ui(ui, |ui| {
            for s in SPEEDS {
                ui.selectable_value(&mut self.speed, s, format!("{s}×"));
            }
        }).response.on_hover_text(t.t("Speed")).accessible_name(t.t("Speed"));
        let mut take = self.take;
        if scene.takes.len() > 1 {
            egui::ComboBox::from_id_salt("clip-take").width(160.0).selected_text(scene.takes[self.take].name.as_str()).show_ui(ui, |ui| {
                for (i, k) in scene.takes.iter().enumerate() {
                    ui.selectable_value(&mut take, i, k.name.as_str());
                }
            }).response.on_hover_text(t.t("The animations of this clip")).accessible_name(t.t("The animations of this clip"));
        }
        let other = take != self.take;
        if other {
            (self.take, self.now) = (take, 0.0);
        }
        other
    }

    /// The moment, and the bar that sets it.
    pub fn bar(&mut self, ui: &mut egui::Ui, scene: &Scene) {
        let total = seconds(scene, self.take);
        ui.horizontal(|ui| {
            // (as wide for every moment)
            let text = egui::RichText::new(format!("{:.2} / {total:.2} s", self.now)).monospace();
            let name = ui.label(text);
            ui.spacing_mut().slider_width = ui.available_width().max(40.0);
            // moving it holds the clip at that moment
            if ui.add_enabled(total > 0.0, egui::Slider::new(&mut self.now, 0.0..=total.max(f32::MIN_POSITIVE)).show_value(false)).labelled_by(name.id).changed() {
                self.runs = false;
            }
        });
    }
}

pub(crate) fn seconds(s: &Scene, take: usize) -> f32 {
    s.takes.get(take).map_or(0.0, |t| t.seconds)
}

pub(crate) fn about(s: &Scene, take: usize) -> ([f32; 3], f32) {
    let (lo, hi) = s.reach(take);
    frame(lo, hi)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::browse::tests::{server, texts_of, Replies};
    use crate::scene::tests::moving;
    use std::time::{Duration, Instant};

    /// A view drawn without a window.
    pub(crate) struct Page<V> {
        pub v: V,
        /// dropped on it with the next frame
        pub drop: Option<std::path::PathBuf>,
        ctx: egui::Context,
        draw: fn(&mut V, &mut egui::Ui),
    }

    impl<V> Page<V> {
        pub fn new(v: V, draw: fn(&mut V, &mut egui::Ui)) -> Page<V> {
            Page { v, drop: None, ctx: egui::Context::default(), draw }
        }

        /// The texts on the screen, and where.
        pub fn frame(&mut self, events: Vec<egui::Event>) -> Vec<(String, egui::Rect)> {
            let raw = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1400.0, 900.0))), events, dropped_files: self.drop.take().map(|p| std::sync::Arc::new(crate::tests::File(p)) as _).into_iter().collect(), ..Default::default() };
            let (v, draw) = (&mut self.v, self.draw);
            let mut o = crate::tests::run(&self.ctx, raw, |ui| draw(v, ui));
            o.textures_delta.clear(); // nothing draws them here
            let mut now = Vec::new();
            o.shapes.iter().for_each(|s| texts_of(&s.shape, &mut now));
            now
        }

        /// Draws until `f` says it is so.
        pub fn until(&mut self, what: &str, f: impl Fn(&V, &[(String, egui::Rect)]) -> bool) -> Vec<(String, egui::Rect)> {
            let end = Instant::now() + Duration::from_secs(20);
            loop {
                let now = self.frame(vec![]);
                if f(&self.v, &now) {
                    return now;
                }
                assert!(Instant::now() < end, "{what}: {:?}", now.iter().map(|t| &t.0).collect::<Vec<_>>());
                std::thread::sleep(Duration::from_millis(5));
            }
        }

        /// Clicks the last text that is `label` (what is open over the rest is drawn last).
        pub fn click(&mut self, label: &str) {
            self.until(label, |_, now| now.iter().any(|t| t.0 == label));
            let pos = self.frame(vec![]).iter().rfind(|t| t.0 == label).unwrap().1.center();
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            for e in [egui::Event::PointerMoved(pos), button(true), button(false)] {
                self.frame(vec![e]);
            }
        }
    }

    type Clip = (ClipView, Backend, &'static str);

    /// A server whose ped `ped` moves in the clip `p`.
    pub(crate) fn plays(all: &Replies, p: &str, ped: &str) {
        all.lock().unwrap().insert(format!("/api/glb?p={p}&ped={ped}"), (200, moving()));
    }

    fn page(info: &'static str) -> (Page<Clip>, Replies) {
        let (b, all) = server(&[("/api/info?p=/a.zcd", 200, info), ("/api/info?p=/b.zcd", 200, info)]);
        (Page::new((ClipView::default(), b, "/a.zcd"), |(v, b, path), ui| v.ui(ui, b, &Texts::default(), path, None)), all)
    }

    /// Draws until nothing is on its way.
    fn there(p: &mut Page<Clip>) -> Vec<String> {
        p.until("nothing on its way", |(v, _, path), _| v.path == *path && v.on.is_some() && !v.asked);
        p.frame(vec![]).into_iter().map(|t| t.0).collect()
    }

    /// The peds that were asked for since the last time.
    fn asked(all: &Replies) -> Vec<String> {
        let mut all = all.lock().unwrap();
        let mut l: Vec<String> = all.keys().filter_map(|k| k.strip_prefix("asked /api/glb?p=/").map(String::from)).collect();
        all.retain(|k, _| !k.starts_with("asked "));
        l.sort();
        l
    }

    const WOMAN: &str = r#"{"kind":"clip","clip":{"ped":"woman","animals":["dog"],"unknown":["0x12345678"]}}"#;

    #[test]
    fn a_clip_plays_and_can_be_held() {
        let (mut p, all) = page(WOMAN);
        plays(&all, "/a.zcd", "");
        let now = there(&mut p);
        assert_eq!(asked(&all), ["a.zcd&ped="]);
        assert!(["Pause", "1×", "wave", "Woman", "Export glTF"].iter().all(|x| now.iter().any(|t| t == x)), "{now:?}");
        assert!(now.iter().any(|t| t.contains("no skeleton of it: 0x12345678.") && !t.contains("Blue is")), "{now:?}");
        let was = p.v.0.play.now;
        p.frame(vec![]);
        assert!(p.v.0.play.now > was && p.v.0.play.now < 1.0);
        p.click("Pause");
        let was = p.v.0.play.now;
        assert!(p.frame(vec![]).iter().any(|t| t.0 == format!("{was:.2} / 2.00 s")));
        assert_eq!(p.v.0.play.now, was);
        // another animation of it starts at its beginning, and goes no further than its end
        p.click("wave");
        p.click("jump");
        assert_eq!((p.v.0.play.take, p.v.0.play.now), (1, 0.0));
        p.click("Play");
        for _ in 0..60 {
            p.frame(vec![]);
            assert!(p.v.0.play.now < 0.5);
        }
    }

    /// The person who was picked is there for the next clip too, and an animal only for its own.
    #[test]
    fn who_was_picked_is_kept() {
        let (mut p, all) = page(WOMAN);
        for who in ["", "man", "dog"] {
            plays(&all, "/a.zcd", who);
            plays(&all, "/b.zcd", who);
        }
        there(&mut p);
        p.click("Pause");
        p.click("Woman");
        p.click("Man");
        there(&mut p);
        assert_eq!(asked(&all), ["a.zcd&ped=", "a.zcd&ped=man"]);
        // it starts anew on another ped
        assert!(p.v.0.play.runs && p.v.0.play.now < 1.0);
        p.click("Man");
        p.click("dog");
        there(&mut p);
        p.v.2 = "/b.zcd";
        let now = there(&mut p);
        assert_eq!(asked(&all), ["a.zcd&ped=dog", "b.zcd&ped=man"]);
        assert!(now.iter().any(|t| t == "Man"), "{now:?}");
    }

    /// A file that comes after another one was asked for is not shown.
    #[test]
    fn a_late_file_is_left_out() {
        let (mut p, all) = page(WOMAN);
        plays(&all, "/a.zcd", "");
        plays(&all, "/b.zcd", "");
        there(&mut p);
        let old = p.v.0.gen;
        p.v.2 = "/b.zcd";
        there(&mut p);
        let (ask, was) = (p.v.0.who(), p.v.0.gen);
        assert!(was > old);
        for (gen, text) in [(old, "late"), (was, "now")] {
            p.v.0.tx.send((gen, Got::Clip(ask.clone(), Err(text.into())))).unwrap();
            assert_eq!(p.frame(vec![]).iter().any(|t| t.0 == text), text == "now");
        }
    }

    /// A game folder without that ped has the skeleton, says why, and does not look for the ped again at the next clip.
    #[test]
    fn a_ped_that_is_not_there_is_its_skeleton() {
        let (mut p, all) = page(WOMAN);
        all.lock().unwrap().insert("/api/glb?p=/a.zcd&ped=".into(), (404, b"there is no woman here".to_vec()));
        plays(&all, "/a.zcd", "skeleton");
        plays(&all, "/b.zcd", "skeleton");
        let now = there(&mut p);
        assert!(now.iter().any(|t| t.ends_with("Blue is its left side, orange its right. Also in this clip, but the game has no skeleton of it: 0x12345678. This is the skeleton alone, because there is no woman here.")), "{now:?}");
        p.v.2 = "/b.zcd";
        let now = there(&mut p);
        assert!(now.iter().any(|t| t.contains("because there is no woman here.")), "{now:?}");
        assert_eq!(asked(&all), ["a.zcd&ped=", "a.zcd&ped=skeleton", "b.zcd&ped=skeleton"]);
    }

    /// 400: nothing can show this clip, so its skeleton is not asked for.
    #[test]
    fn a_clip_that_cannot_be_shown_says_why() {
        let (mut p, all) = page(WOMAN);
        all.lock().unwrap().insert("/api/glb?p=/a.zcd&ped=".into(), (400, b"no bone of it is known".to_vec()));
        let now = there(&mut p);
        assert!(now.iter().any(|t| t == "no bone of it is known"), "{now:?}");
        assert_eq!(asked(&all), ["a.zcd&ped="]);
        plays(&all, "/a.zcd", "");
        p.click("Try again");
        p.until("the clip", |(v, ..), _| matches!(v.on, Some(Ok(_))));
    }

    /// Clothes go without a new file. The skeleton is one, at the same moment.
    #[test]
    fn what_is_shown_can_be_chosen() {
        let (mut p, all) = page(WOMAN);
        plays(&all, "/a.zcd", "");
        plays(&all, "/a.zcd", "skeleton");
        there(&mut p);
        p.click("Pause");
        let was = p.v.0.play.now;
        p.click("What is shown");
        p.click("Clothes");
        assert_eq!((p.v.0.off.iter().copied().collect::<Vec<_>>(), asked(&all)), (vec!["clothes"], vec!["a.zcd&ped=".to_string()]));
        p.click("Ped");
        let now = there(&mut p);
        assert!(now.iter().any(|t| t.contains("Blue is its left side") && !t.contains("because")), "{now:?}");
        p.click("Ped");
        there(&mut p);
        assert_eq!(asked(&all), ["a.zcd&ped=", "a.zcd&ped=skeleton"]);
        assert_eq!((p.v.0.play.now, p.v.0.play.runs, p.v.0.off.len()), (was, false, 1));
    }

    /// A child's clip is on the child's skeleton, and an animal's on that animal.
    #[test]
    fn a_child_and_an_animal_are_shown_as_themselves() {
        let (mut p, all) = page(r#"{"clip":{"ped":"skeleton","animals":[],"unknown":[]}}"#);
        plays(&all, "/a.zcd", "skeleton");
        assert!(there(&mut p).iter().any(|t| t == "Child"));
        assert_eq!(asked(&all), ["a.zcd&ped=skeleton"]);
        let (mut p, all) = page(r#"{"clip":{"ped":null,"animals":["big dog"],"unknown":[]}}"#);
        all.lock().unwrap().insert("/api/glb?p=/a.zcd&ped=big%20dog".into(), (404, b"it is not there".to_vec()));
        plays(&all, "/a.zcd", "big%20dog%20skeleton");
        let now = there(&mut p);
        assert!(now.iter().any(|t| t == "big dog") && !now.iter().any(|t| t == "Woman"), "{now:?}");
        assert!(now.iter().any(|t| t.contains("because it is not there.")), "{now:?}");
    }

    /// Export glTF saves the file that can go back in, with everybody's animations.
    #[test]
    fn a_clip_is_exported_whole() {
        let d = std::env::temp_dir().join(format!("vicerpf-app-clip-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (mut p, all) = page(WOMAN);
        plays(&all, "/a.zcd", "");
        there(&mut p);
        all.lock().unwrap().insert("/api/glb?p=/a.zcd&ped=&whole=1".into(), (200, b"the whole of it".to_vec()));
        let to = d.join("a.zcd.glb");
        let (ctx, (v, b, _)) = (p.ctx.clone(), &mut p.v);
        v.save(&ctx, b, to.clone());
        assert!(v.saving);
        let note = format!("Saved: {}", to.display());
        p.until(&note, |_, now| now.iter().any(|t| t.0 == note));
        assert_eq!(std::fs::read(&to).unwrap(), b"the whole of it");
        std::fs::remove_dir_all(&d).unwrap();
        let (ctx, (v, b, _)) = (p.ctx.clone(), &mut p.v);
        v.save(&ctx, b, to);
        p.until("why not", |_, now| now.iter().any(|t| t.0.starts_with("Not saved: ")));
    }
}
