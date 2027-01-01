"""CI splits the tests over several jobs. This adds the parts up again and stops when a test is missing or ran twice.

    python tools/testparts.py count <log of cargo test>   one line of JSON: for each test program, how many ran and how many were left out
    python tools/testparts.py check <os> <whole>          reads the parts from PARTS (JSON, name: a line from count)
    python tools/testparts.py selftest                    check that the check fails when it should

<whole> is the part that ran everything in one job, on another system. Every part of <os> has to have the same test programs between them.
The parts of one test program have to add up to all of its tests, ignored ones too.
"""
import json
import os
import re
import sys

COLOR = re.compile(r"\x1b\[[0-9;]*m")
PROGRAM = re.compile(r"^\s*Running (?:unittests )?(\S+) \((.+)\)\s*$")
DOCS = re.compile(r"^\s*Doc-tests (\S+)\s*$")
RESULT = re.compile(r"^test result: \w+\. (\d+) passed; (\d+) failed; (\d+) ignored; (\d+) measured; (\d+) filtered out")


def count(log):
    """{test program: [passed, ignored, left out]}"""
    found, now = {}, None
    for line in log.splitlines():
        line = COLOR.sub("", line)
        if m := PROGRAM.match(line):
            # two libraries both have a src/lib.rs, so the program's name counts too, without cargo's hash
            program = re.split(r"[\\/]", m[2])[-1].removesuffix(".exe").rsplit("-", 1)[0]
            now = f"{program} {m[1]}".replace("\\", "/")
        elif m := DOCS.match(line):
            now = f"{m[1]} docs"
        elif m := RESULT.match(line):
            passed, failed, ignored, measured, out = map(int, m.groups())
            if now is None:
                raise SystemExit("a test result without a test program above it: " + line)
            if failed or measured:
                raise SystemExit(f"{now}: {failed} failed, {measured} measured")
            had = found.setdefault(now, [0, 0, 0])
            found[now] = [had[0] + passed, had[1] + ignored, had[2] + out]
    if not found:
        raise SystemExit("no test results in the log")
    return found


def check(parts, system, whole):
    """The lines to print, and what is wrong."""
    wrong, lines = [], []
    own = {}
    for name, text in parts.items():
        if name == whole or name.startswith(system + "-"):
            if text:
                own[name] = json.loads(text)
            else:
                wrong.append(f"{name} has no count: it failed or didn't run")
    if whole not in own:
        return lines, wrong or [f"{whole} isn't there"]
    want = set(own[whole])
    own = {n: p for n, p in own.items() if n.startswith(system + "-")}
    have = {t for p in own.values() for t in p}
    wrong += [f"no part ran {t}" for t in sorted(want - have)]
    wrong += [f"{whole} doesn't know {t}" for t in sorted(have - want)]
    passed = ignored = 0
    for t in sorted(have):
        here = {n: p[t] for n, p in own.items() if t in p}
        ran = sum(p + i for p, i, _ in here.values())
        for n, (p, i, out) in here.items():
            if p + i + out != ran:
                wrong.append(f"{t}: {n} knows {p + i + out} tests, the parts ran {ran}")
        passed += sum(p for p, _, _ in here.values())
        ignored += sum(i for _, i, _ in here.values())
        lines.append(f"{t}: " + ", ".join(f"{p} passed and {i} ignored in {n}" for n, (p, i, _) in here.items()))
    lines.append(f"{system}: {passed} passed, {ignored} ignored, {passed + ignored} tests in all")
    return lines, wrong


def selftest():
    log = ("\x1b[1m\x1b[92m     Running\x1b[0m unittests src\\main.rs (target\\release\\build\\a/12\\out\\a-12.exe)\n"
           "test result: ok. 5 passed; 0 failed; 2 ignored; 0 measured; 3 filtered out; finished in 1s\n"
           "     Running unittests src/lib.rs (target/release/deps/a_core-12)\n"
           "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1s\n"
           "   Doc-tests a_core\n"
           "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1s\n"
           "test result: ok. 2 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 1s\n")
    assert count(log) == {"a src/main.rs": [5, 2, 3], "a_core src/lib.rs": [1, 0, 0], "a_core docs": [3, 1, 0]}
    for bad in ("", "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out", log.replace("0 failed", "1 failed")):
        try:
            count(bad)
        except SystemExit:
            continue
        raise AssertionError("count took " + repr(bad))

    def wrong(**change):
        parts = {"lin-all": {"a": [9, 1, 0], "b": [2, 0, 0]}, "win-1": {"a": [3, 1, 6]}, "win-2": {"a": [6, 0, 4]}, "win-3": {"b": [2, 0, 0]}}
        parts.update({k.replace("_", "-"): v for k, v in change.items()})
        return check({k: v and json.dumps(v) for k, v in parts.items()}, "win", "lin-all")[1]

    assert wrong() == []
    assert wrong(lin_all={"a": [7, 1, 0], "b": [2, 0, 0]}) == []  # a system can have tests of its own
    assert wrong(win_1={"a": [2, 1, 6]})  # a test nobody ran
    assert wrong(win_2={"a": [7, 0, 3]})  # one that ran twice
    assert wrong(win_2={"b": [2, 0, 0]})  # a whole part missing, and another program twice
    assert wrong(win_3="")  # a part that failed
    assert wrong(win_3={"c": [2, 0, 0]})  # a program the whole run doesn't have
    assert wrong(lin_all={"a": [9, 1, 0], "b": [2, 0, 0], "c": [1, 0, 0]})  # a program no part runs
    assert wrong(lin_all="")
    print("testparts selftest: ok")


def main(args):
    if args == ["selftest"]:
        return selftest()
    if len(args) == 2 and args[0] == "count":
        with open(args[1], encoding="utf-8", errors="replace") as f:
            return print(json.dumps(count(f.read())))
    if len(args) == 3 and args[0] == "check":
        lines, wrong = check(json.loads(os.environ["PARTS"]), args[1], args[2])
        print("\n".join(lines))
        if wrong:
            raise SystemExit("\n".join(wrong))
        return None
    raise SystemExit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
