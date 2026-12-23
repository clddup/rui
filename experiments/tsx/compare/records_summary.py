"""Aggregate raw event samples; pair setup costs within each process."""
from collections import defaultdict
import csv
from pathlib import Path
from statistics import median, quantiles
import sys
from records_bench import kinds, phases, check

out = Path("target/records") / sys.argv[1]
memory = list(csv.DictReader((out / "memory.csv").open()))
trials = range(8)
assert len(memory) == len(trials)*len(kinds)*len(phases)
for i in trials:
    check(out, i)

for kind in kinds:
    times = defaultdict(list)
    mem = defaultdict(list)
    for trial in trials:
        folder = out / f"{trial}-{kind}"
        readings = {r["phase"]: r for r in memory if r["kind"] == kind and int(r["trial"]) == trial}
        assert list(readings) == phases
        for tag in phases:
            mem[tag].append(float(readings[tag]["MB"]))
        mem["growth"].append(mem["repeat"][-1] - mem["fast"][-1])
        mem["peak"].append(float(readings["end"]["peak"]))
        for stage in ("rows","open"):
            times[stage].append(int(readings[stage]["ns"])/1e6)
        times["first"].append(times["rows"][-1] + times["open"][-1])
        pages = {tag:set(range(16)) for tag in ("fast","repeat")}
        requests = rendered = 0
        with (folder/"frames.csv").open() as f:
            for tag,frame,ns,start,end,built,measures in csv.reader(f):
                assert int(built)==int(end)-int(start)+int(measures)
                assert int(measures)==2 and int(end)-int(start) in (16,17)
                requests += 1 + int(measures)
                rendered += int(built)
                if tag in pages:
                    pages[tag].update(range(int(start),int(end)))
                    tag="pages"
                if tag not in ("warmup","home"):
                    times[tag].append(int(ns)/1e6)
        assert all(seen==set(range(10000)) for seen in pages.values())
        if kind=="full":
            trace = (folder/"trace.log").read_text()
            assert f"scroll JS ranges {requests}, JS row components {rendered}" in trace
        with (folder/"actions.csv").open() as f:
            for op,trial_id,mutation,total in csv.reader(f):
                times[op].append(int(total)/1e6)
                times[op+"-model"].append(int(mutation)/1e6)
                times[op+"-view"].append((int(total)-int(mutation))/1e6)
    print(kind)
    print("MB", " ".join(f"{k}={median(v):.3f}" for k,v in mem.items()))
    print("ms                         n     median        p95        max    >16.67ms")
    for tag, samples in times.items():
        p95=quantiles(samples,n=100,method="inclusive")[94]
        print(f"{tag:20} {len(samples):7d} {median(samples):10.5f} {p95:10.5f} {max(samples):10.5f} {sum(x>1000/60 for x in samples):8d}")
    assert [len(times[t]) for t in ["smooth","pages","metal","sort","filter","edit"]] == [2560,9984,800,320,320,320]
