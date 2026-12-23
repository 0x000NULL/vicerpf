//! Each command's failure, as a program that calls vicerpf sees it (docs/TOOLS.md): exit code 1 and one line,
//! "error: ...", last on stderr; 2 for a command line that is wrong; 3 for a file another program holds open.

use std::path::{Path, PathBuf};
use std::process::Command;

fn run(args: &[&str]) -> (i32, String) {
    // no name list and no remembered game folder change what is tried
    let out = Command::new(env!("CARGO_BIN_EXE_vicerpf")).args(args).env_remove("VICERPF_NAMES").output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn last_line(err: &str) -> &str {
    err.trim_end().lines().last().unwrap_or("")
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("vicerpf-failures-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn every_command_fails_with_one_error_line_and_exit_code_1() {
    let d = scratch("cmds");
    let s = |p: &Path| p.to_string_lossy().into_owned();
    let (missing, exe) = (s(&d.join("missing")), s(&d.join("missing").join("game_scarlett_master.exe")));
    let (rpf, entry, file) = (format!("{missing}/x.rpf"), format!("{missing}/x.rpf/a.txt"), s(&d.join("missing.txt")));
    let out = s(&d.join("out"));
    let cases: Vec<Vec<&str>> = vec![
        vec!["info", &rpf],
        vec!["ls", &rpf],
        vec!["convert", &rpf],
        vec!["toc", &rpf],
        vec!["cat", &entry],
        vec!["extract", &rpf],
        vec!["find", &missing, "*"],
        vec!["index", &missing],
        vec!["grep", &rpf, "text"],
        vec!["diff", &rpf, &rpf],
        vec!["replace", "--out", &out, &entry, &file],
        vec!["delete", "--out", &out, &entry],
        vec!["rename", "--out", &out, &entry, "b.txt"],
        vec!["add", "--out", &out, &rpf, "a.txt", &file],
        vec!["repack", "--out", &out, &rpf, &missing],
        vec!["verify", &rpf],
        vec!["refs", &missing, "name"],
        vec!["search", &missing, "word"],
        vec!["catalog", "weapons", &missing],
        vec!["map", "export", &missing],
        vec!["lang", "export", "--out", &out, &missing, "american"],
        vec!["texture", "encode", "--header", &file, "--stored", &file, "--out", &out, &file],
        vec!["gta5", "handling", &file, "--out", &out],
        vec!["gta5", "handling", &file, "--game", &missing, "--out", &out],
        vec!["mod", "check", &missing, &missing],
        vec!["mod", "pack", &missing, &missing, "--out", &missing],
        vec!["mod", "install", "--mods", &missing, &missing, &file],
        vec!["mod", "zip", &missing],
        vec!["--exe", &exe, "ls", &rpf],
        vec!["--names", &file, "ls", &rpf],
    ];
    let mut wrong = Vec::new();
    for c in &cases {
        let (code, err) = run(c);
        let last = last_line(&err);
        if code != 1 || !last.starts_with("error: ") || err.lines().filter(|l| l.starts_with("error: ")).count() != 1 {
            wrong.push(format!("{c:?}: exit {code}, stderr {err:?}"));
        }
    }
    let _ = std::fs::remove_dir_all(&d);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_wrong_command_line_exits_2() {
    assert_eq!(run(&["ls"]).0, 2);
    assert_eq!(run(&["no-such-command"]).0, 2);
    // --car is for one car: with --game every car would be converted
    let (code, err) = run(&["gta5", "handling", "x", "--game", "g", "--car", "X", "--out", "o"]);
    assert!(code == 2 && err.contains("--car") && err.contains("--game"), "exit {code}: {err}");
}

/// The running game holds packs.rpf without sharing it: vicerpf says so plainly and exits 3.
#[cfg(windows)]
#[test]
fn a_file_another_program_holds_exits_3() {
    use std::os::windows::fs::OpenOptionsExt;
    let d = scratch("held");
    let exe = d.join("game_scarlett_master.exe");
    std::fs::write(&exe, b"MZ").unwrap();
    std::fs::write(d.join("packs.rpf"), b"RPF9").unwrap();
    let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&exe).unwrap();
    let (code, err) = run(&["--exe", &exe.to_string_lossy(), "ls", &d.join("packs.rpf").to_string_lossy()]);
    drop(held);
    let _ = std::fs::remove_dir_all(&d);
    let last = last_line(&err);
    assert!(code == 3 && last.starts_with("error: a game file is open in another program, most likely the running game"), "exit {code}: {err}");
}

/// `mod list --game` names each or_loader mod it can't read: on stderr, or with `--json` as a line of its own that is
/// not a mod (it has no `name`). The list is still a list, so the exit code is 0.
#[test]
fn mod_list_names_the_or_loader_mods_it_cannot_read() {
    let d = scratch("or-loader");
    let put = |f: &str, t: &str| {
        std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
        std::fs::write(d.join(f), t).unwrap();
    };
    put("game/appxmanifest.xml", r#"<Package><Identity Name="x" Version="1.0.2.1"/></Package>"#);
    // not JSON; a file it names is outside; an install.xml with no path; one that is read, one turned off, one of another loader
    put("game/mods/broken/mod.json", r#"{"schema":"openrage-mod/1","#);
    put("game/mods/outside/mod.json", r#"{"schema":"openrage-mod/1","id":"outside","archive_patches":[{"archive":"a.rpf","row":["x"],"body":"../../x"}]}"#);
    put("game/mods/lml/install.xml", "<EasyInstall><Name>L</Name><Resources><Resource><FileReplacement></FileReplacement></Resource></Resources></EasyInstall>");
    put("game/mods/good/mod.json", r#"{"schema":"openrage-mod/1","id":"good"}"#);
    put("game/mods/good/data/a/hello.txt", "x");
    put("game/mods/off/mod.json", r#"{"schema":"openrage-mod/1","id":"off","enabled":false}"#);
    put("game/mods/other/mod.json", r#"{"name":"another loader's"}"#);
    put("mods/readme.txt", "");
    let (g, m) = (d.join("game"), d.join("mods"));
    let list = |json: &[&str]| {
        let args = [json, &["mod", "list", "--mods", m.to_str().unwrap(), "--game", g.to_str().unwrap()]].concat();
        let out = Command::new(env!("CARGO_BIN_EXE_vicerpf")).args(args).env_remove("VICERPF_NAMES").output().unwrap();
        let text = |b: Vec<u8>| String::from_utf8(b).unwrap();
        (out.status.code(), text(out.stdout), text(out.stderr))
    };
    let bad = ["broken", "lml", "outside"];
    let (code, out, err) = list(&[]);
    assert_eq!(code, Some(0), "{err}");
    let mut told: Vec<_> = err.lines().filter(|l| l.contains("or_loader")).collect();
    told.sort();
    assert_eq!(told.len(), bad.len(), "{out}{err}");
    assert!(told.iter().zip(bad).all(|(t, b)| t.starts_with("warning: ") && t.contains(b)), "{told:?}");
    let (code, out, err) = list(&["--json"]);
    assert_eq!(code, Some(0), "{err}");
    let lines: Vec<serde_json::Value> = out.lines().map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{l}: {e}"))).collect();
    let mut names: Vec<_> = lines.iter().filter(|l| l["error"].as_str().is_some_and(|e| !e.is_empty())).filter_map(|l| l["or_loader_unread"].as_str()).collect();
    names.sort();
    assert_eq!(names, bad, "{out}");
    assert!(lines.iter().all(|l| l.get("name").is_none()), "{out}");
    std::fs::remove_dir_all(&d).unwrap();
}
