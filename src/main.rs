//! vicerpf: list and extract GTA VI (Xbox Series 1.0.2.1) RPF9 archives. Read-only.
//!
//! Paths name an archive on disk, then entries inside it by their 64-bit name hash, through nested
//! archives: `levels.rpf/1c42ab... .rpf/9f3e...`. The archives hold name hashes only, so entries are
//! shown as 16 hex digits plus an extension guessed from their contents.

mod crypto;
mod exe;
mod rpf;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use exe::Exe;
use rpf::{Archive, Entry};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(version, about = "List and extract GTA VI RPF9 archives (read-only)")]
struct Cli {
    /// The game executable the keys are read from (default: game_scarlett_master.exe above the archive)
    #[arg(long, global = true)]
    exe: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Header and table-of-contents summary of an archive
    Info { path: String },
    /// List the entries of an archive
    Ls {
        path: String,
        /// Also list inside nested archives
        #[arg(short, long)]
        recursive: bool,
        /// Sizes, location and how each entry is stored
        #[arg(short, long)]
        long: bool,
    },
    /// Write one entry, decoded, to standard output
    Cat {
        path: String,
        /// The stored bytes, not decrypted or decompressed
        #[arg(long)]
        raw: bool,
    },
    /// Extract entries, decoded, into a folder
    Extract {
        path: String,
        /// Output folder
        #[arg(short, long, default_value = "out")]
        out: PathBuf,
        /// Only entries whose name matches (* and ?)
        #[arg(short, long, default_value = "*")]
        pattern: String,
        /// Extract the contents of nested archives instead of the archives themselves
        #[arg(short, long)]
        recursive: bool,
    },
    /// Search every archive under a folder (nested ones included) for entries matching a pattern
    Find { dir: PathBuf, pattern: String },
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let start = match &cli.cmd {
        Cmd::Info { path } | Cmd::Ls { path, .. } | Cmd::Cat { path, .. } | Cmd::Extract { path, .. } => split(path)?.0,
        Cmd::Find { dir, .. } => dir.clone(),
    };
    let exe_path = match cli.exe { Some(p) => p, None => Exe::find(&start)? };
    let exe = Exe::load(&exe_path)?;
    match cli.cmd {
        Cmd::Info { path } => info(&open(&exe, &path)?.0),
        Cmd::Ls { path, recursive, long } => {
            let (a, _) = open(&exe, &path)?;
            ls(&exe, &a, recursive, long, &mut std::io::stdout().lock())
        }
        Cmd::Cat { path, raw } => {
            let (a, e) = open(&exe, &path)?;
            let e = e.context("name an entry inside the archive")?;
            std::io::stdout().lock().write_all(&if raw { a.read_raw(&e)? } else { a.read(&exe, &e)? })?;
            Ok(())
        }
        Cmd::Extract { path, out, pattern, recursive } => {
            let (a, e) = open(&exe, &path)?;
            let mut n = Stats::default();
            match e {
                Some(e) => extract_one(&exe, &a, &e, &out, &mut n),
                None => extract(&exe, &a, &out, &pattern, recursive, &mut n),
            }
            println!("{} extracted, {} failed", n.ok, n.failed);
            if n.failed > 0 { bail!("{} entries failed", n.failed) }
            Ok(())
        }
        Cmd::Find { dir, pattern } => find(&exe, &dir, &pattern),
    }
}

/// `path` = an archive on disk, then entry names: returns the file and the names.
fn split(path: &str) -> Result<(PathBuf, Vec<String>)> {
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    let mut file = PathBuf::new();
    for (i, p) in parts.iter().enumerate() {
        file.push(if i == 0 && p.ends_with(':') { format!("{p}\\") } else { p.to_string() });
        if file.is_file() {
            return Ok((file, parts[i + 1..].iter().filter(|s| !s.is_empty()).map(|s| s.to_string()).collect()));
        }
    }
    bail!("{path}: no archive file in this path")
}

/// The archive a path names, and the entry when it names one.
fn open(exe: &Exe, path: &str) -> Result<(Archive, Option<Entry>)> {
    let (file, names) = split(path)?;
    let mut a = Archive::open(exe, &file)?;
    for (i, n) in names.iter().enumerate() {
        let e = lookup(&a, n)?;
        if i + 1 == names.len() && !a.is_archive(&e) {
            return Ok((a, Some(e)));
        }
        a = a.nested(exe, &e)?;
    }
    Ok((a, None))
}

fn lookup(a: &Archive, name: &str) -> Result<Entry> {
    let hex = name.split('.').next().unwrap_or(name);
    let hash = u64::from_str_radix(hex, 16).with_context(|| format!("{name}: entries are named by 16 hex digits"))?;
    a.entries.iter().find(|e| e.name == hash).cloned().with_context(|| format!("{name} is not in {}", a.label))
}

fn sniff(data: &[u8]) -> &'static str {
    let d = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(data);
    match d.get(..4).unwrap_or(d) {
        b"9FPR" => "rpf",
        b"PSIN" => "pso",
        b"SGD5" => "sgd",
        b"RBF0" => "rbf",
        _ if d.starts_with(b"<") => "xml",
        _ => "bin",
    }
}

fn info(a: &Archive) -> Result<()> {
    let h = &a.header;
    println!("{}", a.label);
    println!("  id          {:016x}", h.id());
    println!("  entries     {}", h.entries());
    println!("  TOC         0x{:X} bytes (ends 0x{:X})", h.toc_size(), h.toc_end());
    println!("  TOC cipher  0x{:02X}", h.crypt());
    let enc = a.entries.iter().filter(|e| e.cipher.is_some()).count();
    let packed = a.entries.iter().filter(|e| !e.chunks.is_empty()).count();
    let total: u64 = a.entries.iter().map(|e| e.size).sum();
    println!("  encrypted   {enc}, compressed {packed}, {} MB decoded", total >> 20);
    println!("  columns");
    for (hash, rows, stride) in &a.columns {
        println!("    {hash:016x}  {rows:>7} values x {stride} bytes");
    }
    Ok(())
}

fn label(a: &Archive, e: &Entry) -> String {
    if a.is_archive(e) { format!("{:016x}.rpf", e.name) } else { format!("{:016x}", e.name) }
}

fn ls(exe: &Exe, a: &Archive, recursive: bool, long: bool, out: &mut dyn Write) -> Result<()> {
    for e in &a.entries {
        let name = format!("{}/{}", a.label, label(a, e));
        if long {
            let how = format!("{}{}", if e.cipher.is_some() { "E" } else { "-" }, if e.chunks.is_empty() { "-".into() } else { format!("Z{}", e.chunks.len()) });
            let kind = e.kind.map(|k| format!("{k:08x}")).unwrap_or_else(|| "-".repeat(8));
            writeln!(out, "{:>12} {:>12} {:>14x} {how:<6} {kind} {name}", e.size, e.stored, e.offset)?;
        } else {
            writeln!(out, "{name}")?;
        }
        if recursive && a.is_archive(e) {
            ls(exe, &a.nested(exe, e)?, recursive, long, out)?;
        }
    }
    Ok(())
}

#[derive(Default)]
struct Stats { ok: usize, failed: usize }

fn extract_one(exe: &Exe, a: &Archive, e: &Entry, dir: &Path, n: &mut Stats) {
    let r = (|| -> Result<()> {
        let data = a.read(exe, e)?;
        std::fs::create_dir_all(dir)?;
        std::fs::write(dir.join(format!("{:016x}.{}", e.name, sniff(&data))), &data)?;
        Ok(())
    })();
    match r {
        Ok(()) => n.ok += 1,
        Err(err) => { n.failed += 1; eprintln!("{}/{:016x}: {err:#}", a.label, e.name) }
    }
}

fn extract(exe: &Exe, a: &Archive, out: &Path, pattern: &str, recursive: bool, n: &mut Stats) {
    let dir = out.join(a.label.replace('/', std::path::MAIN_SEPARATOR_STR));
    for e in &a.entries {
        if recursive && a.is_archive(e) {
            match a.nested(exe, e) {
                Ok(inner) => extract(exe, &inner, out, pattern, recursive, n),
                Err(err) => { n.failed += 1; eprintln!("{}/{:016x}: {err:#}", a.label, e.name) }
            }
        } else if glob(pattern, &label(a, e)) {
            extract_one(exe, a, e, &dir, n);
        }
    }
}

fn find(exe: &Exe, dir: &Path, pattern: &str) -> Result<()> {
    let mut files = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for f in std::fs::read_dir(&d).with_context(|| format!("reading {}", d.display()))? {
            let p = f?.path();
            if p.is_dir() { stack.push(p) } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("rpf")) { files.push(p) }
        }
    }
    files.sort();
    let out = &mut std::io::stdout().lock();
    for f in files {
        let rel = f.strip_prefix(dir).unwrap_or(&f).to_string_lossy().replace('\\', "/");
        let mut a = match Archive::open(exe, &f) { Ok(a) => a, Err(e) => { eprintln!("{rel}: {e:#}"); continue } };
        a.label = rel;
        find_in(exe, &a, pattern, out)?;
    }
    Ok(())
}

fn find_in(exe: &Exe, a: &Archive, pattern: &str, out: &mut dyn Write) -> Result<()> {
    for e in &a.entries {
        let name = format!("{}/{}", a.label, label(a, e));
        if glob(pattern, &name) || glob(pattern, &label(a, e)) {
            writeln!(out, "{name}")?;
        }
        if a.is_archive(e) {
            match a.nested(exe, e) { Ok(n) => find_in(exe, &n, pattern, out)?, Err(err) => eprintln!("{name}: {err:#}") }
        }
    }
    Ok(())
}

/// `*` and `?` wildcards, case-insensitive.
fn glob(p: &str, s: &str) -> bool {
    let (p, s): (Vec<char>, Vec<char>) = (p.to_lowercase().chars().collect(), s.to_lowercase().chars().collect());
    let (mut pi, mut si, mut star, mut mark) = (0, 0, None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == s[si]) { pi += 1; si += 1 }
        else if pi < p.len() && p[pi] == '*' { star = Some(pi); mark = si; pi += 1 }
        else if let Some(st) = star { pi = st + 1; mark += 1; si = mark }
        else { return false }
    }
    p[pi..].iter().all(|&c| c == '*')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_matches_wildcards() {
        assert!(glob("*", "a/b"));
        assert!(glob("*.RPF", "levels.rpf/0123.rpf"));
        assert!(glob("0123????", "01234567"));
        assert!(!glob("*.xml", "abc.rpf"));
    }

    #[test]
    fn contents_name_their_extension() {
        assert_eq!(sniff(b"9FPR...."), "rpf");
        assert_eq!(sniff(b"\xEF\xBB\xBF<?xml"), "xml");
        assert_eq!(sniff(b"PSIN\0\0"), "pso");
        assert_eq!(sniff(b"\x00\x01"), "bin");
    }

    /// Decodes up to 300 entries (under 64 MB) of every archive and nested archive in VICERPF_GAME_DIR.
    #[test]
    #[ignore = "reads gigabytes: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn decodes_a_sample_of_every_archive() {
        let Ok(dir) = std::env::var("VICERPF_GAME_DIR") else { return };
        let dir = PathBuf::from(dir);
        let exe = Exe::load(&dir.join("game_scarlett_master.exe")).unwrap();
        let (mut ok, mut bad) = (0, std::collections::BTreeMap::<String, (usize, String)>::new());
        fn walk(exe: &Exe, a: &Archive, ok: &mut usize, bad: &mut std::collections::BTreeMap<String, (usize, String)>) {
            for e in a.entries.iter().take(300) {
                if a.is_archive(e) {
                    walk(exe, &a.nested(exe, e).unwrap(), ok, bad);
                } else if e.size < 64 << 20 {
                    match a.read(exe, e) {
                        Ok(d) if d.len() as u64 == e.size => *ok += 1,
                        r => {
                            let why = r.map(|d| format!("size {} != {}", d.len(), e.size)).unwrap_or_else(|x| format!("{x:#}"));
                            let kind = why.split(" (").next().unwrap().to_string();
                            let slot = bad.entry(kind).or_insert((0, String::new()));
                            slot.0 += 1;
                            slot.1 = format!("{}/{:016x}: {why}", a.label, e.name);
                        }
                    }
                }
            }
        }
        let mut stack = vec![dir.clone()];
        while let Some(d) = stack.pop() {
            for f in std::fs::read_dir(d).unwrap() {
                let p = f.unwrap().path();
                if p.is_dir() { stack.push(p) } else if p.extension().is_some_and(|x| x == "rpf") { walk(&exe, &Archive::open(&exe, &p).unwrap(), &mut ok, &mut bad) }
            }
        }
        println!("decoded {ok}");
        for (kind, (n, eg)) in &bad { println!("FAILED {n}: {kind}\n    e.g. {eg}") }
    }

    /// Against a real package, when VICERPF_GAME_DIR names one (the folder of game_scarlett_master.exe).
    #[test]
    fn reads_the_real_startup_archive() {
        let Ok(dir) = std::env::var("VICERPF_GAME_DIR") else { return };
        let dir = PathBuf::from(dir);
        let exe = Exe::load(&dir.join("game_scarlett_master.exe")).unwrap();
        let a = Archive::open(&exe, &dir.join("appdata0.rpf")).unwrap();
        assert_eq!(a.entries.len(), 2);
        for e in &a.entries {
            let data = a.read(&exe, e).unwrap();
            assert_eq!((data.len() as u64, &data[..4]), (e.size, &b"PSIN"[..]));
        }
    }
}
