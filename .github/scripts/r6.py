"""Offline completeness check for the three R6 desktop gates, not a release authorization."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

import reader
from presentation import run

ROOT = Path(__file__).resolve().parents[2]


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read(path):
    return json.loads(path.read_text(encoding="utf-8-sig"))


def check_hearing(report):
    require(report["mode"] == "manual" and report["hearing"] == "pass", "no listening pass")
    for sample in (report, report["after"]):
        require(sample["desktopAvailable"] is True and sample["voiceOver"] is True,
                "VoiceOver or interactive desktop unavailable")
    rows = report["observations"]
    require(tuple(row["step"] for row in rows) == reader.STEPS, "missing listening step")
    require(all(row["passed"] is True and row["note"].strip() for row in rows),
            "missing observation")


def check_ax(report):
    require(report["mode"] == "ax" and report["ax"] == "pass"
            and report["desktopAvailable"] is True and report["axTrusted"] is True,
            "AX unavailable or inconsistent; inspect app focus versus dialog nodes")
    rows = report["stages"]
    require([row["expectedTop"] for row in rows] == ["", "审阅订单", "确认订单", "审阅订单", ""],
            "incomplete AX sequence")
    for row in rows:
        top = row["expectedTop"]
        require(row["matched"] is True, "AX node mismatch")
        if top:
            require(row["targetedDialogs"] == row["focusedDialogs"] == row["modal"] == [top]
                    and row["windowTarget"] is False, "AX application focus mismatch")


def same_reader(ax, hearing):
    binary = ax["binary"]
    require(binary == hearing["binary"] and binary["workspaceReader"] is True
            and re.fullmatch(r"[a-f0-9]{64}", binary["sha256"]),
            "expected a single workspace reader, not a diagnostic binary")


def check_windows(path):
    rows = [json.loads(line) for line in path.read_text(encoding="utf-8-sig").splitlines()]
    steps = ("Start Updating Hide Hiding Restore Showing Restart "
             "Hide Hiding Restore Showing Finish Passed").split()
    require(len(rows) == 17 and rows[0]["session"] > 0 and rows[0]["pid"] > 0
            and rows[1]["first_render_ms"] >= 0 and 0 <= rows[4]["submit_ms"] <= 150
            and rows[-1]["passed"] is True and rows[-1]["exit_ms"] >= 0,
            "incomplete Windows evidence")
    states = [row for row in rows if "step" in row]
    require([s["step"] for s in states] == steps, "wrong transition order")
    old, new = rows[0]["shell"], states[7]["shell"]
    require(old > 0 and new > 0 and old != new and states[0]["hwnd"] != 0, "no shell restart")
    previous = 0
    for i, s in enumerate(states):
        shell = old if i < 7 else new
        require(s["round"] == (1 if i < 7 else 2) and s["pid"] == rows[0]["pid"]
                and s["hwnd"] == states[0]["hwnd"] and s["ms"] >= previous
                and s["shell"] == s["observed_shell"] == shell
                and s["visible"] is (s["step"] not in ("Restore", "Showing")),
                f"invalid window/shell state {i}")
        if i >= 2:
            require(s["ack"] == 8 and s["full"] is True and 0 <= s["max_gap_ms"] <= 250,
                    f"queue or foreground latency violation at {i}")
        if s["step"] == "Showing":
            require(s["ms"] - previous >= 500, "hide duration too short")
        previous = s["ms"]


def digest(root):
    # Compatible with CRLF checkouts. Do not depend on HEAD: an uncommitted build may differ.
    paths = [root / name for name in ("Cargo.lock", "Cargo.toml", "rust-toolchain.toml")]
    for folder in ("crates", "tests", ".github/scripts"):
        paths.extend(p for p in (root / folder).rglob("*")
                     if p.suffix in (".rs", ".rui", ".m", ".py", ".ps1", ".toml")
                     and "target" not in p.relative_to(root).parts and p.is_file())
    result = hashlib.sha256()
    for path in sorted(paths, key=lambda p: p.relative_to(root).as_posix()):
        result.update(path.relative_to(root).as_posix().encode() + b"\0")
        result.update(hashlib.sha256(path.read_bytes().replace(b"\r\n", b"\n")).digest())
    return result.hexdigest()


def witness(report, out):
    # Names may be aliases. These attestations require a human; logs alone cannot prove HID origin.
    current = digest(ROOT)
    for key, name in (("mouse", "input/complete.json"), ("ax", "ax.json"), ("voiceover", "reader.json"),
                      ("windows", "tray.jsonl")):
        entry = report[key]
        require(entry["observer"].strip() and entry["source"] == current
                and entry["evidence"] == hashlib.sha256((out / name).read_bytes()).hexdigest()
                and entry["confirmed"] is True, f"missing {key} sign-off or changed source/evidence")


def check(out):
    failed = []
    for name, test in [
        ("manual input logs (witness separate)", lambda: run.suite(out / "input", "manual")),
        ("application and node AX focus", lambda: check_ax(read(out / "ax.json"))),
        ("VoiceOver", lambda: check_hearing(read(out / "reader.json"))),
        ("reader identity", lambda: same_reader(read(out / "ax.json"), read(out / "reader.json"))),
        ("Windows", lambda: check_windows(out / "tray.jsonl")),
        ("witnesses", lambda: witness(read(out / "witness.json"), out)),
    ]:
        try:
            test()
        except (ValueError, OSError, TypeError, IndexError, KeyError, AttributeError) as error:
            failed.append(name)
            print(f"BLOCKED {name}: {error}")
        else:
            print("OK", name)
    return not failed


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", nargs="?", type=Path)
    args = parser.parse_args()
    print("source:", digest(ROOT))
    if args.out and not check(args.out):
        sys.exit(2)
