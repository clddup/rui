"""Local visible-window R6 gate; never run against a headless CI desktop."""
import argparse
from pathlib import Path
from statistics import median
import subprocess
import sys

MODES = ("plain", "select", "retain", "both", "native")
PHASES = {"warm": 20, "events": 120, "visible": 90}


def read_run(path, mode):
    lines = path.read_text(encoding="utf-8").splitlines()
    if not lines or not lines[-1].endswith(" passed=true"):
        raise ValueError(f"{path}: missing visibility/value confirmation")
    phases = {}
    for line in lines:
        if not line.startswith("mode="):
            continue
        row = dict(item.split("=", 1) for item in line.split())
        phase = row["phase"]
        if (row["mode"].lower() != mode or phase in phases
                or row["hidden"] != "false" or int(row["events"]) != PHASES[phase]):
            raise ValueError(f"{path}: invalid {phase} sample")
        if phase == "visible" and int(row["draws"]) < 90:
            raise ValueError(f"{path}: missing visible draws")
        phases[phase] = row
    if list(phases) != list(PHASES):
        raise ValueError(f"{path}: incomplete phase sequence")
    return phases


def suite(out, binary):
    records = {mode: [] for mode in MODES}
    for index in range(1, 5):
        for mode in MODES if index % 2 else reversed(MODES):
            path = out / f"epoch-{index}-{mode}.log"
            if binary:
                print(f"{index}/4 {mode}", flush=True)
                with path.open("x", encoding="utf-8") as stream:
                    subprocess.run([binary, mode], check=True, timeout=60,
                                   stdout=stream, stderr=subprocess.STDOUT)
            records[mode].append(read_run(path, mode))
    print("phase mode draws_total median_builds median_children median_p50_us median_p95_us")
    for phase in ("events", "visible"):
        for mode, runs in records.items():
            draws = sum(int(run[phase]["draws"]) for run in runs)
            if draws < 300:
                raise ValueError(f"{phase}/{mode}: insufficient draws")
            print(phase, mode, draws,
                  *(median(int(run[phase][key]) for run in runs)
                    for key in ("builds", "children", "p50_us", "p95_us")))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    parser.add_argument("--report-only", action="store_true")
    parser.add_argument("--binary", type=Path, default=Path(
        "target/release/examples/epochs" + (".exe" if sys.platform == "win32" else "")))
    args = parser.parse_args()
    if not args.report_only:
        args.out.mkdir(parents=True, exist_ok=False)
    try:
        suite(args.out, None if args.report_only else args.binary.resolve(strict=True))
    except (KeyError, OSError, ValueError, subprocess.SubprocessError) as error:
        sys.exit(f"R6 incomplete: {error}")
