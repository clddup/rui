"""Alternate matching pairs of independent QuickJS runtimes and compare live heap."""
import csv
import os
from pathlib import Path
from statistics import median
from subprocess import check_output

exe = Path(os.environ.get("CARGO_TARGET_DIR","target")).resolve()/"release/plan-bench"
data = {"dynamic": [], "planned": []}
with open("target/live/plan.csv", "w") as fp:
    w = csv.writer(fp)
    w.writerow(["trial","kind","event_ns","single_B","plus200_B","released_B"])
    for trial in range(8):
        for mode in (list(data) if trial % 2 == 0 else list(data)[::-1]):
            lines = check_output([exe,mode],text=True).splitlines()
            assert len(lines)==13 and lines[-1].startswith("heap,")
            row = [median(int(t.split(",")[1]) for t in lines[:-1]),*map(int, lines[-1].split(",")[1:])]
            w.writerow([trial,mode,*row])
            data[mode].append(row)
    for k,rows in data.items():
        ns,single,many,released=map(median,zip(*rows))
        print(k,"ns/event", ns, "live heap", single, "per extra mount", (many-single)/200, "released",released)
