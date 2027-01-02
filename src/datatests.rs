//! The tests of vicerpf-core's `data` modules (psin, pso, texttable, rbf, patch) that need this program: those that
//! read the game's files (VICERPF_GAME_DIR, `crate::tests::game`).

mod pso {
    use crate::psin::Dict;
    use std::collections::{BTreeMap, HashSet};
    use vicerpf_core::pso::*;

    /// With VICERPF_GAME_DIR: every PSIN file of the package (type 11 entries stored as files), by top
    /// archive: roots that are not the first block; files whose XML leaves blocks unreached (none of
    /// its values or containers in them), before (from the first block, maps as hex) and after, and
    /// those blocks; every file that converts comes back byte for byte and an edited value reads back;
    /// and the values shown as hex, by member type.
    #[test]
    #[ignore = "reads every PSIN file of the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn psin_survey() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let none = |_: u32| None;
        let dict = Dict(&none);
        let cols = ["PSIN files", "with a schema", "binary XML", "root not block 1", "XML before", "files with blocks unreached before", "XML after", "files with blocks unreached after", "back byte for byte", "edited", "blocks unreached before", "after", "older form"];
        let (mut rows, mut hex, mut failed) = (BTreeMap::<String, [usize; 13]>::new(), BTreeMap::<u8, [usize; 2]>::new(), Vec::new());
        for a in ctx.archives(&dir).unwrap() {
            let row = rows.entry(a.label.split('/').next().unwrap().to_string()).or_default();
            for e in a.entries.iter().filter(|e| e.ty == Some(11) && e.virt == 0 && !a.is_archive(e)) {
                let what = format!("{}/{:016x}", a.label, e.name);
                let data = match a.read(&ctx.exe, e) {
                    Ok(d) => d,
                    Err(x) => { failed.push(format!("{what}: {x:#}")); continue }
                };
                if !data.starts_with(b"PSIN") { continue }
                row[0] += 1;
                if crate::psin::PsinContainer::parse(&data).is_ok_and(|c| c.dom.is_some()) { row[2] += 1 }
                let Some(doc) = Doc::parse(&data, 0).unwrap_or_else(|x| panic!("{what}: {x:#}")) else { continue };
                row[1] += 1;
                row[12] += doc.be as usize;
                row[3] += doc.root.is_some_and(|r| r.1 != doc.blocks[0].1) as usize;
                for (i, (old, ok)) in [(true, doc.first().is_some() && !doc.be), (false, doc.root.is_some())].into_iter().enumerate() {
                    if !ok { continue }
                    let out = doc.walk(old).unwrap_or_else(|x| panic!("{what}: {x:#}"));
                    // blocks of some bytes that no value or container of the XML is in
                    let hit: HashSet<usize> = out.seen.iter().map(|&at| doc.blocks.partition_point(|b| b.1 <= at)).collect();
                    let unreached = (1..=doc.blocks.len()).filter(|&i| doc.blocks[i - 1].2 > 0 && !hit.contains(&i)).count();
                    row[4 + 2 * i] += 1;
                    row[5 + 2 * i] += (unreached > 0) as usize;
                    row[10 + i] += unreached;
                    for l in out.leaves.iter().filter(|l| !doc.decoded(l.ty)) {
                        hex.entry(l.ty).or_default()[i] += 1;
                    }
                }
                let Some(x) = to_xml(&data, 0, &dict).unwrap_or_else(|x| panic!("{what}: {x:#}")) else { continue };
                assert!(apply(&data, 0, &x).unwrap() == data, "{what}");
                let mut c = data.clone();
                checksum(&mut c);
                assert!(c == data, "{what}: checksum");
                row[8] += 1;
                // the first 1, changed, reads back
                if let Some(i) = x.find(">1<") {
                    let y = format!("{}>2<{}", &x[..i], &x[i + 3..]);
                    if let Ok(e) = apply(&data, 0, &y) {
                        assert!(e != data && to_xml(&e, 0, &dict).unwrap().unwrap() == y, "{what}");
                        row[9] += 1;
                    }
                }
            }
        }
        rows.retain(|_, r| r[0] > 0);
        println!("| archive | {} |\n|---|{}", cols.join(" | "), "---|".repeat(cols.len()));
        for (a, r) in &rows {
            println!("| {a} | {} |", r.map(|n| n.to_string()).join(" | "));
        }
        println!("\n| member type (0: a reference or container not followed) | values as hex before | after |\n|---|---|---|");
        for (t, [b, a]) in &hex {
            println!("| {t} | {b} | {a} |");
        }
        for f in &failed { println!("FAILED {f}") }
        assert!(failed.is_empty() && rows.values().any(|r| r[8] > 0));
    }

    /// The package's hash maps (VICERPF_GAME_DIR, one entry in 23) keep each key where `paired` puts one: in its group, or the
    /// next with room when that is full, its slots taken from the first on, the groups a power of two, 7/8 full at most.
    #[test]
    #[ignore]
    fn the_games_hash_maps_keep_their_keys_in_place() {
        use rayon::prelude::*;
        let Some((dir, ctx)) = crate::tests::game() else { return };
        // a sample of the entries: maps, pairs, maps whose slots skip one, groups not a power of two, pairs past a group with
        // room, maps over 7/8 full
        let mut n = [0usize; 6];
        for a in ctx.archives(&dir).unwrap() {
            let got: Vec<[usize; 6]> = a.entries.par_iter().filter(|e| !a.is_archive(e) && e.size < 64 << 20 && e.name % 23 == 0).filter_map(|e| {
                let b = a.read(&ctx.exe, e).ok()?;
                let doc = Doc::parse(&b, e.virt).ok()??;
                let mut n = [0; 6];
                for m in own_all(&doc, false).ok()?.2 {
                    let groups = doc.num(m.at, 4).unwrap() as usize;
                    let (_, t, _) = doc.reference(doc.ref_at(m.at + 8).unwrap()).unwrap().unwrap();
                    let step = 16 + 16 * m.pair;
                    n[0] += 1;
                    n[1] += m.slots.len();
                    n[2] += (0..groups).any(|g| (1..16).any(|k| b[t + g * step + k] != 0x80 && b[t + g * step + k - 1] == 0x80)) as usize;
                    n[3] += !groups.is_power_of_two() as usize;
                    let full = |g: usize| (0..16).all(|k| b[t + g * step + k] != 0x80);
                    for &s in &m.slots {
                        let (at, home) = ((s - t) / step, (key_hash(m.key.ty, doc.num(s, m.klen).unwrap()) >> 7) as usize % groups);
                        n[4] += (0..groups).map(|i| (home + i) % groups).take_while(|&g| g != at).any(|g| !full(g)) as usize;
                    }
                    n[5] += (m.slots.len() * 8 > groups * 16 * 7) as usize;
                }
                Some(n)
            }).collect();
            got.iter().for_each(|g| (0..6).for_each(|i| n[i] += g[i]));
        }
        println!("maps: {n:?}");
        assert!(n[0] > 1000 && n[2..] == [0; 4], "{n:?}");
    }

    /// The mount table (VICERPF_GAME_DIR: appdata0.rpf/install.dat) comes back byte for byte from its own XML, and takes a
    /// new row: a copy of core_licenses' pack row under another key, in its place, every other row as it was.
    #[test]
    #[ignore]
    fn the_mount_table_gets_a_row() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let (a, e) = ctx.open(&format!("{}/appdata0.rpf/install.dat", dir.to_string_lossy().replace('\\', "/"))).unwrap();
        let d = a.read(&ctx.exe, &e.unwrap()).unwrap();
        let none = |_: u32| None;
        let xml = |d: &[u8]| to_xml(d, 0, &Dict(&none)).unwrap().unwrap();
        let x = xml(&d);
        assert_eq!(apply(&d, 0, &x).unwrap(), d, "unchanged, byte for byte");
        let i = x.find("    <Item key=\"0x3F79597D\">").unwrap();
        let j = i + x[i..].find("\n    </Item>\n").unwrap() + "\n    </Item>\n".len();
        // 0x80: group 1, which has 6 of its 16 places taken
        let row = x[i..j].replace("0x3F79597D", "0x00000080").replace("0xC296A70A", "0x00000076");
        let g = apply(&d, 0, &format!("{}{}{}", &x[..j], row.replace("<Item key", "<Item new=\"1\" key"), &x[j..])).unwrap();
        let y = xml(&g);
        assert_eq!(y.matches(&row).count(), 1);
        assert_eq!(y.replacen(&row, "", 1), x);
        assert_eq!(apply(&g, 0, &y).unwrap(), g);
    }

    /// In the game's sorted maps (VICERPF_GAME_DIR, all of them) every key's place among the others is the one it has.
    #[test]
    #[ignore]
    fn the_games_map_keys_go_to_their_own_places() {
        use rayon::prelude::*;
        let Some((dir, ctx)) = crate::tests::game() else { return };
        // maps with items, those in no order, keys looked at, keys whose place is another one, keys with no place
        let mut n = [0usize; 5];
        let mut odd = Vec::new();
        for a in ctx.archives(&dir).unwrap() {
            let got: Vec<([usize; 5], Vec<String>)> = a.entries.par_iter().filter(|e| !a.is_archive(e) && e.size < 64 << 20).filter_map(|e| {
                let b = a.read(&ctx.exe, e).ok()?;
                let doc = Doc::parse(&b, e.virt).ok()??;
                let (mut n, mut odd) = ([0; 5], Vec::new());
                for m in own_arrays(&doc).ok()?.1.iter().flatten().filter(|m| m.ty == 113 && m.count > 0) {
                    let (key, mem) = doc.map_key(m.el.extra).unwrap();
                    let (_, base, _) = doc.reference(m.refr).unwrap().unwrap();
                    let len = size(mem.ty).unwrap_or(8);
                    let keys: Vec<i128> = (0..m.count).map(|i| {
                        let t = doc.show(base + i * m.stride + mem.off as usize, mem.ty, len, mem.extra, None);
                        key.read(&t).unwrap_or_else(|| panic!("a key of type {}: {t}", mem.ty))
                    }).collect();
                    n[0] += 1;
                    if key.place(&keys, keys[0]).is_none() {
                        n[1] += 1;
                        continue;
                    }
                    // up to 64 keys of a map
                    for i in (0..m.count).step_by(m.count.div_ceil(64)) {
                        let mut rest = keys.clone();
                        let k = rest.remove(i);
                        n[2] += 1;
                        match key.place(&rest, k) {
                            // equal ones: after the last
                            Some(p) if p == i + keys[i + 1..].iter().take_while(|&&x| x == k).count() => {}
                            Some(_) => {
                                n[3] += 1;
                                odd.push(format!("{}/{:016x} type {}: {k} among {:?}", a.label, e.name, mem.ty, &rest[..rest.len().min(6)]));
                            }
                            None => n[4] += 1,
                        }
                    }
                }
                Some((n, odd))
            }).collect();
            for (g, o) in got {
                (0..5).for_each(|i| n[i] += g[i]);
                odd.extend(o);
            }
        }
        println!("maps: {n:?}");
        odd.iter().take(40).for_each(|o| println!("{o}"));
        assert!(n[0] > 1000 && n[3] == 0 && n[4] == 0, "{n:?}");
    }
}

mod pso_build {
    use crate::psin::Dict;
    use vicerpf_core::pso::build::build;
    use vicerpf_core::pso::build::tests::{values, xml};
    use vicerpf_core::pso::{resource, to_xml};

    /// With VICERPF_GAME_DIR: map files, type files and room files of the game built new from their XML, each with
    /// itself as the donor, give the same XML back; every region is whole structures, in one memory block.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn the_games_map_files_built_new_hold_the_same() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        use std::collections::BTreeMap;
        let every: usize = std::env::var("VICERPF_SURVEY_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(100);
        let (mut same, mut why, mut sizes, mut nth) = (BTreeMap::<u8, usize>::new(), BTreeMap::<String, (usize, String)>::new(), [0usize; 2], 0);
        for a in ctx.archives(&dir).unwrap() {
            for e in a.entries.iter().filter(|e| e.virt > 0 && matches!(e.ty, Some(11 | 73))) {
                nth += 1;
                if nth % every != 0 { continue }
                let Ok(d) = a.read(&ctx.exe, e) else { continue };
                if d.get(0x10..0x14) != Some(b"0DRP") || crate::texttable::entries(&d).is_ok_and(|t| t.is_some()) { continue }
                let Ok(Some(x)) = to_xml(&d, e.virt, &Dict(&|_| None)) else { continue };
                match build(&d, e.virt, &x) {
                    Ok((b, virt)) => {
                        assert_eq!(values(&xml(&b, virt)), values(&x), "{}/{}", a.label, ctx.name(e));
                        assert_eq!(resource::cut_region(&b, virt as usize), None);
                        let doc = resource::parse(&b, virt as usize).unwrap();
                        // no kind of block that the game's own file does not have
                        let was = resource::parse(&d, e.virt as usize).unwrap();
                        assert!(doc.blocks.iter().all(|b| was.blocks.iter().any(|w| w.0 == b.0)), "{}/{}", a.label, ctx.name(e));
                        assert!(doc.blocks.iter().all(|b| doc.structs.get(&b.0).is_none_or(|s| s.0 == 0 || b.2 % s.0 as usize == 0)));
                        *same.entry(e.ty.unwrap()).or_default() += 1;
                        sizes[0] += d.len();
                        sizes[1] += b.len();
                    }
                    Err(err) => {
                        let w = format!("{err:#}").split(' ').filter(|w| !w.starts_with("(line") && !w.ends_with("):")).collect::<Vec<_>>().join(" ");
                        why.entry(w).or_insert((0, format!("{}/{}", a.label, ctx.name(e)))).0 += 1;
                    }
                }
            }
        }
        println!("built the same, by entry type: {same:?}; bytes {sizes:?}");
        for (w, n) in &why { println!("REFUSED {n:?} {w}") }
        // what can't be built is a type that is not known well enough, less than a third of the files
        let (same, not) = (same.values().sum::<usize>(), why.values().map(|n| n.0).sum::<usize>());
        assert!(same > 100 && not * 3 < same + not, "{same} built, {not} not");
    }
}

mod pso_resource {
    use crate::psin::Dict;
    use std::collections::BTreeMap;
    use vicerpf_core::pso::{self, apply, resource, to_xml};

    /// With VICERPF_GAME_DIR: no region of the package's PSO resources lies across two memory blocks, and many
    /// resources have two, so the rule `cut_region` checks is the game's own. Then the longest region of each one
    /// up to 4 MiB is grown by a little and past the next 64 KiB: still none does, with no more blocks than before.
    #[test]
    #[ignore = "reads the PSO resources of the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn no_region_of_the_game_lies_across_two_memory_blocks() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let (mut read, mut two, mut grown, mut padded, mut bad) = (0usize, 0usize, 0usize, 0usize, Vec::new());
        let parts = |n: usize| (n & 0x7FFF_0000 != 0) as usize + (n & 0xFFF0 != 0) as usize;
        for a in ctx.archives(&dir).unwrap() {
            for e in a.entries.iter().filter(|e| e.virt > 0 && e.ty.is_some_and(|t| [11u8, 73, 74, 87, 93, 94, 108, 111, 113, 115].contains(&t))) {
                let Ok(d) = a.read(&ctx.exe, e) else { continue };
                let virt = e.virt as usize;
                if d.get(0x10..0x14) != Some(b"0DRP") || resource::parse(&d, virt).is_err() { continue }
                read += 1;
                two += [virt, d.len() - virt].iter().any(|&n| n > 0x1_0000 && n % 0x1_0000 != 0) as usize;
                bad.extend(resource::cut_region(&d, virt).map(|w| format!("{}/{}: {w}", a.label, ctx.name(e))));
                let doc = resource::parse(&d, virt).unwrap();
                let Some((i, len)) = doc.blocks.iter().enumerate().filter(|(_, b)| b.1 < virt && b.2 > 0).map(|(i, b)| (i, b.2)).max_by_key(|x| x.1) else { continue };
                if d.len() > 4 << 20 { continue }
                for extra in [0x10, (virt + len).next_multiple_of(0x1_0000) - (virt + len) + 0x4010] {
                    let (out, nv, _, _) = pso::append(&doc, &d, virt, i + 1, &vec![0; extra], doc.unit(i + 1)).unwrap();
                    let (out, nv) = pso::padded(&out, virt, nv).unwrap();
                    grown += 1;
                    padded += (nv - virt >= len + extra + 0x1000) as usize;
                    let why = resource::cut_region(&out, nv).or((parts(nv) > parts(virt)).then(|| format!("0x{nv:x} bytes take more blocks than 0x{virt:x}")));
                    bad.extend(why.map(|w| format!("{}/{} grown by 0x{extra:x}: {w}", a.label, ctx.name(e))));
                }
            }
        }
        println!("{read} resources read, {two} with a block in two parts, {grown} grown ones made, {padded} of them padded, {} with a region across", bad.len());
        assert!(two > 1000 && padded > 1000 && bad.is_empty(), "{:?}", bad.iter().take(5).collect::<Vec<_>>());
    }

    /// With VICERPF_GAME_DIR: the PSO resources of the package (`0DRP` at +0x10), by top archive and
    /// entry type. Read whole: every resource of the types whose stores are PSO stores (11, 73, 87, 93,
    /// 94, 108, 111, 113, 115; docs/FORMAT.md, Entry types) and of type 74 (a first pass found all of its
    /// resources sampled to be PSO); of every other resource type the first 20 of each archive, to show
    /// they hold none. Each is a text table (stays JSON), or converts whole
    /// (no value as hex), or in part (values as hex, counted by member type), or not at all (why); every
    /// one that converts comes back byte for byte, and an edited value reads back. With
    /// VICERPF_SURVEY_EVERY=n only every n-th resource of the PSO types of each top archive and type is
    /// read (the first of each among them), and no other type.
    #[test]
    #[ignore = "reads the PSO resources of the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored --nocapture"]
    fn pso_resource_survey() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let none = |_: u32| None;
        let pso = [11u8, 73, 74, 87, 93, 94, 108, 111, 113, 115];
        let cols = ["resources read", "0DRP", "text tables", "whole", "in part", "not at all", "back byte for byte", "edited"];
        let (mut rows, mut hex, mut why, mut sampled) = (BTreeMap::<(String, u8), [usize; 8]>::new(), BTreeMap::<u8, usize>::new(), BTreeMap::<String, usize>::new(), BTreeMap::<u8, [usize; 2]>::new());
        let mut failed = Vec::new();
        // what one entry gave: 0 not 0DRP, 1 text table, 2 whole, 3 in part, 4 not at all (why), 5 a read
        // failure; back byte for byte; edited; values as hex by member type
        type Got = (u8, String, bool, bool, Vec<u8>);
        let one = |data: &[u8], virt: u64, what: &str| -> Got {
            let dict = Dict(&none);
            if data.get(0x10..0x14) != Some(b"0DRP") || data.starts_with(b"PSIN") { return (0, String::new(), false, false, Vec::new()) }
            if crate::texttable::entries(data).is_ok_and(|t| t.is_some()) { return (1, String::new(), false, false, Vec::new()) }
            let x = match to_xml(data, virt, &dict) {
                Ok(Some(x)) => x,
                Ok(None) => return (4, "no root structure".into(), false, false, Vec::new()),
                // the reason without its numbers, so that alike ones count together
                Err(err) => return (4, format!("{err:#}").split(' ').map(|w| if w.contains("0x") { "N" } else { w }).collect::<Vec<_>>().join(" "), false, false, Vec::new()),
            };
            let doc = pso::Doc::parse(data, virt).unwrap().unwrap();
            let hex: Vec<u8> = doc.walk(false).unwrap().leaves.iter().filter(|l| !doc.decoded(l.ty)).map(|l| l.ty).collect();
            assert!(apply(data, virt, &x).unwrap() == data, "{what}");
            let mut edited = false;
            if let Some(i) = x.find(">1<") {
                let y = format!("{}>2<{}", &x[..i], &x[i + 3..]);
                if let Ok(e) = apply(data, virt, &y) {
                    assert!(e != data && to_xml(&e, virt, &dict).unwrap().unwrap() == y, "{what}");
                    edited = true;
                }
            }
            (if hex.is_empty() { 2 } else { 3 }, String::new(), true, edited, hex)
        };
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
        let t0 = std::time::Instant::now();
        let every: usize = std::env::var("VICERPF_SURVEY_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
        let mut seen = BTreeMap::<(String, u8), usize>::new();
        for a in ctx.archives(&dir).unwrap() {
            use rayon::prelude::*;
            let top = a.label.split('/').next().unwrap().to_string();
            let mut per = BTreeMap::<u8, usize>::new();
            let mut todo: Vec<_> = a.entries.iter().filter(|e| e.virt > 0 && !a.is_archive(e)).filter(|e| {
                let Some(ty) = e.ty else { return false };
                if every > 1 {
                    let s = seen.entry((top.clone(), ty)).or_default();
                    *s += 1;
                    return pso.contains(&ty) && (*s - 1) % every == 0;
                }
                let k = per.entry(ty).or_default();
                *k += 1;
                pso.contains(&ty) || *k <= 20
            }).collect();
            todo.sort_by_key(|e| e.offset);
            let got: Vec<(u8, Result<Got, String>)> = pool.install(|| todo.par_iter().map(|e| {
                let what = format!("{}/{:016x}", a.label, e.name);
                let t = std::time::Instant::now();
                let g = a.read(&ctx.exe, e).map(|d| one(&d, e.virt, &what)).map_err(|x| format!("{what}: {x:#}"));
                if t.elapsed().as_secs() >= 10 { eprintln!("slow: {what} {:?}", t.elapsed()) }
                (e.ty.unwrap(), g)
            }).collect());
            for (ty, g) in got {
                let (k, w, back, edited, hx) = match g { Ok(g) => g, Err(f) => { failed.push(f); continue } };
                if !pso.contains(&ty) {
                    let s = sampled.entry(ty).or_default();
                    s[0] += 1;
                    s[1] += (k > 0) as usize;
                }
                let row = rows.entry((top.clone(), ty)).or_default();
                row[0] += 1;
                if k == 0 { continue }
                row[1] += 1;
                row[k as usize + 1] += 1;
                row[6] += back as usize;
                row[7] += edited as usize;
                if k == 4 { *why.entry(w).or_default() += 1 }
                hx.into_iter().for_each(|t| *hex.entry(t).or_default() += 1);
            }
            if !todo.is_empty() { eprintln!("{:?} {} {}", t0.elapsed(), a.label, todo.len()) }
        }
        rows.retain(|_, r| r[1] > 0);
        println!("| archive | type | {} |\n|---|---|{}", cols.join(" | "), "---|".repeat(cols.len()));
        for ((a, t), r) in &rows {
            println!("| {a} | {t} | {} |", r.map(|n| n.to_string()).join(" | "));
        }
        println!("\n| member type | values as hex |\n|---|---|");
        for (t, n) in &hex { println!("| {t} | {n} |") }
        println!("\n| not converted, why | resources |\n|---|---|");
        for (w, n) in &why { println!("| {w} | {n} |") }
        println!("\nother resource types, read / with 0DRP (the first 20 of each archive): {sampled:?}");
        for f in &failed { println!("FAILED {f}") }
        assert!(failed.is_empty() && rows.values().any(|r| r[6] > 0));
    }
}

mod texttable {
    use std::collections::HashMap;
    use vicerpf_core::texttable::tests::map_of;
    use vicerpf_core::texttable::*;

    /// Every text table of the package (VICERPF_GAME_DIR) has its map laid out as `insert` and
    /// `lookup` take it: each key's control byte is its low 7 bits, it is in its home group or past
    /// full groups only, the lookup finds it, and the root holds the groups and the values; and each
    /// takes three new labels, found by the lookup, its own labels unchanged.
    #[test]
    #[ignore]
    fn every_table_s_map_is_laid_out_as_this_module_writes_it() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let (mut tables, mut keys) = (0, 0);
        for a in ctx.archives(&dir).unwrap() {
            let mut all = Vec::new();
            ctx.nested_all(a, &mut all);
            for a in all {
                for e in a.entries.iter().filter(|e| !a.is_archive(e)) {
                    let Ok(d) = a.read(&ctx.exe, e) else { continue };
                    if !is_table(&d) || crate::convert::pso_resource(&d) {
                        continue;
                    }
                    let Ok(Some(l)) = layout(&d) else { continue };
                    let name = format!("{}/{}", a.label, ctx.name(e));
                    let (m_at, m_len) = l.map;
                    assert_eq!(m_len % GROUP, 0, "{name}");
                    let groups = m_len / GROUP;
                    assert!(groups.is_power_of_two(), "{name}: {groups} groups");
                    let map = &d[m_at..m_at + m_len];
                    let full = |g: usize| !map[GROUP * g..GROUP * g + 16].contains(&0x80);
                    for g in 0..groups {
                        for s in 0..16 {
                            if map[GROUP * g + s] == 0x80 {
                                continue;
                            }
                            let key = rd32(map, GROUP * g + 16 + 16 * s).unwrap();
                            assert_eq!(map[GROUP * g + s], (key & 0x7F) as u8, "{name}: control byte of 0x{key:08X}");
                            let home = (key as usize >> 7) & (groups - 1);
                            let far = (g + groups - home) % groups;
                            assert!((0..far).all(|j| full((home + j) % groups)), "{name}: 0x{key:08X} past a group with room");
                            assert!(lookup(map, key).is_some(), "{name}: 0x{key:08X} not found");
                            keys += 1;
                        }
                    }
                    let root = l.root.unwrap_or_else(|| panic!("{name}: no root"));
                    let used = (0..groups).map(|g| map[GROUP * g..GROUP * g + 16].iter().filter(|&&c| c != 0x80).count()).sum::<usize>();
                    assert_eq!((rd32(&d, root), rd32(&d, root + 4)), (Some(groups as u32), Some(used as u32)), "{name}: root");
                    let n = l.values.2 / 16;
                    if used + 3 <= groups * 16 * 7 / 8 {
                        let new: Vec<(u32, String)> = (0..3).map(|i| (vicerpf_core::hash::joaat(&format!("vicerpf_test_label_{i}")), format!("new {i}"))).collect();
                        let e = apply(&d, &new).unwrap();
                        let (em, el) = map_of(&e);
                        for (j, (k, _)) in new.iter().enumerate() {
                            assert!(lookup(&e[em..em + el], *k).is_some_and(|v| v >= n as u64), "{name}: new label {j}");
                        }
                        let before: HashMap<u32, String> = entries(&d).unwrap().unwrap().into_iter().collect();
                        let after: HashMap<u32, String> = entries(&e).unwrap().unwrap().into_iter().collect();
                        assert!(before.iter().all(|(k, v)| after.get(k) == Some(v)), "{name}: a label changed");
                        assert_eq!(after.len(), before.len() + 3, "{name}");
                        assert_eq!(rd32(&e, layout(&e).unwrap().unwrap().root.unwrap() + 4), Some(used as u32 + 3), "{name}: root count");
                    }
                    tables += 1;
                }
            }
        }
        eprintln!("{tables} tables, {keys} keys");
        assert!(tables > 1000);
    }
}

mod rbf {
    use vicerpf_core::rbf::*;

    /// Every RBF0 entry of the package in VICERPF_GAME_DIR, counted by archive: the entries of type zmt
    /// (decoded, whatever their form) and every other entry stored as is (its first four bytes). Each
    /// must parse to its last byte, convert and come back byte for byte. Entries of other types that
    /// are compressed or encrypted are not looked at.
    #[test]
    #[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release rbf_entries -- --ignored --nocapture"]
    fn rbf_entries_of_the_package() {
        let Some(dir) = std::env::var_os("VICERPF_GAME_DIR").map(std::path::PathBuf::from) else { return };
        let ctx = crate::Ctx { exe: vicerpf_core::exe::Exe::load(&dir.join("game_scarlett_master.exe")).unwrap(), names: Default::default(), failed: Default::default(), json: false, plugins: Vec::new(), overwrite: Default::default(), models: Default::default() };
        let (mut seen, mut parsed, mut back) = (0usize, 0usize, 0usize);
        let mut by = std::collections::BTreeMap::<String, usize>::new();
        for a in ctx.archives(&dir).unwrap() {
            for e in a.entries.iter().filter(|e| !a.is_archive(e)) {
                let zmt = e.ty.is_some_and(|t| ctx.exe.ext(t) == Some("zmt"));
                let plain = e.cipher.is_none() && e.chunks.is_empty() && e.size <= e.stored;
                let data = if zmt {
                    match a.read(&ctx.exe, e) { Ok(d) => d, Err(_) => continue }
                } else if plain && e.stored >= 4 && a.src.read_at(a.base + e.offset, 4).is_ok_and(|m| m == MAGIC) {
                    a.read(&ctx.exe, e).unwrap()
                } else {
                    continue
                };
                if !data.starts_with(MAGIC) { continue }
                seen += 1;
                *by.entry(a.label.clone()).or_default() += 1;
                match Doc::parse(&data) {
                    Ok(_) => parsed += 1,
                    Err(err) => eprintln!("{}/{:016x}: {err:#}", a.label, e.name),
                }
                match to_xml(&data).and_then(|x| apply(&x)) {
                    Ok(b) if b == data => back += 1,
                    Ok(_) => eprintln!("{}/{:016x}: not the same bytes", a.label, e.name),
                    Err(err) => eprintln!("{}/{:016x}: {err:#}", a.label, e.name),
                }
            }
        }
        for (k, n) in &by { eprintln!("{n:6} {k}") }
        eprintln!("{seen} RBF0 entries, {parsed} parse to their last byte, {back} convert and come back byte for byte");
        assert!(seen > 0 && parsed == seen && back == seen);
    }
}

mod patch {
    use vicerpf_core::patch::tests::{patch, tmp};
    use vicerpf_core::patch::{parse_path, select, Doc, SUFFIX};

    /// Two patches add an item to the Brief tab's index list of the map screen (an RBF0 file), through
    /// unconvert as a mod install applies them (VICERPF_GAME_DIR).
    #[test]
    #[ignore]
    fn two_patches_add_to_a_game_list() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let (a, e) = ctx.open(&format!("{}/data.rpf/data/ui/ui_content.rpf/map_scripted/screens/map_scripted_main.zmt", dir.display())).unwrap();
        let data = a.read(&ctx.exe, &e.unwrap()).unwrap();
        let d = tmp("game");
        let add = |n: &str, label: &str| {
            let item = format!("<Item type=\"UIText\"><Name>TXT_{n}</Name><Text>{label}</Text></Item>");
            patch(&d, n, serde_json::json!({"patches": [{"xpath": "//Item[Name='SP_Index']/Children", "add": item}]}))
        };
        let files = vec![(SUFFIX.to_string(), add("a", "PROG_WEAPONS")), (SUFFIX.to_string(), add("b", "PROG_VEHICLES"))];
        let out = crate::unconvert::entry(&[], &vicerpf_core::platform::XBOX_SERIES, &data, "map_scripted_main.zmt", 0, &files).unwrap();
        let x = crate::rbf::to_xml(&out).unwrap();
        let (i, j) = (x.find("<Name>TXT_a</Name>").unwrap(), x.find("<Name>TXT_b</Name>").unwrap());
        assert!(x.find("BRF_INDX_OBJ").unwrap() < i && i < j, "after the game's own items, in load order");
        assert_eq!(crate::rbf::to_xml(&data).unwrap().matches("<Item").count() + 2, x.matches("<Item").count());
        let _ = std::fs::remove_dir_all(d);
    }

    /// A patch adds a copy of an entity to a map file's entities (a PSO resource's array): the array is one
    /// longer, `n` says so, and the virtual block grows by the item (VICERPF_GAME_DIR).
    #[test]
    #[ignore]
    fn a_patch_adds_to_a_pso_array() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let path = "levels.rpf/levels/americas/map/environment/island_01/city/suburbs_south/ss_metadata.rpf/ss_07_hd_11_104_154.zmap";
        let (a, e) = ctx.open(&format!("{}/{path}", dir.display())).unwrap();
        let e = e.unwrap();
        let data = a.read(&ctx.exe, &e).unwrap();
        let xml = crate::pso::to_xml(&data, e.virt, &crate::psin::Dict(&|_: u32| None)).unwrap().unwrap();
        let doc = Doc::parse(&xml).unwrap();
        let (steps, _) = parse_path("/*/_0xCCAB9307/Item[1]").unwrap();
        let mut item = String::new();
        doc.at(&select(&doc, &steps)[0]).write(false, &mut item);
        let d = tmp("pso");
        let p = patch(&d, "a", serde_json::json!({"patches": [{"xpath": "/*/_0xCCAB9307", "add": item}]}));
        let out = crate::unconvert::entry(&[], &vicerpf_core::platform::XBOX_SERIES, &data, "ss_07_hd_11_104_154.zmap", e.virt, &[(SUFFIX.to_string(), p)]).unwrap();
        assert!(out.len() > data.len());
        let back = crate::pso::to_xml(&out, e.virt + (out.len() - data.len()) as u64, &crate::psin::Dict(&|_: u32| None)).unwrap().unwrap();
        assert!(xml.contains("<_0xCCAB9307 n=\"30\">") && back.contains("<_0xCCAB9307 n=\"31\">"));
        assert_eq!(back.matches(item.lines().nth(1).unwrap().trim()).count(), 2, "the copy is there beside the original");
        let _ = std::fs::remove_dir_all(d);
    }

    /// Two mods each add a colour to the UI colour table, a map sorted by joaat: both keys go in at
    /// their places and the table reads back sorted, with 1,012 colours.
    #[test]
    #[ignore]
    fn two_patches_add_to_the_colour_table() {
        let Some((dir, ctx)) = crate::tests::game() else { return };
        let (a, e) = ctx.open(&format!("{}/data.rpf/aeedada88c420773.zmt", dir.display())).unwrap();
        let e = e.unwrap();
        let data = a.read(&ctx.exe, &e).unwrap();
        let xml = crate::pso::to_xml(&data, e.virt, &crate::psin::Dict(&|_: u32| None)).unwrap().unwrap();
        let doc = Doc::parse(&xml).unwrap();
        let (steps, _) = parse_path("/*/_0x2B020DDD/Item[1]").unwrap();
        let mut item = String::new();
        doc.at(&select(&doc, &steps)[0]).write(false, &mut item);
        let first = item.lines().nth(1).unwrap().trim().to_string();
        let d = tmp("colours");
        let ps: Vec<_> = [0x8000_0001u32, 0x0000_0002].iter().enumerate().map(|(i, k)| {
            let new = item.replace(&first, &format!("<_0x6098A50E>0x{k:08X}</_0x6098A50E>"));
            (SUFFIX.to_string(), patch(&d, &format!("m{i}"), serde_json::json!({"patches": [{"xpath": "/*/_0x2B020DDD", "add": new}]})))
        }).collect();
        let out = crate::unconvert::entry(&[], &vicerpf_core::platform::XBOX_SERIES, &data, "aeedada88c420773.zmt", e.virt, &ps).unwrap();
        let back = crate::pso::to_xml(&out, e.virt + (out.len() - data.len()) as u64, &crate::psin::Dict(&|_: u32| None)).unwrap().unwrap();
        assert!(back.contains("<_0x2B020DDD n=\"1012\">"));
        let keys: Vec<u32> = back.lines().filter_map(|l| l.trim().strip_prefix("<_0x6098A50E>0x")).map(|k| u32::from_str_radix(&k[..8], 16).unwrap()).collect();
        assert!(keys.contains(&0x8000_0001) && keys.contains(&2));
        assert!(keys[..1012].windows(2).all(|w| w[0] < w[1]), "the map's keys are in order");
        let _ = std::fs::remove_dir_all(d);
    }
}
