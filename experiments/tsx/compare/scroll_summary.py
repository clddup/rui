"""Aggregate matching release/verify runs without averaging their quantiles."""
from collections import defaultdict, Counter
import csv, sys
from pathlib import Path
from statistics import median, quantiles

root=Path("target/scroll")
direct = len(sys.argv) == 2
runs=[root/sys.argv[1]] if direct else [root/name for name in ("release","verify")]
kinds=("gpui","native","script") if direct else ("native","script")
trials = 6 if direct else 4
for n in ((10000,) if direct else (100,10000)):
    for k in kinds:
        xs=defaultdict(list)
        mem=defaultdict(list)
        builds=Counter()
        for run in runs:
            rows=list(csv.DictReader((run/"memory.csv").open()))
            for i in range(trials):
                folder=run/f"{i}-{k}-{n}"
                stages={row["phase"]:row for row in rows if row["count"]==str(n) and row["kind"]==k and row["trial"]==str(i)}
                for tag in ["rows","open"]:
                    mem[tag+"_ms"].append(int(stages[tag]["ns"])/1e6)
                for a,b in [("rows","base"),("repeat","fast")]:
                    mem[a+"-"+b].append(float(stages[a]["MB"])-float(stages[b]["MB"]))
                for tag in ("open","captured","fast","repeat","end"):
                    mem[tag].append(float(stages[tag]["MB"]))
                mem['peak'].append(float(stages['end']['peak']))
                with (folder/"frames.csv").open() as fp:
                    for phase,step,ns,first,last,count,extra in csv.reader(fp):
                        assert int(count)==int(last)-int(first)+int(extra)
                        builds[(int(count),int(extra))]+=1
                        if phase in ('fast','repeat'):
                            phase='pages'
                        xs[phase].append(int(ns)/1e6)
                for tag in ('first','middle','last','selected'):
                    images={(run/f"{i}-{version}-{n}"/f"{tag}.png").read_bytes() for version in kinds}
                    assert len(images)==1
        print(n,k,builds)
        print(" ".join(f"{key}={median(series):.4f}" for key,series in mem.items()))
        for tag in ("smooth","pages","jump","metal"):
            series=xs[tag]
            q=quantiles(series,n=100,method="inclusive")
            print(f"{tag} n={len(series)}, P50={median(series):.4f} P95={q[94]:.4f} P99={q[98]:.4f} max={max(series):.4f} >8.33ms={sum(v>1000/120 for v in series)} >16.67ms={sum(v>1000/60 for v in series)}")
