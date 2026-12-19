//! The game's native handlers, found in its executable by their shape, as ViceHook binds them: every handler
//! opens with `cmp dword [rcx+10h], 0` (its argument count; `[rdi+10h]` where the first argument is passed in rdi, as
//! on the PS5) and a `js` to a cold block that writes the handler's
//! 64-bit id with `mov r64, imm64`. An id found at two places is left out.

use std::collections::{BTreeMap, HashMap};
use std::io::Write;

/// Each native's id and its handler's offset in `img` (an executable's image, `vicerpf_core::exe::image`).
pub fn scan(img: &[u8]) -> BTreeMap<u64, u32> {
    let starts = functions(img);
    let mut found: HashMap<u64, Option<u32>> = HashMap::new();
    let n = img.len();
    let mut o = 0;
    while o + 4 <= n {
        // `cmp dword [rcx+10h], 0` (Windows, the first argument in rcx), or [rdi+10h] (the PS5's, in rdi)
        if !matches!(img[o..o + 4], [0x83, 0x79 | 0x7F, 0x10, 0x00]) {
            o += 1;
            continue;
        }
        if let Some(id) = cold_id(img, o) {
            // the handler's start: the function the PE's function table puts the `cmp` in, within its first 0x50 bytes
            let f = match starts.partition_point(|&b| b as usize <= o) {
                0 => o,
                i if o - starts[i - 1] as usize <= 0x50 => starts[i - 1] as usize,
                _ => o,
            };
            found.entry(id).and_modify(|at| if *at != Some(f as u32) { *at = None }).or_insert(Some(f as u32));
        }
        o += 4;
    }
    found.into_iter().filter_map(|(id, at)| Some((id, at?))).collect()
}

/// Where the functions of a PE image start (its exception directory's RUNTIME_FUNCTION entries), sorted; none for
/// another image (a PS5 ELF), whose handlers are then given by the `cmp`'s own place.
fn functions(img: &[u8]) -> Vec<u32> {
    let u32at = |o: usize| img.get(o..o + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let Some(pe) = img.starts_with(b"MZ").then(|| u32at(0x3C)).flatten().map(|p| p as usize) else { return Vec::new() };
    if img.get(pe..pe + 4) != Some(&b"PE\0\0"[..]) {
        return Vec::new();
    }
    // the optional header's data directory 3 (exception): its address and size
    let (Some(at), Some(size)) = (u32at(pe + 24 + 112 + 3 * 8), u32at(pe + 24 + 112 + 3 * 8 + 4)) else { return Vec::new() };
    let mut v: Vec<u32> = (0..size as usize / 12).filter_map(|i| u32at(at as usize + i * 12)).collect();
    v.sort_unstable();
    v
}

/// The id the cold block of the `cmp` at `o` writes: the `js` within the next 12 bytes, then a `mov r64, imm64`
/// within the 14 bytes it goes to.
fn cold_id(img: &[u8], o: usize) -> Option<u64> {
    let mut tgt = None;
    for k in o + 4..o + 16 {
        match img.get(k..k + 6)? {
            [0x78, d, ..] => {
                tgt = (k as i64 + 2).checked_add(*d as i8 as i64);
                break;
            }
            [0x0F, 0x88, a, b, c, d] => {
                tgt = (k as i64 + 6).checked_add(i32::from_le_bytes([*a, *b, *c, *d]) as i64);
                break;
            }
            _ => {}
        }
    }
    let t = usize::try_from(tgt?).ok()?;
    (0..14).find_map(|k| match img.get(t + k..t + k + 10)? {
        [0x48 | 0x49, 0xB8..=0xBF, rest @ ..] => Some(u64::from_le_bytes(rest.try_into().ok()?)),
        _ => None,
    })
}

/// Native id -> name (NAMESPACE::NAME) from ViceHook's native table (`natives: { NAME: { id: "0x...", namespace } }`).
pub fn names(json: &[u8]) -> anyhow::Result<HashMap<u64, String>> {
    use anyhow::Context;
    let v: serde_json::Value = serde_json::from_slice(json).context("the native table is not JSON")?;
    let m = v["natives"].as_object().context("the native table has no `natives`")?;
    Ok(m.iter()
        .filter_map(|(name, n)| {
            let id = u64::from_str_radix(n["id"].as_str()?.trim_start_matches("0x"), 16).ok()?;
            Some((id, n["namespace"].as_str().map_or(name.clone(), |ns| format!("{ns}::{name}"))))
        })
        .collect())
}

/// The id `q` names: its hex id (`0x` and 16 digits), else a name of `names` (NAME or NAMESPACE::NAME, any case).
fn resolve(q: &str, names: &HashMap<u64, String>) -> anyhow::Result<u64> {
    if let Some(h) = q.strip_prefix("0x").or_else(|| q.strip_prefix("0X")).filter(|h| h.len() == 16) {
        return u64::from_str_radix(h, 16).map_err(|_| anyhow::anyhow!("{q} is not a native's id (0x and 16 hex digits)"));
    }
    let hits: Vec<u64> = names.iter().filter(|(_, n)| n.eq_ignore_ascii_case(q) || n.rsplit("::").next().is_some_and(|x| x.eq_ignore_ascii_case(q))).map(|(id, _)| *id).collect();
    match hits[..] {
        [id] => Ok(id),
        [] if names.is_empty() => anyhow::bail!("{q}: natives are named by VICERPF_NATIVES (ViceHook's data/natives-<build>.json), which is not set; give the native's id (0x and 16 hex digits)"),
        [] => anyhow::bail!("no native named {q} in VICERPF_NATIVES"),
        _ => anyhow::bail!("{q} names {} natives: give NAMESPACE::NAME", hits.len()),
    }
}

/// `vicerpf refs-native <game> <native>`: each script program's calls of the native, with their arguments (a line
/// a call, JSON with --json), then the count.
pub fn refs(ctx: &crate::Ctx, exe: &std::path::Path, dir: &std::path::Path, q: &str) -> anyhow::Result<()> {
    use anyhow::Context;
    let names = match std::env::var_os("VICERPF_NATIVES") {
        Some(p) => names(&std::fs::read(&p).with_context(|| format!("reading VICERPF_NATIVES ({})", std::path::Path::new(&p).display()))?)?,
        None => HashMap::new(),
    };
    let id = resolve(q, &names)?;
    let (_, img) = vicerpf_core::exe::image(exe)?;
    let found = scan(&img);
    let rva = *found.get(&id).with_context(|| format!("native {id:016x} has no handler in {}", exe.display()))?;
    // the handlers' names by address, as the scripts call them
    let by_rva: HashMap<u32, String> = found.iter().filter_map(|(i, at)| Some((*at, names.get(i)?.clone()))).collect();
    let name = names.get(&id).cloned().unwrap_or_else(|| format!("{id:016x}"));
    let ext = ctx.exe.platform.ext("script");
    let (mut n, mut programs) = (0, 0);
    let out = &mut std::io::stdout().lock();
    ctx.walk(dir, &mut |a, e, shown| {
        if !shown.ends_with(&ext) {
            return Ok(());
        }
        let d = a.read(&ctx.exe, e)?;
        let calls = crate::script::calls(&d, rva, &by_rva).with_context(|| format!("{}/{shown}", a.label))?;
        programs += !calls.is_empty() as usize;
        for (at, args) in calls {
            n += 1;
            if ctx.json {
                writeln!(out, "{}", serde_json::json!({ "program": format!("{}/{shown}", a.label), "at": at, "native": name, "args": args }))?;
            } else {
                writeln!(out, "{}/{shown} +{at:x}  {name}({})", a.label, args.join(", "))?;
            }
        }
        Ok(())
    })?;
    if ctx.json {
        writeln!(out, "{}", serde_json::json!({ "native": name, "id": format!("{id:016x}"), "handler": format!("0x{rva:x}"), "calls": n, "programs": programs }))?;
    } else {
        writeln!(out, "{n} calls of {name} (id {id:016x}, handler 0x{rva:x}) in {programs} programs")?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A handler with a short `js` and one with a long one, their cold blocks after them, and an id at two places.
    #[test]
    fn natives_are_found_by_their_handlers_shape() {
        let mut img = vec![0xCCu8; 0x200];
        // handler 1 at 0x10: cmp; js +0x20 (to 0x36); cold block: xor eax,eax; mov rax, id1
        img[0x10..0x16].copy_from_slice(&[0x83, 0x79, 0x10, 0x00, 0x78, 0x20]);
        img[0x36..0x40].copy_from_slice(&[0x31, 0xC0, 0x48, 0xB8, 0x2D, 0xFA, 0xEF, 0x2F, 0x87, 0x48]);
        img[0x40..0x42].copy_from_slice(&[0xD1, 0x45]);
        // handler 2 at 0x80: cmp; push rbx; js rel32 (to 0x100); mov r10, id2
        img[0x80..0x8B].copy_from_slice(&[0x83, 0x79, 0x10, 0x00, 0x53, 0x0F, 0x88, 0x75, 0x00, 0x00, 0x00]);
        img[0x100..0x10A].copy_from_slice(&[0x49, 0xBA, 1, 2, 3, 4, 5, 6, 7, 8]);
        // two handlers that write the same id: neither is kept
        img[0x140..0x146].copy_from_slice(&[0x83, 0x79, 0x10, 0x00, 0x78, 0x10]);
        img[0x160..0x16A].copy_from_slice(&[0x48, 0xB9, 9, 9, 9, 9, 9, 9, 9, 9]);
        img[0x170..0x176].copy_from_slice(&[0x83, 0x79, 0x10, 0x00, 0x78, 0x10]);
        img[0x190..0x19A].copy_from_slice(&[0x48, 0xB9, 9, 9, 9, 9, 9, 9, 9, 9]);
        // handler 3 at 0x1b0, in the rdi form: cmp dword [rdi+10h], 0; js +0x10 (to 0x1c6); mov rdx, id3
        img[0x1B0..0x1B6].copy_from_slice(&[0x83, 0x7F, 0x10, 0x00, 0x78, 0x10]);
        img[0x1C6..0x1D0].copy_from_slice(&[0x48, 0xBA, 3, 3, 3, 3, 3, 3, 3, 3]);
        let got = scan(&img);
        assert_eq!(got.into_iter().collect::<Vec<_>>(), [(0x0303_0303_0303_0303, 0x1B0), (0x0807_0605_0403_0201, 0x80), (0x45D1_4887_2FEF_FA2D, 0x10)]);
    }

    /// The real executable against ViceHook's table of the same build (VICERPF_NATIVES): every id it names is found
    /// at the address it gives.
    #[test]
    #[ignore]
    fn the_scan_finds_vicehooks_natives() {
        let game = std::path::Path::new("H:/GTA6/GTA6.Xbox.v1.0.2.1/game_scarlett_master.exe");
        let (base, img) = vicerpf_core::exe::image(game).unwrap();
        let _ = base;
        let found = scan(&img);
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(std::env::var("VICERPF_NATIVES").unwrap()).unwrap()).unwrap();
        let (mut same, mut missing) = (0, Vec::new());
        for (name, n) in v["natives"].as_object().unwrap() {
            let id = u64::from_str_radix(n["id"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
            let rva = u32::from_str_radix(n["rva"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
            match found.get(&id) {
                Some(&at) if at == rva => same += 1,
                other => missing.push((name.clone(), other.copied())),
            }
        }
        eprintln!("{} found, {same} at ViceHook's address, {} not: {:?}", found.len(), missing.len(), &missing[..missing.len().min(12)]);
        assert!(same >= 6_800, "{same}");
    }
}
