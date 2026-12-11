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
//! /api/loader (why the mod loader is missing, or null, and whether it lies beside the program), /api/mods (the installed
//! mods); POST /api/stage?p=&as= (body: the file), /api/unstage?f=, /api/loader (copy it from beside the program, or the file
//! in the body), /api/build?name=, /api/uninstall?name=.
//!
//! Only this page may call the API: the page is served with a token made at start, every /api/ request carries it
//! (`&t=`), the Host must be this server's own address and an Origin its own page. All of that is checked, and the
//! length a route takes is capped, before a body is read.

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
    /// the port served on, the token of this run, and the page with the token in it
    port: u16,
    token: String,
    page: String,
    /// held while the installed mods change: two deploys at once would rebuild the same archives
    install: Mutex<()>,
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
        let dir = under(&self.work, p.trim_start_matches('/'))?;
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
        // what is wrong with the request (no such entry, a file of the wrong form or size) is the caller's: 400
        self.check_stage(p, as_, body).map_err(|e| anyhow::Error::new(Refused(crate::explain(&e))))?;
        let rel = format!("{}{as_}", p.trim_start_matches('/'));
        let to = under(&self.work, &rel)?;
        std::fs::create_dir_all(to.parent().unwrap())?;
        // a texture's PNG and DDS replace each other: the build refuses both
        for (a, b) in [(".png", ".dds"), (".dds", ".png")] {
            if let Some(stem) = rel.strip_suffix(a) {
                let _ = std::fs::remove_file(self.work.join(format!("{stem}{b}")));
            }
        }
        // a link in the work folder is replaced, not written through to the file it names
        let _ = std::fs::remove_file(&to);
        std::fs::write(&to, body).with_context(|| format!("writing {}", to.display()))?;
        self.staged()
    }

    /// Whether `body` may be staged for `p` as `as_`: an entry of the package, in a form it takes.
    fn check_stage(&self, p: &str, as_: &str, body: &[u8]) -> Result<()> {
        let (a, e) = self.file(p)?;
        ensure!(a != STORE || as_.ends_with(".png") || as_.ends_with(".dds"), "a texture store is not replaced whole: give a PNG or a DDS to one of its textures");
        converted_form(as_, body, || Ok(self.bytes(p)?.starts_with(PNG) || self.bytes(p)?.starts_with(DDS)))?;
        // a texture takes an image of its own size: a DDS also of its own format, as it is (a PNG is encoded)
        if let Some((stem, dds)) = as_.strip_prefix('/').and_then(|s| s.strip_suffix(".dds").map(|s| (s, true)).or_else(|| s.strip_suffix(".png").map(|s| (s, false)))) {
            let t = self.texture(p, stem)?;
            if dds {
                texture::read_dds(&t, body)?;
            } else {
                let img = texture::read_png(body)?;
                ensure!((img.width, img.height) == (t.width, t.height), "the image is {}x{}, and texture {} takes {}x{}: give a PNG of exactly that size", img.width, img.height, t.name, t.width, t.height);
            }
        }
        // a whole file for an entry is judged as `mod check` judges it
        if as_.is_empty() {
            let (arch, ent) = self.tree.entry(a, e);
            let mut r = modpack::Report::default();
            modpack::check_raw(self.ctx, arch, ent, body, p.trim_start_matches('/'), &mut r);
            if let Some(first) = r.errors.first() {
                let hint = if first.ends_with("the file holds none") { ": give a texture dictionary file, or drop a PNG or DDS on one texture's picture" } else { "" };
                bail!("{first}{hint}");
            }
        }
        Ok(())
    }

    fn staged(&self) -> Result<Value> {
        let files = if self.work.is_dir() { modpack::files(&self.work)? } else { Vec::new() };
        Ok(json!(files.into_iter().map(|f| f.0).filter(|f| f != mods::MANIFEST).collect::<Vec<_>>()))
    }

    fn unstage(&self, f: &str) -> Result<Value> {
        let p = under(&self.work, f)?;
        if p.is_file() {
            std::fs::remove_file(&p)?;
        }
        self.staged()
    }

    fn build(&self, name: &str) -> Result<Value> {
        let _held = self.install.lock().unwrap_or_else(|e| e.into_inner());
        // the manager's rule, so that the window and `mod install` refuse the same names
        mods::check_name(name).with_context(|| format!("{name:?}: a mod name is a plain folder name"))?;
        let build = mods::game_build(&self.game)?;
        mods::init(&self.work, name, "1.0", "", "made in vicerpf gui", &build)?;
        // a failed install leaves the mods folder as it was (an earlier mod of that name stays): nothing to undo
        mods::install(self.ctx, &self.game, &self.mods_root, &self.work, false)?;
        // the page shows the warning: nobody reads the console of a window they double-clicked
        Ok(json!({ "installed": name, "mods": self.mods_root, "warning": mods::loader_missing(&self.mods_root) }))
    }

    /// The installed mods (the manager's `mod list`), and the folder they are in.
    fn mods(&self) -> Result<Value> {
        let list: Vec<Value> = mods::manifests(&self.mods_root)?.iter().map(|m| json!({ "name": m["name"], "version": m["version"], "build": m["build"], "files": m["files"].as_array().map_or(0, Vec::len) })).collect();
        Ok(json!({ "root": self.mods_root, "mods": list }))
    }

    /// `mod uninstall`: the mod and its archives go, the others are rebuilt.
    fn uninstall(&self, name: &str) -> Result<Value> {
        let _held = self.install.lock().unwrap_or_else(|e| e.into_inner());
        mods::uninstall(self.ctx, &self.game, &self.mods_root, name)?;
        self.mods()
    }

    /// Why the loader is missing (or null), whether the page may offer to copy it from beside the program, and the mods folder.
    fn loader(&self) -> Value {
        json!({ "warning": mods::loader_missing(&self.mods_root), "beside": mods::loader_beside().is_some(), "root": self.mods_root })
    }

    /// Put the file a person chose (the body of the request) into the mods folder as the mod loader, if it is one.
    fn loader_from(&self, body: &[u8]) -> Result<()> {
        // the loader is a program the game runs: only a DLL that names itself (it writes `vicerpf_mods.log`, in wide characters) is taken
        let tag: Vec<u8> = "vicerpf_mods".encode_utf16().flat_map(u16::to_le_bytes).collect();
        ensure!(body.starts_with(b"MZ") && body.windows(tag.len()).any(|w| w == tag), "that file is not the mod loader: choose vicerpf_mods.dll");
        let from = std::env::temp_dir().join(format!("vicerpf_mods.{}.dll", std::process::id()));
        std::fs::write(&from, body)?;
        let done = mods::install_loader(&self.mods_root, &from);
        let _ = std::fs::remove_file(&from);
        done.map(|_| ())
    }

    fn route(&self, method: &str, target: &str, body: &[u8]) -> Result<Reply> {
        let q = query(target);
        let p = q.get("p").map(String::as_str).unwrap_or("/");
        let i = || q.get("i").and_then(|i| i.parse().ok()).context("i: a number");
        match (method, target.split('?').next().unwrap_or("")) {
            ("GET", "/") => Ok(Reply { status: "200 OK", kind: "text/html; charset=utf-8", body: self.page.as_bytes().to_vec(), name: None }),
            ("GET", "/api/ls") => ok_json(self.ls(p)?),
            ("GET", "/api/find") => ok_json(self.find(q.get("q").map(String::as_str).unwrap_or(""))),
            ("GET", "/api/info") => ok_json(self.info(p)?),
            ("GET", "/api/raw") => Ok(Reply { status: "200 OK", kind: "application/octet-stream", body: self.bytes(p)?.to_vec(), name: Some(p.rsplit('/').next().unwrap_or("entry").to_string()) }),
            ("GET", "/api/text") => self.text(p),
            ("GET", "/api/tex") => self.tex(p, i()?, q.contains_key("staged")),
            ("GET", "/api/audio") => self.audio(p, i()?),
            ("GET", "/api/staged") => ok_json(self.staged()?),
            ("GET", "/api/loader") => ok_json(self.loader()),
            ("GET", "/api/mods") => ok_json(self.mods()?),
            ("POST", "/api/loader") => {
                if body.is_empty() {
                    mods::install_loader(&self.mods_root, &mods::loader_beside().context("the loader is not beside the program: choose the file")?)?;
                } else {
                    self.loader_from(body)?;
                }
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
            ("POST", "/api/uninstall") => ok_json(self.uninstall(q.get("name").map(String::as_str).unwrap_or(""))?),
            ("POST", "/api/build") => ok_json(self.build(q.get("name").map(String::as_str).filter(|n| !n.is_empty()).unwrap_or("gui-mod"))?),
            _ => Ok(Reply { status: "404 Not Found", kind: "text/plain", body: b"not found".to_vec(), name: None }),
        }
    }

    fn handle(&self, s: TcpStream) -> Result<()> {
        let mut r = BufReader::new(s.try_clone()?);
        let mut s = s;
        loop {
            let mut line = String::new();
            if head_line(&mut r, &mut line)? == 0 {
                return Ok(());
            }
            let mut parts = line.split_whitespace();
            let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("/").to_string());
            let mut headers = HashMap::new();
            loop {
                let mut h = String::new();
                if head_line(&mut r, &mut h)? == 0 || h.trim().is_empty() {
                    break;
                }
                ensure!(headers.len() < 100, "too many headers");
                // a header sent twice is not one any browser sends: the pair fails every check that compares it (Host, Origin)
                if let Some((k, v)) = h.split_once(':') {
                    headers.entry(k.trim().to_ascii_lowercase()).and_modify(|e: &mut String| e.push_str(", again")).or_insert_with(|| v.trim().to_string());
                }
            }
            let len: usize = headers.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
            // who may call and how much the route takes are decided before a body is read; a refused request's body never is
            let refused = refusal(&target, &headers, self.port, &self.token).or_else(|| (len > body_cap(&method, &target)).then_some(("413 Payload Too Large", "too large")));
            let reply = match refused {
                Some((status, why)) => Ok(Reply { status, kind: "text/plain", body: why.into(), name: None }),
                None => {
                    // what arrives, not what the header declares, takes the memory
                    let mut body = Vec::new();
                    r.by_ref().take(len as u64).read_to_end(&mut body)?;
                    ensure!(body.len() == len, "request cut short");
                    self.route(&method, &target, &body)
                }
            };
            let reply = reply.unwrap_or_else(|e| {
                Reply { status: status_of(&e), kind: "text/plain; charset=utf-8", body: crate::explain(&e).into_bytes(), name: None }
            });
            let mut h = format!("HTTP/1.1 {}\r\nServer: vicerpf\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: frame-ancestors 'none'\r\n", reply.status, reply.kind, reply.body.len());
            if let Some(n) = &reply.name {
                h.push_str(&format!("Content-Disposition: inline; filename=\"{}\"\r\n", n.replace('"', "")));
            }
            if refused.is_some() {
                h.push_str("Connection: close\r\n");
            }
            h.push_str("\r\n");
            s.write_all(h.as_bytes())?;
            s.write_all(&reply.body)?;
            if refused.is_some() {
                return Ok(());
            }
        }
    }
}

/// One line of a request's head, at most 16 KB (read before the gate, so it takes only so much memory from whoever is connected).
fn head_line(r: &mut impl BufRead, line: &mut String) -> Result<usize> {
    let n = r.by_ref().take(16 << 10).read_line(line)?;
    ensure!(n < 16 << 10 || line.ends_with('\n'), "request line too long");
    Ok(n)
}

/// A name Windows takes for another: a trailing dot or space is dropped (`x.` is `x`), and a device name (`CON`, `COM1`, `nul.txt`)
/// is the device. Refused on every system: the staged folder becomes a mod folder that is used on Windows.
fn aliased(c: &str) -> bool {
    let stem = c.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit());
    device || c.ends_with(['.', ' '])
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";
const DDS: &[u8] = b"DDS ";

/// A request the server will not take (a file of the wrong size, form or entry), answered 400 with
/// its reason; any other failure is the server's, 500.
#[derive(Debug)]
struct Refused(String);
impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Refused {}

/// The status of a failed request: 400 for one the server will not take, else 500.
fn status_of(e: &anyhow::Error) -> &'static str {
    if e.is::<Refused>() { "400 Bad Request" } else { "500 Internal Server Error" }
}

/// The status and reason of a request that is not taken, judged by its head alone: only this page may call. The Host must be
/// this server's own address (a page that made its own name point here is refused: DNS rebinding), an Origin its own page, and
/// every /api/ request must carry the token the page was served with.
fn refusal(target: &str, h: &HashMap<String, String>, port: u16, token: &str) -> Option<(&'static str, &'static str)> {
    let own = |v: &str, scheme: &str| ["127.0.0.1", "localhost"].iter().any(|n| v.eq_ignore_ascii_case(&format!("{scheme}{n}:{port}")));
    if !h.get("host").is_some_and(|v| own(v, "")) {
        return Some(("403 Forbidden", "wrong host"));
    }
    if h.get("origin").is_some_and(|o| !own(o, "http://")) {
        return Some(("403 Forbidden", "forbidden"));
    }
    if target.starts_with("/api/") && query(target).get("t").map(String::as_str) != Some(token) {
        return Some(("403 Forbidden", "no token"));
    }
    None
}

/// The most a request to a route may send: a file to stage, or a loader to copy; the rest take no body.
fn body_cap(method: &str, target: &str) -> usize {
    match (method, target.split('?').next().unwrap_or("")) {
        ("POST", "/api/stage") => 1 << 30,
        ("POST", "/api/loader") => 1 << 24,
        _ => 0,
    }
}

/// `rel` (a name a page or an agent gave, `/` or `\` between its parts) below the folder `base`, which is made if it is not
/// there: a relative path of plain parts (no root, drive, stream `:`, `.`, `..` or empty part), not out of `base` through a link.
pub(crate) fn under(base: &Path, rel: &str) -> Result<PathBuf> {
    ensure!(!rel.is_empty() && rel.split(['/', '\\']).all(|c| !matches!(c, "" | "." | "..") && !c.contains(':') && !aliased(c)), "{rel:?}: only a relative path of plain names is taken (no root, drive, :, . or .., no trailing dot or space, no device name)");
    std::fs::create_dir_all(base).with_context(|| format!("making {}", base.display()))?;
    let to = rel.split(['/', '\\']).fold(base.to_path_buf(), |p, c| p.join(c));
    // the deepest part that exists, links followed, must still be below `base`
    let mut near = to.as_path();
    while near.symlink_metadata().is_err() {
        near = near.parent().unwrap_or(base);
    }
    ensure!(near.canonicalize()?.starts_with(base.canonicalize()?), "{rel:?} leads out of {}", base.display());
    Ok(to)
}

/// The token of one run: 128 bits of the random keys the system gives `RandomState`.
fn new_token() -> String {
    use std::hash::{BuildHasher, Hasher};
    (0..2).map(|_| format!("{:016x}", std::collections::hash_map::RandomState::new().build_hasher().finish())).collect()
}

/// A texture is replaced by a PNG or DDS file and a sound by an Ogg file (a PCM sound by a WAV file): anything else dropped there would
/// fail only at the build, so it is refused when staged, by its first bytes. A PNG or DDS for a whole entry is refused too, unless the
/// entry is an image itself (`entry_is_image` is asked only then): it would make a texture dictionary a picture.
fn converted_form(as_: &str, body: &[u8], entry_is_image: impl FnOnce() -> Result<bool>) -> Result<()> {
    if as_.ends_with(".png") || as_.ends_with(".dds") {
        ensure!(body.starts_with(PNG) || body.starts_with(DDS), "a texture is replaced by a PNG or a DDS file, and this is neither");
    } else if as_.is_empty() && (body.starts_with(PNG) || body.starts_with(DDS)) {
        ensure!(entry_is_image()?, "a PNG or a DDS replaces one texture: drop it on that texture's picture in its texture dictionary, not on the entry");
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
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let token = new_token();
    let page = PAGE.replace("__TOKEN__", &token);
    let app = App { ctx, game: game.to_path_buf(), tree, work, mods_root, dict: convert::joaat_names(exe)?, cache: Mutex::new(Vec::new()), stores, store: Mutex::new(None), port, token, page, install: Mutex::new(()) };
    let url = format!("http://127.0.0.1:{port}/");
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

    /// A file staged for a texture must be a PNG or a DDS and one for a sound an Ogg file; a whole entry takes anything but an image.
    #[test]
    fn a_texture_takes_a_png_and_a_sound_an_ogg_file() {
        let no = || Ok(false);
        assert!(converted_form("/a.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR", no).is_ok());
        assert!(converted_form("/a.png", b"\xff\xd8\xff\xe0\0\x10JFIF", no).is_err());
        assert!(converted_form("/a.dds", b"DDS |\0\0\0", no).is_ok() && converted_form("/a.dds", b"this is text", no).is_err());
        assert!(converted_form(".opus", b"OggS\0\x02", no).is_ok());
        assert!(converted_form("/000_0badf00d.opus", b"RIFF\0\0\0\0WAVE", no).is_err());
        assert!(converted_form("", b"anything", no).is_ok());
        // a PNG or a DDS for a whole entry would make a texture dictionary a picture: refused, unless the entry is an image
        for image in [&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], b"DDS |\0\0\0"] {
            let e = converted_form("", image, no).unwrap_err().to_string();
            assert!(e.contains("drop it on that texture's picture"), "{e}");
            assert!(converted_form("", image, || Ok(true)).is_ok());
        }
    }

    /// A file the server will not take is the caller's error (400), with its reason; a failure of its own is 500.
    #[test]
    fn a_refused_file_is_a_bad_request() {
        let e = anyhow::Error::new(Refused("the image is 10x10, and texture t takes 64x64".into()));
        assert_eq!((status_of(&e), e.to_string().as_str()), ("400 Bad Request", "the image is 10x10, and texture t takes 64x64"));
        assert_eq!(status_of(&anyhow::anyhow!("writing x: the disk is full")), "500 Internal Server Error");
    }

    /// The names the reviewer's scripts sent: nothing outside the folder is taken, and what is taken lands below it.
    #[test]
    fn a_name_stays_below_its_folder() {
        let base = std::env::temp_dir().join(format!("vicerpf-gui-under-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let outside = std::env::temp_dir().join(format!("vicerpf-gui-outside-{}.txt", std::process::id()));
        std::fs::write(&outside, "canary").unwrap();
        for hostile in [
            outside.to_str().unwrap(), // an absolute path (the unstage that deleted any file)
            "/etc/passwd",
            "C:\\Windows\\win.ini",
            "\\\\server\\share\\x",
            "..\\x.png",
            "/..\\x.png",
            "a/../../b",
            "a/./b",
            "a//b",
            ":ads.png", // an NTFS alternate stream
            "global_defaults.ztd:ads.png",
            "",
            ".",
            "CON", // names Windows aliases
            "textures.rpf/COM1",
            "nul.txt",
            "x.txt.",
            "x.txt ",
            ".. ",
            "...",
        ] {
            let e = under(&base, hostile).unwrap_err().to_string();
            assert!(e.contains("only a relative path"), "{hostile:?}: {e}");
        }
        assert!(outside.is_file());
        let ok = under(&base, "textures.rpf/textures/x.ztd/blank_white.png").unwrap();
        assert!(ok.starts_with(&base) && ok.ends_with("blank_white.png"));
        assert_eq!(under(&base, "a\\b").unwrap(), base.join("a").join("b"));
        // a link in the way must not lead out of the folder
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.parent().unwrap(), base.join("link")).unwrap();
            assert!(under(&base, "link/new.png").unwrap_err().to_string().contains("leads out"));
            std::os::unix::fs::symlink(outside.with_extension("gone"), base.join("dangling")).unwrap();
            assert!(under(&base, "dangling").is_err());
        }
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::remove_file(&outside);
    }

    fn head(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    /// Who may call: this page (its Host, its Origin or none, the token), nobody else; refused before any body is read.
    #[test]
    fn only_this_page_with_its_token_may_call() {
        let (port, token) = (5555, "0123abcd");
        let call = |target: &str, h: &[(&str, &str)]| refusal(target, &head(h), port, token);
        let own = ("host", "127.0.0.1:5555");
        assert!(call("/api/ls?p=/&t=0123abcd", &[own]).is_none());
        assert!(call("/api/ls?p=/&i=1&t=0123abcd", &[own, ("origin", "http://127.0.0.1:5555")]).is_none());
        assert!(call("/api/ls?t=0123abcd", &[("host", "LocalHost:5555"), ("origin", "http://localhost:5555")]).is_none());
        // the page itself is served without a token (it is how the page gets one), to its own host only
        assert!(call("/", &[own]).is_none());
        assert!(call("/", &[("host", "attacker.example:5555")]).is_some());
        // no token, a wrong one, another port's origin, another host
        assert_eq!(call("/api/unstage?f=x", &[own]).unwrap().1, "no token");
        assert!(call("/api/ls?t=wrong", &[own]).is_some() && call("/api/ls?t=", &[own]).is_some() && call("/api/ls?token=0123abcd", &[own]).is_some());
        assert!(call("/api/ls?t=0123abcd", &[own, ("origin", "http://127.0.0.1:9999")]).is_some());
        assert!(call("/api/ls?t=0123abcd", &[own, ("origin", "null")]).is_some());
        assert!(call("/api/ls?t=0123abcd", &[own, ("origin", "https://evil.example")]).is_some());
        assert!(call("/api/ls?t=0123abcd", &[("host", "attacker.example")]).is_some());
        assert!(call("/api/ls?t=0123abcd", &[("host", "attacker.example:5555")]).is_some());
        assert!(call("/api/ls?t=0123abcd", &[("host", "127.0.0.1:9999")]).is_some());
        assert!(call("/api/ls?t=0123abcd", &[]).is_some());
    }

    /// A route takes only what it can use: a staged file or a loader, nothing for the rest.
    #[test]
    fn a_route_takes_only_what_it_can_use() {
        assert_eq!(body_cap("POST", "/api/stage?p=/x&as=&t=1"), 1 << 30);
        assert_eq!(body_cap("POST", "/api/loader?t=1"), 1 << 24);
        for (m, t) in [("POST", "/api/unstage?f=x"), ("POST", "/api/build"), ("POST", "/api/uninstall?name=x"), ("GET", "/api/raw?p=/x"), ("GET", "/"), ("POST", "/api/stage/../loader")] {
            assert_eq!(body_cap(m, t), 0, "{m} {t}");
        }
    }

    /// A request's head is read a line at a time and a line is capped.
    #[test]
    fn a_head_line_is_capped() {
        let mut ok = std::io::Cursor::new(b"GET / HTTP/1.1\r\nHost: x\r\n".to_vec());
        assert_eq!(head_line(&mut ok, &mut String::new()).unwrap(), 16);
        let mut long = std::io::Cursor::new(vec![b'a'; 1 << 20]);
        assert!(head_line(&mut long, &mut String::new()).is_err());
        assert_eq!(long.position(), 16 << 10);
    }

    #[test]
    fn the_token_is_made_for_each_run() {
        let (a, b) = (new_token(), new_token());
        assert!(a.len() == 32 && a.bytes().all(|c| c.is_ascii_hexdigit()) && a != b, "{a} {b}");
    }
}
