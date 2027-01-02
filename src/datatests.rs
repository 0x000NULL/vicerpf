//! The tests of vicerpf-core's `data` modules (psin, pso, texttable, rbf) that need this program: those that read the
//! game's files (VICERPF_GAME_DIR, `crate::tests::game`) and those that apply a patch (`crate::patch`).

mod pso {
    use crate::psin::Dict;
    use anyhow::Result;
    use std::collections::{BTreeMap, HashSet};
    use vicerpf_core::hash::joaat;
    use vicerpf_core::pso::tests::{psin, u32s};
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

    /// A patch's `add` into a sorted map puts each new key at its place, also on top of another mod's
    /// add; a key the map has is refused.
    #[test]
    fn a_patch_adds_to_a_sorted_map_in_order() {
        let mut root = 5u32.to_le_bytes().to_vec();
        root.extend([0; 4]);
        root.extend([1, 0, 0, 0, 0, 0, 0, 0]);
        root.extend(1u64.to_le_bytes());
        root.extend([2, 0, 2, 0, 0, 0, 0, 0]);
        let top: &[_] = &[(0x61, 0, 21, 0, 0), (0x62, 8, 113, 0, 0x30002), (0x100, 0, 74, 0, 0), (0x100, 0, 74, 0, 0)];
        let pair: &[_] = &[(0x31, 0, 74, 0, 0), (0x32, 4, 74, 0, 0)];
        let d = psin(&[(0x101, u32s(&[0x21, 0x22, 0x71, 0x72])), (0xC1, root)], &[(0xC1, 0x20, top), (0x101, 8, pair)], 2);
        let dir = std::env::temp_dir().join(format!("vicerpf-sortedmap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let add = |base: &[u8], n: &str, keys: &[u32]| {
            let item = |k: &u32| format!("<Item type=\"_0x00000101\"><_0x00000031>0x{k:08X}</_0x00000031><_0x00000032>0x00000001</_0x00000032></Item>");
            let f = dir.join(n);
            std::fs::write(&f, serde_json::json!({"patches": [{"xpath": "/*/_0x00000062", "add": keys.iter().map(item).collect::<String>()}]}).to_string()).unwrap();
            crate::patch::apply(&f, base, base.to_vec(), 0, "m.zmt").map(|x| x.0)
        };
        let keys = |b: &[u8]| -> Vec<String> {
            let x = to_xml(b, 0, &Dict(&|_| None)).unwrap().unwrap();
            x.lines().filter_map(|l| l.trim().strip_prefix("<_0x00000031>0x").map(|k| k[..8].to_string())).collect()
        };
        let a = add(&d, "a.patch.json", &[0x91, 0x11, 0x51]).unwrap();
        assert_eq!(keys(&a), ["00000011", "00000021", "00000051", "00000071", "00000091"]);
        let b = add(&a, "b.patch.json", &[0x31]).unwrap();
        assert_eq!(keys(&b), ["00000011", "00000021", "00000031", "00000051", "00000071", "00000091"]);
        let e = format!("{:#}", add(&d, "c.patch.json", &[0x71]).unwrap_err());
        assert!(e.contains("has the key 0x00000071 already"), "{e}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A file with one sorted map: its keys are of type `ty`, `len` bytes each, and each item's value is its number
    /// (from 0xA0) as a hash.
    fn sorted_map(ty: u8, len: u32, keys: &[u64]) -> Vec<u8> {
        let pairs: Vec<u8> = keys.iter().zip(0xA0u32..).flat_map(|(k, i)| [&k.to_le_bytes()[..len as usize], &i.to_le_bytes(), &[0; 4][..len as usize % 8]].concat()).collect();
        let size = (pairs.len() / keys.len()) as u32;
        let mut root = [0u8; 8].to_vec();
        root.extend(1u64.to_le_bytes());
        root.extend([keys.len() as u8, 0, keys.len() as u8, 0, 0, 0, 0, 0]);
        let top: &[_] = &[(0x62, 0, 113, 0, 0x20001), (0x100, 0, 74, 0, 0), (0x100, 0, 74, 0, 0)];
        psin(&[(0x101, pairs), (0xC1, root)], &[(0xC1, 0x18, top), (0x101, size, &[(0x31, 0, ty, 0, 0), (0x32, len, 74, 0, 0)])], 2)
    }

    /// `d` with the patch `ops` on it, and its XML on one line.
    fn patched(name: &str, d: &[u8], ops: serde_json::Value) -> Result<String> {
        let f = std::env::temp_dir().join(format!("vicerpf-{name}-{}.json", std::process::id()));
        std::fs::write(&f, serde_json::json!({ "patches": ops }).to_string()).unwrap();
        let got = crate::patch::apply(&f, d, d.to_vec(), 0, "m.zmt");
        let _ = std::fs::remove_file(&f);
        Ok(to_xml(&got?.0, 0, &Dict(&|_| None))?.unwrap().lines().map(str::trim).collect())
    }

    /// An added key goes to its place whatever its type is: 64-bit hashes shown as bytes, enums in signed or unsigned
    /// order, a name of digits. After the equal ones where a key repeats already, and refused where none does.
    #[test]
    fn a_patch_adds_to_maps_with_other_keys() {
        let add = |ty: u8, len: u32, had: &[u64], new: &str| -> Result<Vec<String>> {
            let item = format!("<Item type=\"_0x00000101\"><_0x00000031>{new}</_0x00000031><_0x00000032>0x000000FF</_0x00000032></Item>");
            let x = patched(&format!("keys{ty}"), &sorted_map(ty, len, had), serde_json::json!([{"xpath": "/*/_0x00000062", "add": item}]))?;
            Ok(x.split("<_0x00000031").skip(1).map(|s| {
                let (k, rest) = s[s.find('>').unwrap() + 1..].split_once('<').unwrap();
                format!("{k}{}", if rest.contains(">0x000000FF<") { " new" } else { "" })
            }).collect())
        };
        let digits = joaat("100");
        for (what, ty, len, had, new, want) in [
            ("bytes of a 64-bit hash", 79, 8, vec![1, 0x200], "1000000000000000", vec!["0100000000000000", "1000000000000000 new", "0002000000000000"]),
            ("an enum of hashes", 98, 4, vec![0x1000_0000, 0x9000_0000], "1342177280", vec!["268435456", "1342177280 new", "-1879048192"]),
            ("an enum of hashes, past them", 98, 4, vec![0x1000_0000, 0x9000_0000], "-1342177280", vec!["268435456", "-1879048192", "-1342177280 new"]),
            ("a signed enum", 98, 4, vec![0xFFFF_FFFB, 3], "-1", vec!["-5", "-1 new", "3"]),
            ("an enum that fits both ways, a small number", 98, 4, vec![5], "-1", vec!["-1 new", "5"]),
            ("an enum that fits both ways, a hash", 98, 4, vec![5], "-1879048192", vec!["5", "-1879048192 new"]),
            ("signed numbers", 20, 4, vec![0xFFFF_FFFB, 3], "-1", vec!["-5", "-1 new", "3"]),
            ("a repeated key", 23, 8, vec![4, 4, 9], "4", vec!["4", "4", "4 new", "9"]),
            ("among repeated keys", 23, 8, vec![4, 4, 9], "7", vec!["4", "4", "7 new", "9"]),
            ("no order", 21, 4, vec![9, 4], "7", vec!["9", "4", "7 new"]),
        ] {
            assert_eq!(add(ty, len, &had, new).unwrap(), want, "{what}");
        }
        // a hash with no 0x is a name, digits too
        let (low, high) = (digits as u64 - 1, digits as u64 + 1);
        assert_eq!(add(74, 4, &[low, high], "100").unwrap(), [format!("0x{low:08X}"), format!("0x{digits:08X} new"), format!("0x{high:08X}")]);
        for (ty, had, new) in [(21, 4, "4"), (74, digits as u64, "100")] {
            let e = format!("{:#}", add(ty, 4, &[had, had + 9], new).unwrap_err());
            assert!(e.contains(&format!("has the key {new} already")), "{e}");
        }
        let names = MapKey { ty: 98, be: false, values: vec![(-7, joaat("seven"))] };
        assert_eq!((names.read("seven"), names.read("-7"), names.read("eight")), (Some(-7), Some(-7), None));
        assert_eq!(MapKey { ty: 79, be: true, values: Vec::new() }.read("0000000000000010"), Some(16));
    }

    /// A sorted map whose items hold arrays of their own, of different lengths: an item added in the middle brings its
    /// own array and the others keep theirs, also when the same patch takes items out or changes them.
    #[test]
    fn a_patch_adds_to_a_sorted_map_of_arrays() {
        let rec: &[_] = &[(0x31, 0, 74, 0, 0), (0x32, 8, 82, 2, 0), (0x100, 0, 74, 0, 0)];
        let top: &[_] = &[(0x62, 0, 113, 0, 0x20001), (0x100, 0, 74, 0, 0), (0x100, 0, 74, 0, 0)];
        let make = |items: &[(u32, u64, u8)]| {
            let mut recs = Vec::new();
            for &(k, off, n) in items {
                recs.extend(u32s(&[k, 0]));
                recs.extend((2u64 | off << 20).to_le_bytes());
                recs.extend([n, 0, n, 0, 0, 0, 0, 0]);
            }
            let mut root = [0u8; 8].to_vec();
            root.extend(1u64.to_le_bytes());
            root.extend([items.len() as u8, 0, items.len() as u8, 0, 0, 0, 0, 0]);
            psin(&[(0xA1, recs), (0x4A, u32s(&[1, 2, 3, 4])), (0xC1, root)], &[(0xA1, 0x18, rec), (0xC1, 0x18, top)], 3)
        };
        let item = |k: u32, v: &[u32]| format!("<Item type=\"_0x000000A1\"><_0x00000031>0x{k:08X}</_0x00000031><_0x00000032 n=\"{}\">{}</_0x00000032></Item>", v.len(), v.iter().map(|v| format!("<Item>0x{v:08X}</Item>")).collect::<String>());
        let two = make(&[(0x21, 0, 1), (0x71, 4, 2)]); // 21[1], 71[2 3]
        let three = make(&[(0x21, 0, 1), (0x71, 4, 3)]); // 21[1], 71[2 3 4]
        let short = make(&[(0x21, 0, 1), (0x71, 4, 1)]); // 21[1], 71[2]
        let map = "/*/_0x00000062";
        let (first, second) = (format!("{map}/Item[1]"), format!("{map}/Item[2]"));
        let inner = format!("{second}/_0x00000032");
        let add = |k: u32, v: &[u32]| serde_json::json!({"xpath": map, "add": item(k, v)});
        let remove = |p: &str| serde_json::json!({"xpath": p, "remove": true});
        let delete = |p: &str| serde_json::json!({"xpath": format!("{p}/@delete"), "set": "1"});
        type Items<'a> = &'a [(u32, &'a [u32])];
        let cases: Vec<(&str, &Vec<u8>, serde_json::Value, Items)> = vec![
            ("middle, short", &two, serde_json::json!([add(0x51, &[9])]), &[(0x21, &[1]), (0x51, &[9]), (0x71, &[2, 3])]),
            ("middle, long", &two, serde_json::json!([add(0x51, &[8, 9])]), &[(0x21, &[1]), (0x51, &[8, 9]), (0x71, &[2, 3])]),
            ("last and first", &two, serde_json::json!([add(0x81, &[9]), add(0x11, &[7])]), &[(0x11, &[7]), (0x21, &[1]), (0x71, &[2, 3]), (0x81, &[9])]),
            ("an added item replaced", &two, serde_json::json!([add(0x51, &[9]), {"xpath": second, "replace": item(0x52, &[6, 7])}]), &[(0x21, &[1]), (0x52, &[6, 7]), (0x71, &[2, 3])]),
            ("replace, then add", &two, serde_json::json!([{"xpath": first, "replace": item(0x31, &[6])}, add(0x51, &[9])]), &[(0x31, &[6]), (0x51, &[9]), (0x71, &[2, 3])]),
            ("remove, then add one", &two, serde_json::json!([remove(&first), add(0x51, &[9])]), &[(0x51, &[9]), (0x71, &[2, 3])]),
            ("remove, then add two", &two, serde_json::json!([remove(&first), add(0x51, &[9]), add(0x81, &[8, 7])]), &[(0x51, &[9]), (0x71, &[2, 3]), (0x81, &[8, 7])]),
            ("remove, add inside another, add", &short, serde_json::json!([{"xpath": inner, "add": "<Item>0x00000009</Item>"}, remove(&first), add(0x81, &[5])]), &[(0x71, &[2, 9]), (0x81, &[5])]),
            ("remove, replace with a shorter one, add", &three, serde_json::json!([{"xpath": second, "replace": item(0x71, &[5, 6])}, remove(&first), add(0x81, &[7, 8, 9])]), &[(0x71, &[5, 6]), (0x81, &[7, 8, 9])]),
            ("remove, take out inside another, add", &three, serde_json::json!([remove(&format!("{inner}/Item[1]")), remove(&first), add(0x81, &[7, 8, 9])]), &[(0x71, &[3, 4]), (0x81, &[7, 8, 9])]),
            ("delete, then add", &two, serde_json::json!([delete(&first), add(0x51, &[8, 9])]), &[(0x51, &[8, 9]), (0x71, &[2, 3])]),
            ("a deleted item's key is free", &two, serde_json::json!([delete(&second), add(0x71, &[9])]), &[(0x21, &[1]), (0x71, &[9])]),
            // 21[1] can not go where 71[2 3] was, so the new one goes last, as in builds before
            ("only last fits", &two, serde_json::json!([remove(&second), add(0x11, &[7, 8])]), &[(0x21, &[1]), (0x11, &[7, 8])]),
        ];
        let mut wrong = Vec::new();
        for (what, d, ops, want) in cases {
            let want: String = want.iter().map(|(k, v)| item(*k, v)).collect();
            match patched("arraymap", d, ops) {
                Ok(x) if x.contains(&format!(">{want}</_0x00000062>")) => {}
                Ok(x) => wrong.push(format!("{what}: {x}")),
                Err(e) => wrong.push(format!("{what}: refused: {e:#}")),
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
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
