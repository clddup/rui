"""Compare native macOS events to actual Metal presentations. No offscreen fallback."""
import argparse
from datetime import datetime, timezone
from hashlib import sha256
import json
import math
from pathlib import Path
import platform
import re
import statistics
import subprocess
import sys

MODES = ("plain", "select", "retain", "both", "native")
WARM = 15
END = 90
PRESS = ("click", "quartz-click", "quartz-dispatch")
SOURCES = ("manual", "quartz", *PRESS)
STAGES = ("event", "handler", "root", "built", "hook", "presented")


def fields(line):
    pairs = [item.split("=", 1) for item in line.split()]
    row = dict(pairs)
    if len(pairs) != len(row):
        raise ValueError("duplicate field")
    return row


def parse(path, mode, source, segments=None):
    if source not in SOURCES or (mode == "direct" and source != "quartz-dispatch"):
        raise ValueError("unknown source or invalid direct control")
    end, warm = (30, 5) if source in PRESS else (END, WARM)
    lines = path.read_text(encoding="utf-8").splitlines()
    if not lines:
        raise ValueError(f"{path}: no events")
    for line in lines:
        if line.startswith("invalid="):
            raise ValueError(f"{path}: {line}")
    summary = fields(lines[-1])
    if (summary["mode"].lower() != mode or summary["source"] != source
            or summary["passed"] != "true" or int(summary["issued"]) != end
            or int(summary["final"]) != end or int(summary["skipped"]) < 0
            or int(summary["late"]) < 0
            or (source.startswith("quartz") and (int(summary["skipped"]) or int(summary["late"])))):
        raise ValueError(f"{path}: invalid window or event sequence")
    frames = [fields(line) for line in lines[:-1] if line.startswith("frame=")]
    if len(frames) != end:
        raise ValueError(f"{path}: expected {end} presented frames")
    previous = 0
    times = []
    for i, row in enumerate(frames, 1):
        t = [float(row[k]) for k in ("event", "handler", "hook", "presented", "callback")]
        if (int(row["frame"]) != i or not all(map(math.isfinite, t))
                or not (previous < t[0] <= t[1] <= t[2] < t[3] <= t[4])):
            raise ValueError(f"{path}: invalid timing at {i}")
        previous = t[3]
        # Legacy R6 motion evidence predates the root timestamps.
        if source in PRESS or "root" in row or "built" in row:
            marks = [float(row.get(k, "nan")) for k in STAGES]
            if not t[1] <= marks[2] <= marks[3] <= t[2]:
                raise ValueError(f"{path}: invalid root timing at {i}")
            if i > warm and segments is not None:
                segments.append([(b - a) * 1000 for a, b in zip(marks, marks[1:])])
        if i > warm:
            times.append((t[3] - t[0]) * 1000)
    return times, int(summary["skipped"]), int(summary["late"])


def p95(times):
    return sorted(times)[math.ceil(.95 * len(times)) - 1]


def capture(binary, mode, source, step, path):
    try:
        with path.open("x", encoding="utf-8") as stream:
            subprocess.run([binary, mode, source, step], check=True, timeout=100,
                           stdout=stream, stderr=subprocess.STDOUT)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
        lines = path.read_text(encoding="utf-8", errors="replace").splitlines()
        why = [line for line in lines if line.startswith(("invalid=", "mode="))]
        details = "; ".join(why) or str(error)
        raise ValueError(f"{step} {mode}: {details} ({path})") from error


def suite(out, source, binary=None, diagnostic=False):
    # A short press comparison must never satisfy the manual R6 gate.
    if source == "quartz-dispatch":
        modes, rounds, steady = ("both", "direct", "native"), 2, 50
    elif source in PRESS:
        modes, rounds, steady = ("plain", "both", "native"), 2, 50
    else:
        modes, rounds, steady = MODES, 4, 300
    manifest = out / "session.json"
    if binary:
        out.mkdir(parents=True, exist_ok=False)
        spec = {"source": source, "utc": datetime.now(timezone.utc).isoformat(),
                "os": platform.platform(), "sha256": sha256(binary.read_bytes()).hexdigest()}
        manifest.write_text(json.dumps(spec, indent=2))
    spec = json.loads(manifest.read_text())
    if (spec["source"] != source or not spec["os"].startswith("macOS-")
            or not re.fullmatch("[0-9a-f]{64}", spec["sha256"])):
        raise ValueError("missing platform or mismatched source")
    checksums = {}
    complete = out / "complete.json"
    records = {mode: [] for mode in modes}
    stages = {mode: [] for mode in modes}
    for index in range(1, rounds + 1):
        group = {}
        parts = {mode: [] for mode in modes}
        for slot, mode in enumerate(modes if index % 2 else reversed(modes), 1):
            path = out / f"{index}-{mode}.log"
            if binary:
                if sha256(binary.read_bytes()).hexdigest() != spec["sha256"]:
                    raise ValueError("changed executable")
                step = f"{(index - 1) * len(modes) + slot}/{rounds * len(modes)}"
                print(f"{step} {source} {mode}", flush=True)
                capture(binary, mode, source, step, path)
            try:
                group[mode] = parse(path, mode, source, parts[mode])
            except (KeyError, ValueError, OSError) as error:
                if not diagnostic:
                    raise
                print(f"INCOMPLETE: excluded round {index} and later: {error}")
                break
            checksums[path.name] = sha256(path.read_bytes()).hexdigest()
        if len(group) != len(modes):
            break
        for mode, value in group.items():
            records[mode].append(value)
            stages[mode].extend(parts[mode])
    if len(set(checksums.values())) != len(checksums):
        raise ValueError("duplicate run")
    checksums[manifest.name] = sha256(manifest.read_bytes()).hexdigest()
    if diagnostic:
        if not records["plain"]:
            raise ValueError("no complete rounds")
        print("DIAGNOSTIC ONLY: not eligible for acceptance")
    elif binary:
        complete.write_text(json.dumps(checksums, indent=2))
    elif checksums != json.loads(complete.read_text()):
        raise ValueError("mismatched or incomplete session")
    print(source, "mode steady skipped_busy late p50_ms p95_ms round_p95_ms")
    for mode, groups in records.items():
        times = [t for group, _, _ in groups for t in group]
        if len(times) < steady and not diagnostic:
            raise ValueError(f"{mode}: insufficient samples")
        print(source, mode, len(times), sum(n for _, n, _ in groups), sum(n for _, _, n in groups),
              round(statistics.median(times), 3), round(p95(times), 3),
              [round(p95(group), 3) for group, _, _ in groups])
        if len(stages[mode]) == len(times):
            for a, b, values in zip(STAGES, STAGES[1:], zip(*stages[mode])):
                print(source, mode, f"{a}->{b} ms P50/P95", round(statistics.median(values), 4),
                      round(p95(values), 4))
    if source in ("manual", "click"):
        print("Manual mode still requires an observer to attest physical mouse use.")
    else:
        print("Quartz events are NOT physical mouse input.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", choices=SOURCES)
    parser.add_argument("out", type=Path)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--report-only", action="store_true")
    group.add_argument("--diagnostic", action="store_true",
                       help="inspect complete leading rounds only; always exits nonzero")
    group.add_argument("--binary", type=Path)
    args = parser.parse_args()
    try:
        suite(args.out, args.source, args.binary.resolve(strict=True) if args.binary else None,
              diagnostic=args.diagnostic)
        if args.diagnostic:
            sys.exit(2)
    except (KeyError, IndexError, OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"R6 input incomplete: {error}")
