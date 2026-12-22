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

/// With VICERPF_GAME_DIR: `--like` and `--textures` on add, and `repack --only` with `--like`: the new archive's id is
/// name64 of its file's name, and --like with no added file of that type is an error.
#[test]
#[ignore = "reads the package: VICERPF_GAME_DIR=... cargo test --release -- --ignored"]
fn new_models_on_the_command_line() {
    let Ok(game) = std::env::var("VICERPF_GAME_DIR") else { return };
    let game = game.replace('\\', "/");
    let d = scratch("models");
    let s = |p: &Path| p.to_string_lossy().replace('\\', "/");
    let ok = |args: &[&str]| {
        let (code, err) = run(args);
        assert_eq!(code, 0, "{args:?}: {err}");
    };
    let exe = format!("{game}/game_scarlett_master.exe");
    // its list has one texture more than its model names, so a list made from the model is not the same
    let stock = "088f72932ab51f5b.zdr";
    ok(&["--exe", &exe, "extract", &format!("{game}/levels.rpf"), "-p", "*/am_billboards.rpf", "-o", &s(&d.join("x"))]);
    let rpf = s(&d.join("x/levels.rpf/levels/americas/props/roadside/am_billboards.rpf"));
    let model = d.join("new/vh_test_billboard.zdr");
    std::fs::create_dir_all(model.parent().unwrap()).unwrap();
    let cat = Command::new(env!("CARGO_BIN_EXE_vicerpf")).args(["--exe", &exe, "cat", "--loose", &format!("{rpf}/{stock}")]).output().unwrap();
    assert!(cat.status.success());
    std::fs::write(&model, &cat.stdout).unwrap();

    let e = vicerpf_core::exe::Exe::load(Path::new(&exe)).unwrap();
    let open = |p: &Path| vicerpf_core::rpf::Archive::open(&e, p).unwrap();
    let name = |n: &str| vicerpf_core::write::naming(&e, n).0;
    let list = |p: &Path, n: &str| {
        let a = open(p);
        let h = if n == stock { 0x088f_7293_2ab5_1f5b } else { name(n) };
        let i = a.entries.iter().position(|x| x.name == h).unwrap();
        a.texture_lists(&e).unwrap()[i].clone().unwrap()
    };
    let new = "vh_test_billboard.zdr";
    let added = d.join("added.rpf");
    ok(&["--exe", &exe, "add", "--out", &s(&added), &rpf, new, &s(&model), "--like", stock]);
    assert_eq!(list(&added, new), list(Path::new(&rpf), stock));
    // another path: this process keeps the first one open
    let added = d.join("added2.rpf");
    ok(&["--exe", &exe, "add", "--out", &s(&added), &rpf, new, &s(&model), "--like", stock, "--textures", "0000000000000005,vh_tex"]);
    let mut want = vec![5, vicerpf_core::hash::name64("vh_tex")];
    want.sort_unstable();
    assert_eq!(list(&added, new), want);

    let only = d.join("VH_Extra.rpf");
    ok(&["--exe", &exe, "repack", "--only", "--out", &s(&only), &rpf, &s(&d.join("new")), "--like", stock]);
    assert_eq!((open(&only).entries.len(), list(&only, new)), (1, list(Path::new(&rpf), stock)));
    let id = |p: &Path| u64::from_le_bytes(std::fs::read(p).unwrap()[0x10..0x18].try_into().unwrap());
    assert_eq!(id(&only), vicerpf_core::hash::name64("vh_extra"));
    assert_eq!(id(&added), id(Path::new(&rpf)));

    std::fs::create_dir_all(d.join("text")).unwrap();
    std::fs::write(d.join("text/a.txt"), b"a").unwrap();
    let (code, err) = run(&["--exe", &exe, "repack", "--out", &s(&d.join("no.rpf")), &rpf, &s(&d.join("text")), "--like", stock]);
    assert!(code == 1 && last_line(&err).contains("no added file is of its type"), "{code} {err}");
    // a header on a file that isn't stored as a resource is refused
    let (code, err) = run(&["--exe", &exe, "add", "--out", &s(&d.join("no.rpf")), &rpf, "a.txt", &s(&model)]);
    assert!(code == 1 && last_line(&err).contains("given as a resource"), "{code} {err}");
    let _ = std::fs::remove_dir_all(d);
}
