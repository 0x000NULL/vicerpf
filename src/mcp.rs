//! `vicerpf mcp <game folder>`: a Model Context Protocol server on stdin/stdout, so AI agents can browse
//! the package: list, info, read, find, extract, convert, refs and hash. JSON-RPC 2.0, one message per line.
//! Writing is off unless `--out <folder>` is given: then `extract` and `convert`'s `out` name a path below that folder,
//! and nothing else is written.

use crate::Ctx;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// The tools offered; `writes`: whether there is a folder they may write below.
fn tools(writes: bool) -> Value {
    let path = json!({ "type": "string", "description": "archive or entry, relative to the game folder: common.rpf/data/version.txt" });
    let mut list = json!([
        { "name": "list", "description": "Entries of an archive (nested archives are entries too, ending in .rpf).",
          "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path,
            "recursive": { "type": "boolean", "description": "also inside nested archives" },
            "limit": { "type": "integer", "description": "at most this many (default 500)" } } } },
        { "name": "info", "description": "An archive's summary, or an entry's details (size, type, storage, hashes).",
          "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path } } },
        { "name": "read", "description": "An entry's decoded contents: text as is, binary as a hex dump of the start.",
          "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path,
            "max_bytes": { "type": "integer", "description": "at most this many bytes (default 65536)" } } } },
        { "name": "find", "description": "Entries anywhere in the package whose name matches a pattern with * and ?.",
          "inputSchema": { "type": "object", "required": ["pattern"], "properties": {
            "pattern": { "type": "string" }, "limit": { "type": "integer", "description": "default 500" } } } },
        { "name": "convert", "description": "An entry in a form other tools read: PSIN data and other PSO resources as XML and text tables as JSON are returned; with out, every form (textures as PNG, sounds as Ogg Opus, or WAV for PCM) is written under that folder.",
          "inputSchema": { "type": "object", "required": ["path"], "properties": { "path": path,
            "out": { "type": "string", "description": "a folder to write the converted files to, below the folder the server was given with --out" },
            "max_bytes": { "type": "integer", "description": "at most this many bytes returned (default 65536)" } } } },
        { "name": "refs", "description": "Entries that mention a name (as text, joaat or name64), and for an entry path the entries it mentions. Needs `vicerpf refs <game> build` once.",
          "inputSchema": { "type": "object", "required": ["what"], "properties": {
            "what": { "type": "string", "description": "a name (picador), an entry path, or a name64 (0x...)" } } } },
        { "name": "hash", "description": "The game's hashes of a text: joaat (32-bit) and name64 (64-bit, entry names).",
          "inputSchema": { "type": "object", "required": ["text"], "properties": { "text": { "type": "string" } } } },
        { "name": "extract", "description": "Write an entry's decoded contents to a file.",
          "inputSchema": { "type": "object", "required": ["path", "out"], "properties": { "path": path,
            "out": { "type": "string", "description": "the file to write, below the folder the server was given with --out" } } } },
    ]);
    let tools = list.as_array_mut().unwrap();
    if !writes {
        tools.retain(|t| t["name"] != "extract");
        tools.iter_mut().find(|t| t["name"] == "convert").unwrap()["inputSchema"]["properties"]
            .as_object_mut()
            .unwrap()
            .remove("out");
    }
    for t in tools {
        let writing = writes && ["extract", "convert"].contains(&t["name"].as_str().unwrap_or(""));
        t["annotations"] = json!({ "readOnlyHint": !writing, "destructiveHint": writing });
    }
    list
}

/// `rel`, a path an agent gave, below the game folder: no `..`, root or drive in it.
fn inside(rel: &str) -> Result<&str> {
    let rel = rel.trim_start_matches(['/', '\\']);
    if rel.split(['/', '\\']).any(|c| c == ".." || c.contains(':')) {
        bail!("{rel}: a path below the game folder is needed (no .., drive or :)");
    }
    Ok(rel)
}

/// Where the agent may write `rel`: below the `--out` folder, or nowhere.
fn writable(out: Option<&Path>, rel: &str) -> Result<PathBuf> {
    let base = out.context("this server was started without --out: it writes nothing (start `vicerpf mcp <game> --out <folder>`)")?;
    crate::gui::under(base, rel)
}

fn hexdump(d: &[u8]) -> String {
    d.chunks(16)
        .enumerate()
        .map(|(i, c)| {
            let hex: Vec<String> = c.iter().map(|b| format!("{b:02x}")).collect();
            let txt: String = c
                .iter()
                .map(|&b| {
                    if (0x20..0x7f).contains(&b) {
                        b as char
                    } else {
                        '.'
                    }
                })
                .collect();
            format!("{:08x}  {:<47}  {txt}", i * 16, hex.join(" "))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The executable the keys came from: beside or above the game folder.
fn exe_path(dir: &Path) -> Result<std::path::PathBuf> {
    vicerpf_core::exe::Exe::find(dir)
}

fn call(ctx: &Ctx, dir: &Path, out_dir: Option<&Path>, name: &str, args: &Value) -> Result<String> {
    let arg = |k: &str| {
        args.get(k)
            .and_then(Value::as_str)
            .with_context(|| format!("{k} is required"))
    };
    let full = |p: &str| inside(p).map(|p| format!("{}/{p}", dir.display()));
    let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(500) as usize;
    match name {
        "list" => {
            let (a, e) = ctx.open(&full(arg("path")?)?)?;
            if e.is_some() {
                bail!("that is an entry: use info or read");
            }
            let mut out = Vec::new();
            let mut stack = vec![a];
            let recursive = args
                .get("recursive")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let mut more = 0;
            while let Some(a) = stack.pop() {
                for e in &a.entries {
                    if out.len() < limit {
                        out.push(format!("{}/{}  ({} bytes)", a.label, ctx.name(e), e.size))
                    } else {
                        more += 1
                    }
                    if recursive && a.is_archive(e) {
                        stack.push(a.nested(&ctx.exe, e, &ctx.name(e))?);
                    }
                }
            }
            if more > 0 {
                out.push(format!("... and {more} more"));
            }
            Ok(out.join("\n"))
        }
        "info" => {
            let (a, e) = ctx.open(&full(arg("path")?)?)?;
            Ok(match e {
                Some(e) => ctx
                    .entry_json(&format!("{}/{}", a.label, ctx.name(&e)), &e)
                    .to_string(),
                None => json!({
                    "archive": a.label, "entries": a.entries.len(),
                    "named": a.entries.iter().filter(|e| ctx.names.get(e.name).is_some()).count(),
                    "encrypted": a.entries.iter().filter(|e| e.cipher.is_some()).count(),
                    "decoded_bytes": a.entries.iter().map(|e| e.size).sum::<u64>(),
                })
                .to_string(),
            })
        }
        "read" => {
            let (a, e) = ctx.open(&full(arg("path")?)?)?;
            let e = e.context("that is an archive: use list")?;
            let d = a.read(&ctx.exe, &e)?;
            let max = args
                .get("max_bytes")
                .and_then(Value::as_u64)
                .unwrap_or(65536) as usize;
            let part = &d[..d.len().min(max)];
            let text = std::str::from_utf8(part).ok().filter(|t| !t.contains('\0'));
            let more = if d.len() > max {
                format!("\n[{} of {} bytes]", max, d.len())
            } else {
                String::new()
            };
            Ok(match text {
                Some(t) => format!("{t}{more}"),
                None => format!("{}{more}", hexdump(&part[..part.len().min(4096)])),
            })
        }
        "find" => {
            let pattern = arg("pattern")?;
            let mut out = Vec::new();
            if let Some(text) = crate::package::indexed(ctx, dir)? {
                for p in text
                    .lines()
                    .filter(|l| !l.starts_with('#'))
                    .filter_map(|l| l.split('\t').next())
                {
                    let name = p.rsplit_once(".rpf/").map_or(p, |(_, n)| n);
                    if crate::glob(pattern, name) || crate::glob(pattern, p) {
                        out.push(p.to_string());
                    }
                }
            } else {
                ctx.walk(dir, &mut |a, _, name| {
                    let p = format!("{}/{name}", a.label);
                    if crate::glob(pattern, name) || crate::glob(pattern, &p) {
                        out.push(p);
                    }
                    Ok(())
                })?;
            }
            let n = out.len();
            out.truncate(limit);
            if n > limit {
                out.push(format!("... {n} in all"));
            }
            Ok(if out.is_empty() {
                "no entries match".into()
            } else {
                out.join("\n")
            })
        }
        "extract" => {
            let (a, e) = ctx.open(&full(arg("path")?)?)?;
            let e = e.context("that is an archive")?;
            let d = a.read(&ctx.exe, &e)?;
            let to = writable(out_dir, arg("out")?)?;
            std::fs::create_dir_all(to.parent().unwrap())?;
            std::fs::write(&to, &d).with_context(|| format!("writing {}", to.display()))?;
            Ok(format!("{} bytes written to {}", d.len(), to.display()))
        }
        "convert" => {
            let (a, e) = ctx.open(&full(arg("path")?)?)?;
            let e = e.context("that is an archive: convert one entry")?;
            let d = a.read(&ctx.exe, &e)?;
            let names = crate::convert::joaat_names(&exe_path(dir)?)?;
            let lookup = |h: u32| names.get(&h).cloned();
            let dict = crate::psin::Dict(&lookup);
            let name = ctx.name(&e);
            if let Some(out) = args.get("out").and_then(Value::as_str) {
                return crate::convert::entry_to(
                    ctx,
                    &d,
                    &name,
                    e.virt,
                    &writable(out_dir, out)?.join(crate::safe(&name)),
                    &dict,
                );
            }
            let text = if d.starts_with(b"PSIN") {
                crate::convert::psin_xml(&d, &dict)?
            } else if crate::convert::pso_resource(&d) {
                crate::pso::to_xml(&d, e.virt, &dict)?.context("its data does not decode")?
            } else if crate::texttable::is_table(&d) {
                let list = crate::texttable::entries(&d)?.unwrap_or_default();
                let map: serde_json::Map<String, Value> = list
                    .into_iter()
                    .map(|(k, v)| (lookup(k).unwrap_or_else(|| format!("0x{k:08X}")), v.into()))
                    .collect();
                serde_json::to_string_pretty(&map)?
            } else {
                bail!("{name}: give out (a folder) for this kind of entry");
            };
            let max = args
                .get("max_bytes")
                .and_then(Value::as_u64)
                .unwrap_or(65536) as usize;
            Ok(if text.len() > max {
                format!(
                    "{}\n[{} of {} bytes]",
                    &text[..text.floor_char_boundary(max)],
                    max,
                    text.len()
                )
            } else {
                text
            })
        }
        "refs" => {
            let mut out = Vec::new();
            crate::refs::query(ctx, dir, arg("what")?, false, &mut out)?;
            Ok(String::from_utf8_lossy(&out).into_owned())
        }
        "hash" => {
            let t = arg("text")?;
            Ok(json!({ "joaat": format!("0x{:08X}", vicerpf_core::hash::joaat(t)), "name64": format!("0x{:016X}", vicerpf_core::hash::name64(t)) }).to_string())
        }
        _ => bail!("no tool {name}"),
    }
}

pub fn serve(ctx: &Ctx, dir: &Path, out_dir: Option<&Path>) -> Result<()> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                writeln!(
                    out,
                    "{}",
                    json!({ "jsonrpc": "2.0", "id": null, "error": { "code": -32700, "message": e.to_string() } })
                )?;
                continue;
            }
        };
        let Some(id) = msg.get("id").cloned() else {
            continue;
        }; // notifications need no answer
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": params.get("protocolVersion").cloned().unwrap_or(json!("2025-06-18")),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "vicerpf", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "GTA VI RPF9 archives of one game folder. Paths are relative to it: common.rpf/data/version.txt.",
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools(out_dir.is_some()) })),
            "tools/call" => {
                let name = params.get("name").and_then(Value::as_str).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                Ok(match call(ctx, dir, out_dir, name, &args) {
                    Ok(text) => json!({ "content": [{ "type": "text", "text": text }] }),
                    Err(e) => {
                        json!({ "content": [{ "type": "text", "text": format!("{e:#}") }], "isError": true })
                    }
                })
            }
            _ => Err(json!({ "code": -32601, "message": format!("no method {method}") })),
        };
        let reply = match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
        };
        writeln!(out, "{reply}")?;
        out.flush()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hexdump_shows_offsets_bytes_and_text() {
        assert_eq!(
            super::hexdump(b"9FPR\x00ab"),
            format!("00000000  {:<47}  9FPR.ab", "39 46 50 52 00 61 62")
        );
    }

    /// Without `--out` nothing is offered that writes; with it, what writes says so.
    #[test]
    fn writing_tools_exist_only_with_a_folder_to_write_below() {
        let names = |t: &Value| {
            t.as_array()
                .unwrap()
                .iter()
                .map(|t| t["name"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        let none = tools(false);
        assert!(!names(&none).contains(&"extract".to_string()));
        let convert = none
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == "convert")
            .unwrap();
        assert!(convert["inputSchema"]["properties"].get("out").is_none());
        assert!(none
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true
                && t["annotations"]["destructiveHint"] == false));
        let some = tools(true);
        for t in some.as_array().unwrap() {
            let writes = ["extract", "convert"].contains(&t["name"].as_str().unwrap());
            assert_eq!(
                (
                    t["annotations"]["destructiveHint"].as_bool(),
                    t["annotations"]["readOnlyHint"].as_bool()
                ),
                (Some(writes), Some(!writes)),
                "{}",
                t["name"]
            );
        }
        assert!(names(&some).contains(&"extract".to_string()));
    }

    /// What an agent may write is below `--out` (the names the review sent), and nothing without it.
    #[test]
    fn an_agent_writes_below_its_folder_only() {
        let out = std::env::temp_dir().join(format!("vicerpf-mcp-out-{}", std::process::id()));
        assert!(writable(None, "x.bin")
            .unwrap_err()
            .to_string()
            .contains("without --out"));
        for hostile in [
            "C:\\Users\\x\\from_mcp.bin",
            "/tmp/from_mcp.bin",
            "../from_mcp.bin",
            "a/../../b",
            "..\\b",
            "\\\\server\\share\\b",
            "x:y",
        ] {
            assert!(writable(Some(&out), hostile).is_err(), "{hostile}");
        }
        assert_eq!(
            writable(Some(&out), "a/b.bin").unwrap(),
            out.join("a").join("b.bin")
        );
        let _ = std::fs::remove_dir_all(&out);
    }

    /// A path to read stays below the game folder.
    #[test]
    fn a_path_to_read_stays_below_the_game_folder() {
        assert_eq!(
            inside("/common.rpf/data/version.txt").unwrap(),
            "common.rpf/data/version.txt"
        );
        for hostile in [
            "../../x",
            "common.rpf/../../x",
            "..\\x",
            "C:/Windows/win.ini",
            "common.rpf/x:stream",
        ] {
            assert!(inside(hostile).is_err(), "{hostile}");
        }
    }
}
