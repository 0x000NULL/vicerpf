//! `vicerpf gui`: a desktop browser for the package, made of a page (gui.html) and a JSON API served
//! on 127.0.0.1, shown in a native window (the system WebView, through wry) on Windows and macOS and
//! in the web browser elsewhere.
//!
//! Browse archives (nested ones as folders) and the texture stores beside them (`data/ttdb/**/*.ttpf`,
//! shown as their textures), search, preview (text, hex, text tables, PSIN as XML, textures, audio),
//! extract (buttons, or drag an entry out of the window), replace (drop a file on an entry, a texture
//! or a sound: the converted forms of `mod pack`), and build the changes into a mod installed for the
//! mod loader (`mods.rs`).
//!
//! API: GET /api/ls?p= (a folder's children), /api/find?q=, /api/info?p= (what the entry is and its
//! previews), /api/raw?p=, /api/text?p= (table JSON, PSIN XML, or the text), /api/tex?p=&i= (PNG; with
//! &staged=1 the staged replacement, a staged DDS's level 0), /api/audio?p=&i= (Ogg Opus, or WAV for a PCM sound), /api/staged,
//! /api/loader (why the mod loader is missing, or null, and whether it lies beside the program); POST
//! /api/stage?p=&as= (body: the file), /api/unstage?f=, /api/loader (copy it),
//! /api/build?name=.

use crate::dav::{pct_decode, Node, Tree};
use crate::{awc, convert, mods, modpack, texttable, texture, ttpf, Ctx};
use anyhow::{bail, ensure, Context, Result};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const PAGE: &str = include_str!("gui.html");

/// The tree's archive number of a texture store; its entry number is its place in `App::stores`.
const STORE: usize = usize::MAX;

struct App<'a> {
    ctx: &'a Ctx,
    game: PathBuf,
    tree: Tree,
    /// staged changes, laid out as a mod folder
    work: PathBuf,
    mods_root: PathBuf,
    dict: HashMap<u32, String>,
    cache: Mutex<Vec<((usize, usize), Arc<Vec<u8>>)>>,
    /// the texture stores of the game folder, and the one whose tables were read last
    stores: Vec<PathBuf>,
    store: Mutex<Option<(usize, Arc<ttpf::Store>)>>,
}

struct Reply {
    status: &'static str,
    kind: &'static str,
    body: Vec<u8>,
    name: Option<String>,
}

fn ok_json(v: Value) -> Result<Reply> {
    Ok(Reply { status: "200 OK", kind: "application/json", body: v.to_string().into_bytes(), name: None })
}

fn query(target: &str) -> HashMap<String, String> {
    let q = target.split_once('?').map_or("", |(_, q)| q);
    q.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (k.to_string(), pct_decode(&v.replace('+', " ")))).collect()
}

impl App<'_> {
    fn file(&self, p: &str) -> Result<(usize, usize)> {
        match self.tree.find(p).map(|n| &self.tree.nodes[n]) {
            Some(Node::File { archive, entry, .. }) => Ok((*archive, *entry)),
            _ => bail!("{p}: not an entry"),
        }
    }

    /// The texture store `p` is, if it is one.
    fn store(&self, p: &str) -> Result<Option<Arc<ttpf::Store>>> {
        let (a, i) = self.file(p)?;
        if a != STORE {
            return Ok(None);
        }
        let mut last = self.store.lock().unwrap();
        if let Some((j, st)) = &*last {
            if *j == i {
                return Ok(Some(st.clone()));
            }
        }
        let st = Arc::new(ttpf::Store::open(&self.stores[i])?);
        *last = Some((i, st.clone()));
        Ok(Some(st))
    }

    fn bytes(&self, p: &str) -> Result<Arc<Vec<u8>>> {
        let k = self.file(p)?;
        ensure!(k.0 != STORE, "{p} is a texture store: its textures are shown, and extracted as PNG");
        if let Some((_, d)) = self.cache.lock().unwrap().iter().find(|(c, _)| *c == k) {
            return Ok(d.clone());
        }
        let (a, e) = self.tree.entry(k.0, k.1);
        let d = Arc::new(a.read(&self.ctx.exe, e)?);
        let mut c = self.cache.lock().unwrap();
        c.push((k, d.clone()));
        if c.len() > 6 {
            c.remove(0);
        }
        Ok(d)
    }

    fn virt(&self, p: &str) -> Result<u64> {
        let (a, e) = self.file(p)?;
        Ok(self.tree.entry(a, e).1.virt)
    }

    fn ls(&self, p: &str) -> Result<Value> {
        let n = self.tree.find(p).context("no such folder")?;
        let Node::Dir(c) = &self.tree.nodes[n] else { bail!("{p} is an entry") };
        let items: Vec<Value> = c
            .iter()
            .map(|(k, &v)| match &self.tree.nodes[v] {
                Node::Dir(c) => json!({ "name": k, "dir": true, "n": c.len() }),
                Node::File { size, archive, .. } => json!({ "name": k, "dir": false, "size": size, "store": *archive == STORE }),
            })
            .collect();
        Ok(json!(items))
    }

    fn find(&self, q: &str) -> Value {
        let q = q.to_ascii_lowercase();
        let mut out = Vec::new();
        let mut stack = vec![(0usize, String::new())];
        while let Some((n, path)) = stack.pop() {
            if let Node::Dir(c) = &self.tree.nodes[n] {
                for (k, &v) in c {
                    let p = format!("{path}/{k}");
                    if k.to_ascii_lowercase().contains(&q) && out.len() < 500 {
                        out.push(json!({ "path": p, "dir": matches!(self.tree.nodes[v], Node::Dir(_)), "store": matches!(self.tree.nodes[v], Node::File { archive: STORE, .. }) }));
                    }
                    if matches!(self.tree.nodes[v], Node::Dir(_)) {
                        stack.push((v, p));
                    }
                }
            }
        }
        json!(out)
    }

    fn info(&self, p: &str) -> Result<Value> {
        if let Some(st) = self.store(p)? {
            let size = std::fs::metadata(&st.path)?.len();
            let name = |h: u64| self.ctx.names.get(h).map(crate::safe).unwrap_or_else(|| format!("{h:016x}"));
            let textures: Vec<Value> = st.textures.iter().enumerate().map(|(i, t)| json!({ "i": i, "name": name(t.hash), "file": name(t.hash), "w": t.width, "h": t.height, "dxgi": t.dxgi, "levels": t.mips })).collect();
            return Ok(json!({ "path": p, "size": size, "kind": "textures", "what": "texture store", "textures": textures }));
        }
        let d = self.bytes(p)?;
        let mut v = json!({ "path": p, "size": d.len() });
        let kind = if d.starts_with(b"PSIN") || convert::pso_resource(&d) {
            "psin"
        } else if texttable::is_table(&d) {
            "table"
        } else if p.ends_with(&self.ctx.exe.platform.ext("td")) && self.virt(p)? > 0 {
            let texs = texture::dictionary(self.ctx.exe.platform, &d, self.virt(p)? as usize)?;
            v["textures"] = texs.iter().enumerate().map(|(i, t)| json!({ "i": i, "name": t.name, "file": crate::safe(&t.name), "w": t.width, "h": t.height, "dxgi": t.format.dxgi, "levels": t.levels })).collect();
            "textures"
        } else if d.starts_with(b"ADAT") {
            let ss = awc::streams(&d)?;
            v["streams"] = ss.iter().enumerate().map(|(i, s)| json!({ "i": i, "hash": format!("{:08x}", s.hash), "samples": s.samples, "codec": s.codec, "rate": s.rate, "packets": s.packets.len(), "music": s.src.is_none(), "n": ss.len() })).collect();
            "audio"
        } else if std::str::from_utf8(&d[..d.len().min(4096)]).is_ok_and(|s| !s.contains('\0')) && !d.is_empty() {
            "text"
        } else {
            "binary"
        };
        v["kind"] = kind.into();
        Ok(v)
    }

    fn text(&self, p: &str) -> Result<Reply> {
        let d = self.bytes(p)?;
        let lookup = |h: u32| self.dict.get(&h).cloned();
        let dict = crate::psin::Dict(&lookup);
        let (body, kind) = if d.starts_with(b"PSIN") {
            (convert::psin_xml(&d, &dict)?.into_bytes(), "application/xml")
        } else if convert::pso_resource(&d) {
            (crate::pso::to_xml(&d, self.virt(p)?, &dict)?.context("its data does not decode")?.into_bytes(), "application/xml")
        } else if texttable::is_table(&d) {
            let list = texttable::entries(&d)?.unwrap_or_default();
            let map: serde_json::Map<String, Value> = list.into_iter().map(|(k, v)| (lookup(k).unwrap_or_else(|| format!("0x{k:08X}")), v.into())).collect();
            (serde_json::to_vec_pretty(&map)?, "application/json")
        } else {
            (d.to_vec(), "text/plain; charset=utf-8")
        };
        Ok(Reply { status: "200 OK", kind, body, name: None })
    }

    fn tex(&self, p: &str, i: usize, staged: bool) -> Result<Reply> {
        if let Some(st) = self.store(p)? {
            let t = st.textures.get(i).context("no such texture")?;
            let stem = self.ctx.names.get(t.hash).map(crate::safe).unwrap_or_else(|| format!("{:016x}", t.hash));
            let png = if staged { self.staged_png(p, &stem, || Ok(st.texture(t)?.0))? } else { st.png(t)? };
            return Ok(Reply { status: "200 OK", kind: "image/png", body: png, name: Some(format!("{stem}.png")) });
        }
        let d = self.bytes(p)?;
        let texs = texture::dictionary(self.ctx.exe.platform, &d, self.virt(p)? as usize)?;
        let t = texs.get(i).context("no such texture")?;
        let stem = crate::safe(&t.name);
        // the card shows the staged replacement (what the mod will hold); its PNG button gets the game's own
        let png = if staged { self.staged_png(p, &stem, || Ok(texture::Texture { data: Vec::new(), name: t.name.clone(), ..*t }))? } else { texture::png(t, &texture::level0(t)?)? };
        Ok(Reply { status: "200 OK", kind: "image/png", body: png, name: Some(format!("{stem}.png")) })
    }

    /// The PNG staged for texture `stem` of `p`, or the level 0 of the DDS staged for it (`t`: the texture).
    fn staged_png(&self, p: &str, stem: &str, t: impl FnOnce() -> Result<texture::Texture>) -> Result<Vec<u8>> {
        ensure!(!stem.contains("..") && !stem.contains(['/', '\\']), "bad name");
        let dir = self.work.join(p.trim_start_matches('/'));
        match std::fs::read(dir.join(format!("{stem}.png"))) {
            Ok(png) => Ok(png),
            Err(_) => {
                let t = t()?;
                texture::png(&t, &texture::read_dds(&t, &std::fs::read(dir.join(format!("{stem}.dds")))?)?[0])
            }
        }
    }

    /// Texture `stem` of `p` (a dictionary or a store), with its bytes.
    fn texture(&self, p: &str, stem: &str) -> Result<texture::Texture> {
        if let Some(st) = self.store(p)? {
            return Ok(st.texture(st.find(stem).with_context(|| format!("{p} has no texture {stem}"))?)?.0);
        }
        let texs = texture::dictionary(self.ctx.exe.platform, &self.bytes(p)?, self.virt(p)? as usize)?;
        texs.into_iter().find(|t| crate::safe(&t.name) == stem).with_context(|| format!("{p} has no texture {stem}"))
    }

    fn audio(&self, p: &str, i: usize) -> Result<Reply> {
        let d = self.bytes(p)?;
        let ss = awc::streams(&d)?;
        let s = ss.get(i).context("no such stream")?;
        let (kind, body, ext) = if s.codec == 0x00 { ("audio/wav", awc::wav(s)?, "wav") } else { ("audio/ogg", awc::ogg_opus(s)?, "opus") };
        Ok(Reply { status: "200 OK", kind, body, name: Some(format!("{i:03}_{:08x}.{ext}", s.hash)) })
    }

    /// Where a dropped file goes in the mod folder: the entry's path, plus `.json`/`.opus`/`.wav` for a
    /// converted form of the whole entry, or `/<file>` for a texture or one of several sounds.
    fn stage(&self, p: &str, as_: &str, body: &[u8]) -> Result<Value> {
        let (a, _) = self.file(p)?;
        ensure!(a != STORE || as_.ends_with(".png") || as_.ends_with(".dds"), "a texture store is not replaced whole: give a PNG or a DDS to one of its textures");
        ensure!(!as_.contains("..") && !as_.contains('\\'), "bad name");
        converted_form(as_, body, || Ok(self.bytes(p)?.starts_with(PNG)))?;
        // a texture's DDS is taken as it is: it must have the texture's own size and format
        if let Some(stem) = as_.strip_prefix('/').and_then(|s| s.strip_suffix(".dds")) {
            texture::read_dds(&self.texture(p, stem)?, body)?;
        }
        let rel = format!("{}{as_}", p.trim_start_matches('/'));
        let to = self.work.join(&rel);
        std::fs::create_dir_all(to.parent().unwrap())?;
        // a texture's PNG and DDS replace each other: the build refuses both
        for (a, b) in [(".png", ".dds"), (".dds", ".png")] {
            if let Some(stem) = rel.strip_suffix(a) {
                let _ = std::fs::remove_file(self.work.join(format!("{stem}{b}")));
            }
        }
        std::fs::write(&to, body).with_context(|| format!("writing {}", to.display()))?;
        self.staged()
    }

    fn staged(&self) -> Result<Value> {
        let files = if self.work.is_dir() { modpack::files(&self.work)? } else { Vec::new() };
        Ok(json!(files.into_iter().map(|f| f.0).filter(|f| f != mods::MANIFEST).collect::<Vec<_>>()))
    }

    fn unstage(&self, f: &str) -> Result<Value> {
        ensure!(!f.contains(".."), "bad name");
        let p = self.work.join(f);
        if p.is_file() {
            std::fs::remove_file(&p)?;
        }
        self.staged()
    }

    fn build(&self, name: &str) -> Result<Value> {
        let build = mods::game_build(&self.game)?;
        mods::init(&self.work, name, "1.0", "", "made in vicerpf gui", &build)?;
        if let Err(e) = mods::install(self.ctx, &self.game, &self.mods_root, &self.work, false) {
            // a mod whose archives cannot be built stays installed and fails every later build too, and the window has no way to remove it;
            // an install that failed before it registered the mod changed nothing, and an earlier mod of that name stays
            if e.is::<mods::NotBuilt>() {
                let _ = mods::uninstall(self.ctx, &self.game, &self.mods_root, name);
            }
            return Err(e);
        }
        // the page shows the warning: nobody reads the console of a window they double-clicked
        Ok(json!({ "installed": name, "mods": self.mods_root, "warning": mods::loader_missing(&self.mods_root) }))
    }

    /// Why the loader is missing (or null) and whether the page may offer to copy it from beside the program.
    fn loader(&self) -> Value {
        json!({ "warning": mods::loader_missing(&self.mods_root), "beside": mods::loader_beside().is_some() })
    }

    fn route(&self, method: &str, target: &str, body: &[u8]) -> Result<Reply> {
        let q = query(target);
        let p = q.get("p").map(String::as_str).unwrap_or("/");
        let i = || q.get("i").and_then(|i| i.parse().ok()).context("i: a number");
        match (method, target.split('?').next().unwrap_or("")) {
            ("GET", "/") => Ok(Reply { status: "200 OK", kind: "text/html; charset=utf-8", body: PAGE.as_bytes().to_vec(), name: None }),
            ("GET", "/api/ls") => ok_json(self.ls(p)?),
            ("GET", "/api/find") => ok_json(self.find(q.get("q").map(String::as_str).unwrap_or(""))),
            ("GET", "/api/info") => ok_json(self.info(p)?),
            ("GET", "/api/raw") => Ok(Reply { status: "200 OK", kind: "application/octet-stream", body: self.bytes(p)?.to_vec(), name: Some(p.rsplit('/').next().unwrap_or("entry").to_string()) }),
            ("GET", "/api/text") => self.text(p),
            ("GET", "/api/tex") => self.tex(p, i()?, q.contains_key("staged")),
            ("GET", "/api/audio") => self.audio(p, i()?),
            ("GET", "/api/staged") => ok_json(self.staged()?),
            ("GET", "/api/loader") => ok_json(self.loader()),
            ("POST", "/api/loader") => {
                mods::install_loader(&self.mods_root, &mods::loader_beside().context("the loader is not beside the program")?)?;
                ok_json(self.loader())
            }
            ("GET", "/api/refs") => {
                // entries that mention this one (refs index; empty when there is none)
                let mut out = Vec::new();
                let users: Vec<String> = match crate::refs::query(self.ctx, &self.game, p.trim_start_matches('/'), false, &mut out) {
                    Ok(()) => String::from_utf8_lossy(&out).lines().filter_map(|l| l.strip_prefix("used by  ")).map(|l| l.rsplit_once("  (").map_or(l, |x| x.0).to_string()).collect(),
                    Err(_) => Vec::new(),
                };
                ok_json(json!(users))
            }
            ("POST", "/api/stage") => ok_json(self.stage(p, q.get("as").map(String::as_str).unwrap_or(""), body)?),
            ("POST", "/api/unstage") => ok_json(self.unstage(q.get("f").map(String::as_str).unwrap_or(""))?),
            ("POST", "/api/build") => ok_json(self.build(q.get("name").map(String::as_str).filter(|n| !n.is_empty()).unwrap_or("gui-mod"))?),
            _ => Ok(Reply { status: "404 Not Found", kind: "text/plain", body: b"not found".to_vec(), name: None }),
        }
    }

    fn handle(&self, s: TcpStream) -> Result<()> {
        let mut r = BufReader::new(s.try_clone()?);
        let mut s = s;
        loop {
            let mut line = String::new();
            if r.read_line(&mut line)? == 0 {
                return Ok(());
            }
            let mut parts = line.split_whitespace();
            let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("/").to_string());
            let mut headers = HashMap::new();
            loop {
                let mut h = String::new();
                if r.read_line(&mut h)? == 0 || h.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
                }
            }
            let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
            ensure!(len <= 1 << 30, "request too large");
            let mut body = vec![0; len];
            r.read_exact(&mut body)?;
            // only this page may call the API: a page elsewhere sends its own Origin
            let foreign = headers.get("origin").is_some_and(|o| !o.starts_with("http://127.0.0.1:"));
            let reply = if foreign {
                Ok(Reply { status: "403 Forbidden", kind: "text/plain", body: b"forbidden".to_vec(), name: None })
            } else {
                self.route(&method, &target, &body)
            };
            let reply = reply.unwrap_or_else(|e| Reply { status: "500 Internal Server Error", kind: "text/plain; charset=utf-8", body: format!("{e:#}").into_bytes(), name: None });
            let mut h = format!("HTTP/1.1 {}\r\nServer: vicerpf\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n", reply.status, reply.kind, reply.body.len());
            if let Some(n) = &reply.name {
                h.push_str(&format!("Content-Disposition: inline; filename=\"{}\"\r\n", n.replace('"', "")));
            }
            h.push_str("\r\n");
            s.write_all(h.as_bytes())?;
            s.write_all(&reply.body)?;
        }
    }
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// A texture is replaced by a PNG or DDS file and a sound by an Ogg file (a PCM sound by a WAV file): anything else dropped there would
/// fail only at the build, so it is refused when staged, by its first bytes. A PNG for a whole entry is refused too, unless the
/// entry is a PNG itself (`entry_is_png` is asked only then): it would make a texture dictionary a picture.
fn converted_form(as_: &str, body: &[u8], entry_is_png: impl FnOnce() -> Result<bool>) -> Result<()> {
    if as_.ends_with(".png") {
        ensure!(body.starts_with(PNG), "a texture is replaced by a PNG file, and this is not one");
    } else if as_.ends_with(".dds") {
        ensure!(body.starts_with(b"DDS "), "a texture is replaced by a DDS file, and this is not one");
    } else if as_.is_empty() && body.starts_with(PNG) {
        ensure!(entry_is_png()?, "a PNG replaces one texture: drop it on that texture's picture in its texture dictionary, not on the entry");
    } else if as_.ends_with(".opus") {
        ensure!(body.starts_with(b"OggS"), "a sound is replaced by an Ogg Opus file, and this is not one");
    } else if as_.ends_with(".wav") {
        ensure!(body.starts_with(b"RIFF"), "a PCM sound is replaced by a WAV file, and this is not one");
    }
    Ok(())
}

/// How the page is shown.
#[derive(Clone, Copy, PartialEq)]
pub enum Open {
    Window,
    Browser,
    No,
}

pub fn run(ctx: &Ctx, game: &Path, exe: &Path, work: Option<PathBuf>, mods_root: PathBuf, open: Open) -> Result<()> {
    eprintln!("reading the archives of {} ...", game.display());
    let mut tree = Tree::build(ctx, game)?;
    // the texture stores, at their paths in the game folder
    let mut stores = Vec::new();
    let mut dirs = vec![game.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for p in std::fs::read_dir(&d)?.flatten().map(|e| e.path()) {
            if p.is_dir() {
                dirs.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("ttpf")) {
                let rel = p.strip_prefix(game).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                tree.add(&rel, STORE, stores.len(), p.metadata()?.len());
                stores.push(p);
            }
        }
    }
    let work = match work {
        Some(w) => w,
        None => std::env::var_os("LOCALAPPDATA").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share"))).context("no data folder: give --work")?.join("vicerpf").join("gui-work"),
    };
    let app = App { ctx, game: game.to_path_buf(), tree, work, mods_root, dict: convert::joaat_names(exe)?, cache: Mutex::new(Vec::new()), stores, store: Mutex::new(None) };
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let url = format!("http://127.0.0.1:{}/", listener.local_addr()?.port());
    println!("vicerpf gui at {url} (staged changes in {})", app.work.display());
    std::thread::scope(|scope| -> Result<()> {
        let app = &app;
        scope.spawn(move || {
            for s in listener.incoming().flatten() {
                scope.spawn(move || app.handle(s));
            }
        });
        match open {
            Open::Window => window(&url),
            Open::Browser => open_browser(&url),
            Open::No => {
                println!("Ctrl+C stops");
                loop {
                    std::thread::park();
                }
            }
        }
    })
}

#[cfg(any(windows, target_os = "macos"))]
fn window(url: &str) -> Result<()> {
    use tao::event::{Event, WindowEvent};
    use tao::event_loop::{ControlFlow, EventLoop};
    let event_loop = EventLoop::new();
    let window = tao::window::WindowBuilder::new().with_title("vicerpf").with_inner_size(tao::dpi::LogicalSize::new(1400.0, 900.0)).build(&event_loop)?;
    let _view = wry::WebViewBuilder::new().with_url(url).build(&window)?;
    // started with no arguments is the double click (main's desktop_folder): its console has shown the
    // reading of the archives and goes out of the way now. It is hidden, not freed, so what the program
    // prints still has somewhere to go. Windows Terminal (the default terminal of Windows 11) ignores
    // SW_HIDE for its window and only minimizes it (checked with Terminal 1.25), so both are asked for.
    #[cfg(windows)]
    if std::env::args_os().len() == 1 {
        #[link(name = "kernel32")]
        extern "system" {
            fn GetConsoleWindow() -> *mut std::ffi::c_void;
        }
        #[link(name = "user32")]
        extern "system" {
            fn ShowWindow(window: *mut std::ffi::c_void, show: i32) -> i32;
        }
        unsafe {
            let console = GetConsoleWindow();
            ShowWindow(console, 6); // SW_MINIMIZE
            ShowWindow(console, 0); // SW_HIDE
        }
    }
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            std::process::exit(0);
        }
    })
}

#[cfg(not(any(windows, target_os = "macos")))]
fn window(url: &str) -> Result<()> {
    open_browser(url)
}

fn open_browser(url: &str) -> Result<()> {
    let cmd = if cfg!(windows) { ("cmd", vec!["/C", "start", "", url]) } else if cfg!(target_os = "macos") { ("open", vec![url]) } else { ("xdg-open", vec![url]) };
    let _ = std::process::Command::new(cmd.0).args(cmd.1).status();
    println!("Ctrl+C stops");
    loop {
        std::thread::park();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file staged for a texture must be a PNG and one for a sound an Ogg file; a whole entry takes anything.
    #[test]
    fn a_texture_takes_a_png_and_a_sound_an_ogg_file() {
        let no = || Ok(false);
        assert!(converted_form("/a.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", no).is_ok());
        assert!(converted_form("/a.png", b"\xff\xd8\xff\xe0\0\x10JFIF", no).is_err());
        assert!(converted_form("/a.dds", b"DDS |\0\0\0", no).is_ok() && converted_form("/a.dds", b"\x89PNG\r\n\x1a\n", no).is_err());
        assert!(converted_form(".opus", b"OggS\0\x02", no).is_ok());
        assert!(converted_form("/000_0badf00d.opus", b"RIFF\0\0\0\0WAVE", no).is_err());
        assert!(converted_form("", b"anything", no).is_ok());
        // a PNG for a whole entry would make a texture dictionary a picture: refused, unless the entry is a PNG
        assert!(converted_form("", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", no).is_err());
        assert!(converted_form("", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", || Ok(true)).is_ok());
    }
}
