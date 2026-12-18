mod hash;
use hash::*;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};

/// Target hashes: a sorted vec + a bit filter on 26 bits for the hot path.
pub struct Targets {
    set: HashMap<u64, u32>, // hash -> folder index
    filt: Vec<u64>,
    pub folders: Vec<String>,
}
impl Targets {
    fn load(path: &str) -> Targets {
        let mut set = HashMap::new();
        let mut folders: Vec<String> = vec![];
        for l in BufReader::new(std::fs::File::open(path).unwrap()).lines() {
            let l = l.unwrap();
            let mut it = l.split('\t');
            let (h, f) = (it.next().unwrap(), it.next().unwrap_or(""));
            let h = u64::from_str_radix(h, 16).unwrap();
            let fi = match folders.iter().position(|x| x == f) {
                Some(i) => i,
                None => {
                    folders.push(f.to_string());
                    folders.len() - 1
                }
            };
            set.insert(h, fi as u32);
        }
        let mut filt = vec![0u64; 1 << 20];
        for h in set.keys() {
            let b = (h >> 20) as usize & ((1 << 26) - 1);
            filt[b >> 6] |= 1 << (b & 63);
        }
        Targets { set, filt, folders }
    }
    #[inline(always)]
    fn maybe(&self, h: u64) -> bool {
        let b = (h >> 20) as usize & ((1 << 26) - 1);
        self.filt[b >> 6] >> (b & 63) & 1 != 0
    }
    #[inline(always)]
    fn get(&self, h: u64) -> Option<u32> {
        if self.maybe(h) { self.set.get(&h).copied() } else { None }
    }
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("check") => check(&a[2..]),
        Some("tokens") => tokens(&a[2..]),
        Some("search") => search(&a[2..]),
        _ => eprintln!("speechgen check|tokens|search"),
    }
}

/// check TARGETS NAMEFILE [out] : hash every line (as is, lowercased, without ext, with .awc) and print hits
fn check(a: &[String]) {
    let t = Targets::load(&a[0]);
    let mut seen = HashSet::new();
    for l in BufReader::new(std::fs::File::open(&a[1]).unwrap()).lines() {
        let l = l.unwrap();
        let name = l.split('\t').next().unwrap().to_lowercase();
        let mut vars = vec![name.clone(), format!("{name}.awc")];
        if let Some(p) = name.rfind('.') { vars.push(name[..p].to_string()); }
        if let Some(p) = name.rfind('/') { vars.push(name[p + 1..].to_string()); }
        for v in vars {
            let h = name64(v.as_bytes());
            if let Some(f) = t.get(h) {
                if seen.insert(h) { println!("{v}\t{:016x}\t{}", h, t.folders[f as usize]); }
            }
        }
    }
}

fn tokens(_a: &[String]) {}


struct Cfg {
    toks: Vec<Vec<u8>>,
    first: Vec<Vec<u8>>,
    min_tok: usize,
    max_tok: usize,
    suffixes: Vec<Vec<u8>>,
    ext: bool,
    ext_only: bool,
}

fn arg<'a>(a: &'a [String], k: &str) -> Option<&'a str> {
    a.iter().position(|x| x == k).and_then(|i| a.get(i + 1)).map(|s| s.as_str())
}

/// search TARGETS --tokens FILE --top N --ntok MIN-MAX --num MAX --forms u,g,u2,u3,g2,g3,u4,g4 --letters --tails ac,gi
///        --threads N --round NAME --out hits.tsv [--ext]
/// Names: tokens joined by `_` (MIN..MAX of them), then an optional number (forms), then an optional
/// final `_x` (one letter, or a tail from --tails). Only a hash match to a target is written.
fn search(a: &[String]) {
    let t = Targets::load(&a[0]);
    let top: usize = arg(a, "--top").unwrap().parse().unwrap();
    let toks: Vec<Vec<u8>> = BufReader::new(std::fs::File::open(arg(a, "--tokens").unwrap()).unwrap())
        .lines().map(|l| l.unwrap().trim().to_lowercase().into_bytes()).filter(|l| !l.is_empty()).take(top).collect();
    let (mn, mx) = {
        let s = arg(a, "--ntok").unwrap_or("1-3");
        let mut it = s.split('-');
        let x: usize = it.next().unwrap().parse().unwrap();
        (x, it.next().map(|y| y.parse().unwrap()).unwrap_or(x))
    };
    let num: u32 = arg(a, "--num").unwrap_or("-1").parse::<i64>().unwrap().max(-1) as u32;
    let has_num = arg(a, "--num").is_some();
    let forms: Vec<&str> = arg(a, "--forms").unwrap_or("u,g").split(',').collect();
    let mut nums: Vec<Vec<u8>> = vec![vec![]];
    if has_num {
        let mut seen = HashSet::new();
        for n in 0..=num {
            for f in &forms {
                let (u, w) = (f.starts_with('u'), f[1..].parse::<usize>().unwrap_or(0));
                let s = format!("{}{:0w$}", if u { "_" } else { "" }, n, w = w);
                if seen.insert(s.clone()) { nums.push(s.into_bytes()); }
            }
        }
    }
    let mut ends: Vec<Vec<u8>> = vec![vec![]];
    if a.iter().any(|x| x == "--letters") { for c in b'a'..=b'z' { ends.push(vec![b'_', c]); } }
    if let Some(tl) = arg(a, "--tails") { for x in tl.split(',') { ends.push(format!("_{x}").into_bytes()); } }
    let mut suffixes = vec![];
    for n in &nums { for e in &ends { let mut v = n.clone(); v.extend(e); suffixes.push(v); } }
    let first: Vec<Vec<u8>> = match arg(a, "--first") {
        Some(f) => BufReader::new(std::fs::File::open(f).unwrap()).lines().map(|l| l.unwrap().trim().to_lowercase().into_bytes()).filter(|l| !l.is_empty()).collect(),
        None => toks.clone(),
    };
    let cfg = Cfg { toks, first, min_tok: mn, max_tok: mx, suffixes, ext: a.iter().any(|x| x == "--ext" || x == "--ext-only"), ext_only: a.iter().any(|x| x == "--ext-only") };
    let threads: usize = arg(a, "--threads").unwrap_or("4").parse().unwrap();
    let round = arg(a, "--round").unwrap_or("r").to_string();
    let out = arg(a, "--out").unwrap_or("hits.tsv").to_string();
    let space: u128 = (mn..=mx).map(|k| (cfg.first.len() as u128) * (cfg.toks.len() as u128).pow(k as u32 - 1)).sum::<u128>() * cfg.suffixes.len() as u128 * if cfg.ext && !cfg.ext_only { 2 } else { 1 };
    eprintln!("round {round}: {} tokens, {}-{} per name, {} suffixes, space {}", cfg.toks.len(), mn, mx, cfg.suffixes.len(), space);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).build().unwrap();
    let out = std::sync::Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(out).unwrap());
    let found = std::sync::atomic::AtomicU64::new(0);
    let n = cfg.toks.len();
    let nn = if mx == 1 { 1 } else { n.max(1) };
    let start = std::time::Instant::now();
    pool.install(|| {
        (0..cfg.first.len() * nn).into_par_iter().for_each(|i| {
            let (i1, i2) = (i / nn, i % nn);
            let mut buf: Vec<u8> = Vec::with_capacity(96);
            buf.extend(&cfg.first[i1]);
            if mx == 1 { if i2 == 0 { emit(&cfg, &t, &buf, &round, &out, &found) } return; }
            if mn <= 1 && i2 == 0 { emit(&cfg, &t, &buf, &round, &out, &found); }
            buf.push(b'_');
            buf.extend(&cfg.toks[i2]);
            rec(&cfg, &t, &mut buf, 2, &round, &out, &found);
        });
    });
    eprintln!("round {round}: done in {:?}, {} hits", start.elapsed(), found.load(std::sync::atomic::Ordering::Relaxed));
}

fn rec(cfg: &Cfg, t: &Targets, buf: &mut Vec<u8>, depth: usize, round: &str, out: &std::sync::Mutex<std::fs::File>, found: &std::sync::atomic::AtomicU64) {
    if depth >= cfg.min_tok { emit(cfg, t, buf, round, out, found); }
    if depth >= cfg.max_tok { return; }
    let l = buf.len();
    for tk in &cfg.toks {
        buf.push(b'_');
        buf.extend(tk);
        rec(cfg, t, buf, depth + 1, round, out, found);
        buf.truncate(l);
    }
}

#[inline]
fn emit(cfg: &Cfg, t: &Targets, p: &[u8], round: &str, out: &std::sync::Mutex<std::fs::File>, found: &std::sync::atomic::AtomicU64) {
    let nb = p.len() / 16;
    let mut st = State::default();
    for i in 0..nb { block(&mut st, &p[i * 16..i * 16 + 16]); }
    let ptail = &p[nb * 16..];
    let mut tb = [0u8; 64];
    tb[..ptail.len()].copy_from_slice(ptail);
    for ext in (if cfg.ext_only { 1 } else { 0 })..(if cfg.ext { 2 } else { 1 }) {
        for s in &cfg.suffixes {
            let mut l = ptail.len();
            tb[l..l + s.len()].copy_from_slice(s);
            l += s.len();
            if ext == 1 { tb[l..l + 4].copy_from_slice(b".awc"); l += 4; }
            let total = nb * 16 + l;
            let h = if l >= 16 {
                let mut s2 = st;
                block(&mut s2, &tb[0..16]);
                finish(s2, &tb[16..l], total)
            } else { finish(st, &tb[..l], total) };
            if t.maybe(h) {
                if let Some(f) = t.get(h) {
                    let mut name = p.to_vec();
                    name.extend(s);
                    if ext == 1 { name.extend(b".awc"); }
                    let mut o = out.lock().unwrap();
                    writeln!(o, "{}\t{:016x}\t{}\t{}", String::from_utf8_lossy(&name), h, t.folders[f as usize], round).unwrap();
                    found.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
    }
}
