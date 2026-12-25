"""Summarize complete paired trials. Keep editing and invalidation results separate."""
import csv
from collections import defaultdict
from pathlib import Path
from statistics import median
import sys


def summarize(path):
    groups = defaultdict(dict)
    with path.open(encoding="utf8", newline="") as f:
        for row in csv.DictReader(f):
            app, mode = row["mode"].rsplit("_", 1)
            group = groups[app, mode]
            if row["run"] in group or int(row["draws"]) < 80 or int(row["churn_draws"]) < 40:
                raise ValueError(row)
            group[row["run"]] = row
    for app in ("starter", "notes", "workbench"):
        a, b = groups[app, "plain"], groups[app, "split"]
        if not a or a.keys() != b.keys():
            raise ValueError("missing pair for " + app)
        print(app, len(a), "pairs")
        for key in ("builds", "visits", "draws", "p50_us", "p95_us", "cpu_ms",
                    "private_mib", "churn_visits", "churn_draws", "churn_p95_us"):
            left, right = ([float(g[i][key]) for i in a] for g in (a, b))
            print(f"  {key:16} {median(left):9.2f} -> {median(right):9.2f}"
                  f"   split lower in {sum(y < x for x, y in zip(left, right))}/{len(a)}")
        print("  split replay counts", [int(row["replay"]) for row in b.values()])


if __name__ == "__main__":
    summarize(Path(sys.argv[1]))
