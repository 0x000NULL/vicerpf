//! The window's button for a GTA V mod: takes what was dropped, says what it is (`gta5mod`), and with one press converts,
//! checks and installs it with the code of the commands (`gta5 addon`, `addon-ped`, `addon-map`, `handling`, `mod install`).
//! What fails leaves the mods folder as it was, and Undo takes out what was added.
//!
//! One mod at a time: /api/gta5/new makes its set, /file takes the dropped files, /find looks at them, /add works, /cancel
//! stops that, /undo takes it out again. /state is what the page shows.

use super::*;
use crate::gta5mod::{self, Found, From as Source, Item};
use crate::{addon, gta5, handling, mapmod, newcar, newped, ydd};
use std::collections::BTreeSet;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::MutexGuard;
use vicerpf_core::names::Names;

/// The converted map's pack in the mods folder. There is room for one.
const PACK: &str = "rpf/pack/v/v.rpf";
const PEDS: &str = "gta5_peds";
const GENERIC: &str = "Something went wrong, and nothing was changed.";
const LOADER: &str = "The mod loader couldn't be downloaded. Check your internet, then press Try again.";
const CLOSE: &str = "Close the game, then press Try again.";
const NAMES: &str = "The names of the game's files aren't ready yet. It takes about 8 minutes, once.";
const LEFT_IN: &str = "Something went wrong. Look at Changes to see what is installed.";
const NOT_OUT: &str = "It was not taken out.";
const GB: u64 = 1 << 30;

fn held<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn start() -> Value {
    json!({ "at": "start" })
}

/// `f`, where a panic is an error as well: the mods folder is put back after either.
fn safe<T>(f: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|p| {
        let why = p.downcast_ref::<String>().map(String::as_str).or_else(|| p.downcast_ref::<&str>().copied()).unwrap_or("no reason given");
        Err(anyhow::anyhow!("vicerpf stopped: {why}"))
    })
}

/// The mod the page shows.
#[derive(Default)]
pub(super) struct Sets {
    now: Mutex<Option<Arc<Set>>>,
}

/// One drop: its files in the folder `dir`, and how far it is.
struct Set {
    id: String,
    dir: PathBuf,
    state: Mutex<Value>,
    items: Mutex<Vec<Item>>,
    busy: AtomicBool,
    stop: AtomicBool,
    /// what is in a mods folder now, for Undo
    added: Mutex<Vec<(PathBuf, Added)>>,
}

impl Drop for Set {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Something that was put in the mods folder.
#[derive(Clone, Debug)]
enum Added {
    Mod { name: String },
    /// `kept` is the folder with every ped made so far
    Ped { name: String, kept: PathBuf },
    /// `old` is the map it took the place of
    Map { name: String, old: Option<Old> },
}

#[derive(Clone, Debug)]
struct Old {
    name: Option<String>,
    package: Option<PathBuf>,
    pack: PathBuf,
}

/// One thing to add, with what was chosen for it.
pub(super) struct Want {
    item: Item,
    name: String,
    shown: String,
    base: String,
    colour: Option<u32>,
    turn: f32,
    lamps: bool,
    keep: bool,
    at: [f32; 3],
}

/// What the converter made: `dir` holds all of it, `package` is what `mod install` takes.
pub(super) struct Made {
    dir: PathBuf,
    package: PathBuf,
    pack: Option<PathBuf>,
    name: String,
    /// a folder outside the set's, which goes when this does
    _gone: Option<Gone>,
}

/// Makes a thing to add. It gets the set's folder and the mods folder.
type Make<'t> = &'t dyn Fn(&Ctx, &Path, &Path, &Want) -> Result<Made>;

/// What needs the internet or the whole game, so the tests can do without.
pub(super) struct Tools<'t> {
    fetch: &'t dyn Fn() -> Result<Vec<u8>>,
    make: Make<'t>,
    /// whether the game has a car of that name
    cars: &'t dyn Fn(&Ctx, &str) -> Result<bool>,
    /// where the peds made so far are kept
    peds: &'t Path,
}

/// A failure with a sentence for the person.
#[derive(Debug, Default)]
struct Fail {
    title: Option<&'static str>,
    why: String,
    details: Option<String>,
    /// a map is in the way, and can be replaced
    replace: bool,
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}
impl std::error::Error for Fail {}

fn fail(why: impl Into<String>, details: Option<String>) -> anyhow::Error {
    Fail { why: why.into(), details, ..Fail::default() }.into()
}

/// Cancel was pressed.
#[derive(Debug)]
struct Cancelled;
impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("cancelled")
    }
}
impl std::error::Error for Cancelled {}

/// What the page shows for an error.
fn said(e: &anyhow::Error) -> Value {
    if e.is::<Cancelled>() {
        return start();
    }
    let all = || Some(crate::no_temp(crate::explain(e)));
    let (title, why, details, replace) = if let Some(f) = e.downcast_ref::<Fail>() {
        (f.title, f.why.clone(), f.details.clone(), f.replace)
    } else if crate::held(e) {
        (None, CLOSE.to_string(), all(), false)
    } else if let Some(r) = e.downcast_ref::<Refused>() {
        (None, r.0.clone(), None, false)
    } else {
        (None, GENERIC.to_string(), all(), false)
    };
    json!({ "at": "failed", "title": title, "why": why, "details": details, "replace": replace, "undo": false })
}

struct Busy<'s>(&'s Set);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.busy.store(false, Ordering::SeqCst);
    }
}

impl Set {
    fn take(&self) -> Result<Busy<'_>> {
        ensure!(!self.busy.swap(true, Ordering::SeqCst), Refused(BUSY.into()));
        Ok(Busy(self))
    }

    fn say(&self, mut v: Value) -> Value {
        v["set"] = json!(self.id);
        *held(&self.state) = v.clone();
        v
    }

    fn state(&self) -> Value {
        held(&self.state).clone()
    }

    fn at(&self) -> String {
        held(&self.state)["at"].as_str().unwrap_or_default().to_string()
    }

    fn cancelled(&self) -> Result<()> {
        ensure!(!self.stop.load(Ordering::SeqCst), Cancelled);
        Ok(())
    }
}

/// Where the work is: thing `i` of `of`, called `name`.
struct Step<'s> {
    set: &'s Set,
    name: String,
    i: usize,
    of: usize,
}

impl Step<'_> {
    /// Step `n` of the page's list starts, unless Cancel was pressed.
    fn on(&self, n: usize, note: Option<&str>) -> Result<()> {
        self.set.cancelled()?;
        self.set.say(json!({ "at": "working", "name": self.name, "i": self.i, "of": self.of, "step": n, "note": note }));
        Ok(())
    }
}

/// That the game doesn't run: it holds the loader open.
fn closed(root: &Path) -> Result<()> {
    let dll = root.join("vicerpf_mods.dll");
    if std::fs::metadata(&dll).map_or(true, |m| m.permissions().readonly()) {
        return Ok(());
    }
    std::fs::OpenOptions::new().write(true).open(&dll).map(drop).map_err(|e| fail(CLOSE, Some(format!("{}: {e}", dll.display()))))
}

/// The free space where `p` is or will be.
#[cfg(windows)]
fn free_space(p: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, all: *mut u64) -> i32;
    }
    let dir = p.ancestors().find(|d| d.is_dir())?;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

#[cfg(not(windows))]
fn free_space(_: &Path) -> Option<u64> {
    None
}

fn drive(p: &Path) -> String {
    let first = p.components().next().map(|c| c.as_os_str().to_string_lossy().to_uppercase()).unwrap_or_default();
    first.trim_start_matches(r"\\?\").to_string()
}

/// Why there is no room for `need` GB on the drive `on`, which has `have` bytes free.
fn no_room(on: &str, need: u64, have: Option<u64>) -> Option<String> {
    have.filter(|h| *h < need * GB).map(|h| format!("Drive {on} needs {need} GB free, it has {}.", if h < GB { "less than 1 GB".into() } else { format!("{} GB", h / GB) }))
}

fn room_for(root: &Path, wants: &[Want]) -> Result<()> {
    let need = wants.iter().map(|w| match w.item.from {
        Source::Vehicle { .. } => 6,
        Source::Ped { .. } => 3,
        Source::Handling { .. } => 2,
        Source::Map { .. } => 1,
    });
    let (mods, temp) = (drive(root), std::env::temp_dir());
    let lack = no_room(&mods, need.max().unwrap_or(1), free_space(root)).or_else(|| (drive(&temp) != mods).then(|| no_room(&drive(&temp), 1, free_space(&temp))).flatten());
    lack.map_or(Ok(()), |why| Err(fail(why, None)))
}

/// Whether the mods folder needs the loader, or a newer one.
fn lacks_loader(root: &Path) -> bool {
    mods::loader_missing(root).is_some() || mods::loader_too_old(root, std::iter::empty::<&str>(), true).is_some()
}

fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to).with_context(|| format!("making {}", to.display()))?;
    for f in std::fs::read_dir(from).with_context(|| format!("reading {}", from.display()))? {
        let f = f?;
        let (a, b) = (f.path(), to.join(f.file_name()));
        if f.file_type()?.is_dir() {
            copy_dir(&a, &b)?;
        } else {
            std::fs::copy(&a, &b).with_context(|| format!("copying {} to {}", a.display(), b.display()))?;
        }
    }
    Ok(())
}

/// The folder in `peds` with the peds made for the mods folder `root`. They all go in one mod, which has the folder's name.
fn kept_peds(peds: &Path, root: &Path) -> PathBuf {
    peds.join(&mods::sha256(root.to_string_lossy().to_lowercase().as_bytes())[..12]).join(PEDS)
}

/// Puts the folder `kept` in order: a good copy that a stopped run left beside it goes back, and the peds of a mod that isn't
/// installed any more go.
fn tidy_peds(kept: &Path, root: &Path) -> Result<()> {
    let Some(home) = kept.parent() else { return Ok(()) };
    for f in std::fs::read_dir(home).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if name.starts_with(&format!("{PEDS}.old-")) && !kept.exists() {
            mods::patiently(|| std::fs::rename(f.path(), kept)).with_context(|| format!("moving {} back", f.path().display()))?;
        }
        let old = || f.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t > Duration::from_secs(86400));
        if name.starts_with("new-") && old() {
            let _ = std::fs::remove_dir_all(f.path());
        }
    }
    if kept.exists() && !mods::with_peds(root)?.iter().any(|w| w.name.eq_ignore_ascii_case(PEDS)) {
        std::fs::remove_dir_all(kept).with_context(|| format!("removing {}", kept.display()))?;
    }
    Ok(())
}

/// Whether the installed mod `m` is a map `gta5 addon-map` made.
fn is_map(m: &Value) -> bool {
    m["description"].as_str().is_some_and(|d| d.starts_with("Adds the map "))
}

/// What was chosen on the page for `item`. What isn't a value it can have is the one the finder gave.
fn want(item: &Item, a: &Value) -> Result<Want> {
    let vehicle = matches!(item.from, Source::Vehicle { .. });
    let text = |k: &str| a[k].as_str().map(str::trim).filter(|t| !t.is_empty());
    let number = |v: &Value| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok()).filter(|n| n.is_finite()).map(|n| n as f32);
    let name = text("name").map(|n| gta5mod::plain(n, if vehicle { 15 } else { 24 })).filter(|n| !n.is_empty() && (!vehicle || newcar::check_name(n).is_ok()));
    let base = text("base").filter(|b| matches!(item.from, Source::Handling { .. }) || item.bases.contains(b));
    let spot: Vec<f32> = text("at").unwrap_or(gta5mod::PLACE_AT).split(|c: char| c.is_whitespace() || c == ',').filter(|t| !t.is_empty()).map(|t| t.parse().unwrap_or(f32::NAN)).collect();
    let at = <[f32; 3]>::try_from(spot).ok().filter(|p| p.iter().all(|v| v.is_finite())).ok_or_else(|| fail("The spot needs three numbers: x y z.", None))?;
    Ok(Want {
        name: name.unwrap_or_else(|| item.name.clone()),
        shown: text("shown").map_or_else(|| item.shown.clone(), |s| s.chars().take(60).collect()),
        base: base.map_or_else(|| item.base.clone(), String::from),
        colour: text("colour").or(item.colour).and_then(|c| addon::colour(c).ok()),
        turn: number(&a["turn"]).unwrap_or(0.0),
        lamps: a["lamps"].as_bool().unwrap_or(true),
        keep: a["keep"].as_bool().unwrap_or(false),
        at,
        item: item.clone(),
    })
}

/// What is known not to be as in GTA V, for the page's last screen.
fn differs(w: &Want) -> Vec<String> {
    let say = |all: &[&str]| all.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    match w.item.kind {
        "ped" => say(&["No hats or glasses.", "One set of clothes, and it can't be changed.", "The voice and behavior are those of the GTA VI ped.", "Hair can look rough or have small gaps."]),
        "map" => say(&[
            "Glass, leaves, railings and other see-through parts are left out, so windows are open holes.",
            "Doors don't open, and there is no sound or water.",
            "Things from GTA V itself that the mod only points to are missing.",
            "Lamps can be missing until you go about 400 m away and come back.",
        ]),
        "handling" => say(&["Grip isn't carried over in full."]),
        kind => {
            let mut out = say(&["The mod's own textures, badges and liveries don't come along. The car gets one plain color."]);
            out.push(format!("The wheels, sound and tuning parts are those of the {}.", w.base));
            out.push("The tail lamps stay dark.".into());
            if kind != "bike" {
                out.push("The rear doors of a 4-door car don't open.".into());
            }
            out
        }
    }
}

/// The spot to type to get to a map at `at`: beside it, not inside a wall.
fn beside(at: [f32; 3]) -> String {
    [at[0] - 13.8, at[1], (at[2] * 10.0).ceil() / 10.0].map(|v| format!("{v:.1}").trim_end_matches(".0").to_string()).join(" ")
}

/// Copies what was made into the Downloads folder. Gives where it is.
fn keep(from: &Path, name: &str) -> Result<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).context("no home folder")?;
    let dir = Path::new(&home).join("Downloads");
    let to = (1..).map(|n| dir.join(if n == 1 { format!("{name} for GTA VI") } else { format!("{name} for GTA VI ({n})") })).find(|p| !p.exists()).unwrap();
    copy_dir(from, &to)?;
    Ok(to)
}

/// GTA VI's own handling as XML.
fn game_handling(ctx: &Ctx, game: &Path) -> Result<String> {
    let (a, e) = ctx.open(&format!("{}/{}", game.to_string_lossy().replace('\\', "/"), handling::ENTRY))?;
    let entry = a.read(&ctx.exe, &e.with_context(|| format!("no {} in {}", handling::ENTRY, game.display()))?)?;
    crate::pso::to_xml(&entry, 0, &crate::psin::Dict(&|_| None))?.with_context(|| format!("{} does not convert to XML", handling::ENTRY))
}

/// `meta` with the handling of `car` alone.
fn one_car(meta: &str, car: &str) -> Result<String> {
    let meta = meta.trim_start_matches('\u{feff}');
    let doc = roxmltree::Document::parse(meta).context("reading the handling.meta")?;
    let item = handling::items(&doc).into_iter().filter(|i| handling::text(i, "handlingName").eq_ignore_ascii_case(car)).last().with_context(|| format!("the handling.meta has no car {car}"))?;
    Ok(format!("<CHandlingDataMgr><HandlingData>{}</HandlingData></CHandlingDataMgr>", &meta[item.range()]))
}

/// The files `want` of the mod in `dir`.
fn files<const N: usize>(dir: &Path, want: [&String; N]) -> Result<[Vec<u8>; N]> {
    let got = gta5::take(&dir.join("in"), &want.map(String::clone))?;
    got.try_into().map_err(|_| anyhow::anyhow!("a file of the mod is gone"))
}

/// Converts `w` with the commands' code. `dir` is the set's folder, `root` the mods folder, `peds` where the peds are kept.
fn make(ctx: &Ctx, game: &Path, dir: &Path, root: &Path, w: &Want, peds: &Path) -> Result<Made> {
    let work = (0..).map(|n| dir.join("work").join(n.to_string())).find(|p| !p.exists()).unwrap();
    std::fs::create_dir_all(&work).with_context(|| format!("making {}", work.display()))?;
    let write = |name: &str, b: &[u8]| -> Result<PathBuf> {
        let p = under(&work, name)?;
        std::fs::write(&p, b).with_context(|| format!("writing {}", p.display()))?;
        Ok(p)
    };
    let out = work.join(&w.name);
    let plain = |out: PathBuf| Made { dir: out.clone(), package: out, pack: None, name: w.name.clone(), _gone: None };
    match &w.item.from {
        Source::Vehicle { meta, handling, yft, hi, model } => {
            let [m, y] = files(dir, [meta, yft])?;
            write("vehicles.meta", &m)?;
            write(&format!("{model}.yft"), &y)?;
            for (path, name) in [(handling, "handling.meta".to_string()), (hi, format!("{model}_hi.yft"))] {
                if let Some(path) = path {
                    let [b] = files(dir, [path])?;
                    write(&name, &b)?;
                }
            }
            addon::run(ctx, game, &addon::Ask { dir: work.clone(), to: &w.base, body: None, car: Some(model), name: Some(&w.name), shown: Some(&w.shown), colour: w.colour, installed: Some(root), out: &out })?;
            Ok(plain(out))
        }
        Source::Handling { meta, car } => {
            let [b] = files(dir, [meta])?;
            let mut text = gta5::text_of(&b, Path::new(meta))?;
            let mut pairs = Vec::new();
            if let Some(car) = car {
                text = one_car(&text, car)?;
                pairs.push(format!("{car}={}", w.base));
            }
            let meta = write("handling.meta", text.as_bytes())?;
            handling::print(ctx, game, &meta, &out, car.is_some(), &pairs)?;
            mods::init(&out, &w.name, "1.0.0", "", &format!("The handling of {}, from a GTA V mod", w.item.title), &mods::game_build(game)?)?;
            Ok(plain(out))
        }
        Source::Map { files: all } => {
            let from = work.join("map");
            for (path, b) in all.iter().zip(gta5::take(&dir.join("in"), all)?) {
                let p = under(&from, path.rsplit(['/', '\\']).next().unwrap_or(path))?;
                std::fs::write(&p, b).with_context(|| format!("writing {}", p.display()))?;
            }
            let notes = mapmod::addon(ctx, &mapmod::Ask { folder: &from, game, gta5: None, name: &w.name, at: w.at, from: None, turn: w.turn, skip: &[], lamps: &[], no_lamps: !w.lamps, out: &out })?;
            // GTA V's ground under the map would lie over the whole place
            if let Some(n) = notes.into_iter().find(|n| n.contains("m past the models. If it is GTA V's own ground")) {
                return Err(fail(GENERIC, Some(n)));
            }
            Ok(Made { package: out.join("package"), pack: Some(out.join("own").join(PACK)), dir: out, name: w.name.clone(), _gone: None })
        }
        Source::Ped { at } => {
            // on the drive of the kept ones, so that it can take their place at once
            let kept = kept_peds(peds, root);
            let new = kept.with_file_name(format!("new-{}", std::process::id()));
            if new.exists() {
                std::fs::remove_dir_all(&new).with_context(|| format!("removing {}", new.display()))?;
            }
            std::fs::create_dir_all(&new).with_context(|| format!("making {}", new.display()))?;
            let gone = Gone(new.clone());
            let copy = new.join(PEDS);
            if kept.exists() {
                copy_dir(&kept, &copy)?;
            }
            let to = if w.base == "a woman" { "a_f_y_aa_genpop_casual_mixed_mid_00" } else { "cs_ricardo_diaz" };
            ydd::addon(ctx, &ydd::Addon { install: None, ped: &dir.join("in"), pick: Some(at), all: false, to: Some(to), name: Some(&w.name), wear: &[], yft: None, ytd: None, game, out: &copy })?;
            Ok(Made { package: copy.join("package"), dir: copy, pack: None, name: w.name.clone(), _gone: Some(gone) })
        }
    }
}

impl App<'_> {
    /// The routes under /api/gta5/ but /file, whose body `handle` gives to `g5_file`.
    pub(super) fn g5_route(&self, method: &str, what: &str, q: &HashMap<String, String>, body: &[u8]) -> Result<Reply> {
        let set = q.get("set").map_or("", String::as_str);
        ok_json(match (method, what) {
            ("POST", "new") => self.g5_new()?,
            ("POST", "find") => self.g5_find(set)?,
            ("POST", "add") => {
                let peds = Names::data_dir().context("no folder for the peds")?.join("window-peds");
                let tools = Tools {
                    fetch: &mods::fetch_loader,
                    make: &|ctx, dir, root, w| make(ctx, &self.game, dir, root, w, &peds),
                    cars: &|ctx, name| Ok(newcar::Game::open(ctx, &self.game)?.check_new(name).is_err()),
                    peds: &peds,
                };
                self.g5_add(set, q.get("root").map(String::as_str), q.get("replace").is_some_and(|r| r == "1"), body, &tools)?
            }
            ("POST", "cancel") => {
                if let Some(s) = self.g5_get(set) {
                    s.stop.store(true, Ordering::SeqCst);
                }
                json!({})
            }
            ("POST", "undo") => self.g5_undo(set)?,
            ("GET", "state") => self.g5_get(set).map_or_else(start, |s| s.state()),
            _ => return Ok(Reply { status: "404 Not Found", kind: "text/plain", body: b"not found".to_vec(), name: None }),
        })
    }

    /// The set `id`; with no id the one there is.
    fn g5_get(&self, id: &str) -> Option<Arc<Set>> {
        held(&self.gta5.now).clone().filter(|s| id.is_empty() || s.id == id)
    }

    /// A new set in the place of the last one, whose files go.
    pub(super) fn g5_new(&self) -> Result<Value> {
        let mut now = held(&self.gta5.now);
        ensure!(!now.as_ref().is_some_and(|s| s.busy.load(Ordering::SeqCst)), Refused(BUSY.into()));
        let dir = mods::new_temp("window")?;
        let id = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        *now = Some(Arc::new(Set { state: Mutex::new(json!({ "at": "reading", "set": id })), items: Mutex::default(), busy: AtomicBool::new(false), stop: AtomicBool::new(false), added: Mutex::default(), id: id.clone(), dir }));
        Ok(json!({ "set": id }))
    }

    /// The dropped file `path`, which is `len` bytes of `r`.
    pub(super) fn g5_file(&self, r: &mut impl Read, len: u64, id: &str, path: &str) -> Result<Reply> {
        let set = self.g5_get(id);
        let to = || -> Result<PathBuf> {
            self.not_closing()?;
            let set = set.as_ref().filter(|s| s.at() == "reading").context("the file came for no mod")?;
            let to = under(&set.dir.join("in"), path)?;
            let dir = to.parent().context("a file with no folder")?;
            std::fs::create_dir_all(dir).with_context(|| format!("making {}", dir.display()))?;
            Ok(to)
        };
        // the body is read to its end in any case: the next request comes after it
        spool(r, len, to())?;
        ok_json(json!({}))
    }

    /// Looks at what was dropped.
    pub(super) fn g5_find(&self, id: &str) -> Result<Value> {
        let Some(set) = self.g5_get(id) else { return Ok(start()) };
        let _busy = set.take()?;
        if set.at() != "reading" {
            return Ok(set.state());
        }
        let found = safe(|| gta5mod::find(&set.dir.join("in")));
        Ok(set.say(match found {
            Ok(Found::Items(mut items)) => {
                let shown: Vec<Value> = items.iter_mut().enumerate().map(|(n, item)| self.g5_shown(&set, n, item)).collect();
                *held(&set.items) = items;
                json!({ "at": "found", "items": shown })
            }
            Ok(Found::GtaVi) => json!({ "at": "gtavi" }),
            Ok(Found::No(why)) => json!({ "at": "no", "why": why }),
            Err(e) => said(&e),
        }))
    }

    /// `item` for the page. One car's handling gets the GTA VI cars it can go on.
    fn g5_shown(&self, set: &Set, n: usize, item: &mut Item) -> Value {
        let mut takers = Vec::new();
        if let Source::Handling { meta, car: Some(car) } = &item.from {
            let all = safe(|| {
                let [b] = files(&set.dir, [meta])?;
                handling::takers(&gta5::text_of(&b, Path::new(meta))?, &game_handling(self.ctx, &self.game)?, car)
            });
            // a game that can't be read says why when it is added
            takers = all.unwrap_or_default();
            item.base = takers.first().cloned().unwrap_or_else(|| "banshee".into());
        }
        let mut v = item.json(n);
        if !takers.is_empty() {
            v["bases"] = json!(takers);
        }
        v
    }

    /// Adds what `body` asks for to the mods folder the page showed: all of it or nothing.
    pub(super) fn g5_add(&self, id: &str, shown: Option<&str>, replace: bool, body: &[u8], tools: &Tools) -> Result<Value> {
        let Some(set) = self.g5_get(id) else { return Ok(start()) };
        let _busy = set.take()?;
        if !matches!(set.at().as_str(), "found" | "failed") || !held(&set.added).is_empty() {
            return Ok(set.state());
        }
        set.stop.store(false, Ordering::SeqCst);
        let mut end = safe(|| self.g5_all(&set, shown, replace, body, tools)).unwrap_or_else(|e| said(&e));
        // what could not be taken out again: Try again does that first
        if end["at"] == "failed" {
            end["undo"] = json!(!held(&set.added).is_empty());
            let _ = std::fs::remove_dir_all(set.dir.join("work"));
        }
        Ok(set.say(end))
    }

    fn g5_all(&self, set: &Set, shown: Option<&str>, replace: bool, body: &[u8], tools: &Tools) -> Result<Value> {
        let asked: Vec<Value> = serde_json::from_slice(body).context("reading what to add")?;
        let items = held(&set.items).clone();
        let mut ns = BTreeSet::new();
        let mut wants = Vec::new();
        for a in &asked {
            let n = a["n"].as_u64().context("n: a number")? as usize;
            let item = items.get(n).filter(|i| i.why.is_none()).with_context(|| format!("there is nothing {n} to add"))?;
            ensure!(ns.insert(n), "{n} is there twice");
            wants.push(want(item, a)?);
        }
        ensure!(!wants.is_empty(), "nothing to add");
        self.launcher_known()?;
        let root = self.same_mods_root(shown)?;
        closed(&root)?;
        let maps = wants.iter().filter(|w| w.item.kind == "map").count();
        ensure!(maps < 2, Fail { why: "Only one map fits. Take the tick off the others.".into(), ..Fail::default() });
        if maps == 1 && !replace {
            if let Some(name) = in_the_way(&root)? {
                return Err(one_map(&name));
            }
        }
        room_for(&root, &wants)?;

        let of = wants.len();
        let step = |i: usize, w: &Want| Step { set, name: w.item.title.clone(), i: i + 1, of };
        let first = step(0, &wants[0]);
        first.on(0, None)?;
        self.g5_loader(shown, &root, tools.fetch)?;
        let peds = wants.iter().any(|w| w.item.kind == "ped");
        let own = if peds { self.g5_names(&|note| first.on(0, note))? } else { None };
        let ctx = own.as_ref().unwrap_or(self.ctx);

        // names nothing has: not an installed mod, a car in one, a ped made before or a car of the game
        let installed = mods::manifests(&root)?;
        let stay = installed.iter().filter(|m| !(maps == 1 && is_map(m)));
        let mut taken: BTreeSet<String> = stay.flat_map(|m| m["name"].as_str().into_iter().chain(newcar::cars_of(m))).map(str::to_lowercase).collect();
        if peds {
            let kept = kept_peds(tools.peds, &root);
            tidy_peds(&kept, &root)?;
            taken.insert(PEDS.into());
            if kept.exists() {
                taken.extend(newped::ready(&self.game, &kept)?);
            }
        }
        for w in &mut wants {
            let vehicle = matches!(w.item.from, Source::Vehicle { .. });
            let asked = std::mem::take(&mut w.name);
            for _ in 0..10 {
                let name = gta5mod::free(&asked, if vehicle { 15 } else { 24 }, &mut taken);
                if !vehicle || !(tools.cars)(ctx, &name)? {
                    w.name = name;
                    break;
                }
            }
            ensure!(!w.name.is_empty(), "every name like {asked} is taken");
        }

        let mut added = Vec::new();
        let mut kept = Vec::new();
        let done = wants.iter().enumerate().try_for_each(|(i, w)| {
            let (v, dir) = safe(|| self.g5_one(ctx, &root, shown, w, &step(i, w), replace, tools))?;
            added.push(v);
            if w.keep {
                // the mod is in the game: not getting the copy is no reason to take it out
                kept.push(keep(&dir, &w.name).map_err(|e| eprintln!("warning: {} was not kept: {e:#}", w.name)).ok());
            }
            // the last thing can't be stopped while it goes in, so it comes out
            set.cancelled()
        });
        if let Err(e) = done {
            if let Err(also) = safe(|| self.g5_back(ctx, set)) {
                let both = format!("{}\nTaking it out again: {}", crate::explain(&e), crate::explain(&also));
                return Err(fail(LEFT_IN, Some(crate::no_temp(both))));
            }
            return Err(e);
        }
        // Undo needs neither, and a map can be large
        for d in ["in", "work"] {
            let _ = std::fs::remove_dir_all(set.dir.join(d));
        }
        let menu = [root.join("ViceMenu.asi"), root.join("plugins").join("ViceMenu.asi")].iter().any(|p| p.is_file());
        Ok(json!({ "at": "done", "added": added, "menu": menu, "kept": kept, "title": null, "why": null, "details": null, "note": null, "undo": false, "replace": false }))
    }

    /// The mod loader in the mods folder, new enough for what is converted.
    fn g5_loader(&self, shown: Option<&str>, root: &Path, fetch: &dyn Fn() -> Result<Vec<u8>>) -> Result<()> {
        if !lacks_loader(root) {
            return Ok(());
        }
        let put = || {
            self.put_loader(shown, &[], fetch)?;
            // the one beside the program can be old
            if lacks_loader(root) {
                self.put_loader(shown, &fetch()?, fetch)?;
            }
            anyhow::Ok(())
        };
        put().map_err(|e| if crate::held(&e) || e.is::<Refused>() { e } else { fail(LOADER, Some(crate::explain(&e))) })
    }

    /// The game with the names of its files, when the window opened without them. The list is made if there is none.
    fn g5_names(&self, on: &dyn Fn(Option<&str>) -> Result<()>) -> Result<Option<Ctx>> {
        if self.ctx.names.len() > 0 {
            return Ok(None);
        }
        let load = || Names::load(self.names.clone().or_else(Names::default_path));
        let mut names = load()?;
        if names.len() == 0 {
            on(Some(NAMES))?;
            let running = || held(&self.jobs).iter().find(|j| j.kind == "names-build" && j.running()).cloned();
            let (job, mine) = match self.start_job("names-build", None, None) {
                Ok(v) => (self.job(v["id"].as_u64().context("no job")? as usize)?, true),
                Err(e) => (running().ok_or(e)?, false),
            };
            while job.running() {
                std::thread::sleep(Duration::from_millis(400));
                if let Err(e) = on(Some(NAMES)) {
                    if mine {
                        job.stop();
                    }
                    return Err(e);
                }
            }
            names = load()?;
            ensure!(names.len() > 0, "the names of the game's files could not be made: {}", held(&job.log).last().map_or("", String::as_str));
        }
        Ok(Some(Ctx { exe: vicerpf_core::exe::Exe::load(&self.exe)?, names, failed: Default::default(), json: false, plugins: Vec::new() }))
    }

    /// Converts, checks and installs one thing. Gives its line for the last screen and the folder with what was made.
    #[allow(clippy::too_many_arguments)]
    fn g5_one(&self, ctx: &Ctx, root: &Path, shown: Option<&str>, w: &Want, step: &Step, replace: bool, tools: &Tools) -> Result<(Value, PathBuf)> {
        step.on(1, None)?;
        let made = (tools.make)(ctx, &step.set.dir, root, w)?;
        step.on(2, None)?;
        let (_, report) = modpack::check_report(ctx, &self.game, &made.package, Some(root))?;
        if !report.errors.is_empty() {
            return Err(fail(GENERIC, Some(crate::no_temp(report.errors.join("\n")))));
        }
        step.on(3, None)?;
        let _held = held(&self.install);
        self.not_closing()?;
        self.launcher_known()?;
        ensure!(self.same_mods_root(shown)? == root, Refused("The launcher was changed. Press Try again.".into()));
        closed(root)?;
        let mut dir = made.dir.clone();
        let added = match &w.item.from {
            Source::Ped { .. } => {
                let kept = kept_peds(tools.peds, root);
                if kept.exists() {
                    newped::in_place_of(&made.dir, &kept, || newped::put_in(ctx, &self.game, &kept, root))?;
                } else {
                    mods::patiently(|| std::fs::rename(&made.dir, &kept)).with_context(|| format!("writing {}", kept.display()))?;
                    newped::put_in(ctx, &self.game, &kept, root).inspect_err(|_| drop(std::fs::remove_dir_all(&kept)))?;
                }
                dir = kept.clone();
                Added::Ped { name: made.name.clone(), kept }
            }
            Source::Map { .. } => {
                let pack = made.pack.as_deref().context("the map has no pack")?;
                let old = self.g5_old(step.set, root)?;
                if let Some(o) = &old {
                    let name = o.name.as_deref().unwrap_or("v.rpf");
                    if !replace {
                        return Err(one_map(name));
                    }
                    self.g5_take_map(ctx, root, o.name.as_deref())?;
                }
                let put = newped::with_pack(pack, &root.join(PACK), || mods::install_from(ctx, &self.game, root, &made.package, false).map(drop));
                if let Err(e) = put {
                    if let Some(o) = &old {
                        self.g5_put_old(ctx, root, o).with_context(|| format!("putting the map before it back, after: {e:#}"))?;
                    }
                    return Err(e);
                }
                Added::Map { name: made.name.clone(), old }
            }
            Source::Vehicle { .. } | Source::Handling { .. } => {
                mods::install(ctx, &self.game, root, &made.package, false)?;
                Added::Mod { name: made.name.clone() }
            }
        };
        held(&step.set.added).push((root.to_path_buf(), added));
        let go = (w.item.kind == "map").then(|| beside(w.at));
        Ok((json!({ "kind": w.item.kind, "title": w.item.title, "name": made.name, "base": w.base, "differs": differs(w), "go": go }), dir))
    }

    /// The converted map in the mods folder, copied so that it can go back.
    fn g5_old(&self, set: &Set, root: &Path) -> Result<Option<Old>> {
        let pack = root.join(PACK);
        if !pack.is_file() {
            return Ok(None);
        }
        let dir = (0..).map(|n| set.dir.join(format!("old-{n}"))).find(|p| !p.exists()).unwrap();
        std::fs::create_dir_all(&dir).with_context(|| format!("making {}", dir.display()))?;
        let copy = dir.join("v.rpf");
        std::fs::copy(&pack, &copy).with_context(|| format!("copying {}", pack.display()))?;
        let mut old = Old { name: None, package: None, pack: copy };
        if let Some(m) = mods::manifests(root)?.into_iter().find(is_map) {
            let name = m["name"].as_str().unwrap_or_default().to_string();
            let package = dir.join("package");
            copy_dir(&root.join("vicerpf").join("packages").join(&name), &package)?;
            std::fs::write(package.join("vicerpf-mod.json"), serde_json::to_vec_pretty(&m)?)?;
            old.name = Some(name);
            old.package = Some(package);
        }
        Ok(Some(old))
    }

    fn g5_put_old(&self, ctx: &Ctx, root: &Path, old: &Old) -> Result<()> {
        newped::with_pack(&old.pack, &root.join(PACK), || old.package.as_ref().map_or(Ok(()), |p| mods::install_from(ctx, &self.game, root, p, false).map(drop)))
    }

    /// Takes the map `name` out, its pack and its mod. When that fails, both stay.
    fn g5_take_map(&self, ctx: &Ctx, root: &Path, name: Option<&str>) -> Result<()> {
        let there = name.map(|n| listed(root, n)).transpose()?.unwrap_or(false);
        let out = || if there { mods::uninstall(ctx, &self.game, root, name.unwrap_or_default()).map(drop) } else { Ok(()) };
        let pack = root.join(PACK);
        if !pack.is_file() {
            return out();
        }
        newped::away(&pack, out)?;
        // only empty folders go, the deepest first
        for d in pack.ancestors().skip(1).take(2) {
            let _ = std::fs::remove_dir(d);
        }
        Ok(())
    }

    /// Takes one thing out of the mods folder. One that was uninstalled since is out already.
    fn g5_out(&self, ctx: &Ctx, root: &Path, a: &Added) -> Result<()> {
        match a {
            Added::Mod { name } => {
                if listed(root, name)? {
                    mods::uninstall(ctx, &self.game, root, name)?;
                }
                Ok(())
            }
            Added::Ped { name, kept } => {
                if mods::with_peds(root)?.iter().any(|w| w.name.eq_ignore_ascii_case(PEDS)) {
                    newped::take_out(ctx, &self.game, kept, root, name)
                } else if kept.exists() {
                    std::fs::remove_dir_all(kept).with_context(|| format!("removing {}", kept.display()))
                } else {
                    Ok(())
                }
            }
            Added::Map { name, old } => {
                self.g5_take_map(ctx, root, Some(name))?;
                old.as_ref().map_or(Ok(()), |o| self.g5_put_old(ctx, root, o))
            }
        }
    }

    /// Takes out all that `set` added, the last thing first.
    fn g5_back(&self, ctx: &Ctx, set: &Set) -> Result<()> {
        let _held = held(&self.install);
        loop {
            let last = held(&set.added).last().cloned();
            let Some((root, a)) = last else { return Ok(()) };
            self.g5_out(ctx, &root, &a)?;
            held(&set.added).pop();
        }
    }

    pub(super) fn g5_undo(&self, id: &str) -> Result<Value> {
        let Some(set) = self.g5_get(id) else { return Ok(start()) };
        let _busy = set.take()?;
        let added = held(&set.added).clone();
        if added.is_empty() {
            // cancelled or failed before anything was in, or taken out already
            return Ok(if set.at() == "done" { set.say(start()) } else { set.state() });
        }
        set.stop.store(false, Ordering::SeqCst);
        let out = safe(|| {
            added.iter().try_for_each(|(root, _)| closed(root))?;
            let own = if added.iter().any(|a| matches!(a.1, Added::Ped { .. })) { self.g5_names(&|_| Ok(()))? } else { None };
            self.g5_back(own.as_ref().unwrap_or(self.ctx), &set)
        });
        Ok(set.say(match out {
            Ok(()) => start(),
            Err(e) => {
                let mut v = said(&e);
                v["title"] = json!(NOT_OUT);
                if v["why"] == GENERIC {
                    v["why"] = json!(LEFT_IN);
                }
                v["undo"] = json!(true);
                v
            }
        }))
    }
}

/// Whether a mod `name` is installed.
fn listed(root: &Path, name: &str) -> Result<bool> {
    Ok(mods::manifests(root)?.iter().any(|m| m["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name))))
}

/// The name of the converted map that is in the mods folder.
fn in_the_way(root: &Path) -> Result<Option<String>> {
    if !root.join(PACK).is_file() {
        return Ok(None);
    }
    let m = mods::manifests(root)?.into_iter().find(is_map);
    Ok(Some(m.and_then(|m| Some(m["name"].as_str()?.to_string())).unwrap_or_else(|| "v.rpf".into())))
}

fn one_map(name: &str) -> anyhow::Error {
    Fail { why: format!("You have a converted map in already: {name}. Only one fits."), replace: true, ..Fail::default() }.into()
}
