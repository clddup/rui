"""Use only counters from the visible application, not simulated frames or FPS."""
import csv
import sys
from pathlib import Path
from statistics import median
from check_desktop import check

for name in sys.argv[1:]:
    out = Path("target/live")/name
    print(name)
    check(out)
    rows=[l.split(",") for l in (out/"events.log").read_text().splitlines() if l.startswith("sample,")]
    duration=int(float(rows[-1][1]))
    for idx in ["0","1"]:
        window=[r for r in rows if r[2]==idx]
        print("window",int(idx)+1,"GPUI visible samples",sum(r[3]=="true" for r in window),"/",len(window))
        print("first 8 seconds (second, visible, batches, JS, list builds, sequence builds)")
        for r in window:
            if int(float(r[1])) in (1,4,8):
                print(*(r[j] for j in (1,3,5,6,9,17)))
    readings=list(csv.DictReader((out/"memory.csv").open()))
    for start,end in [(1,duration//2-1),(duration//2+1,duration)]:
        cpu=[float(r["footprint_MB"]) for r in readings if start<=float(r["seconds"])<end]
        interval=max(1,len(cpu)//4)
        print(f"{start}–{end}s n={len(cpu)} footprint MB, median={median(cpu):.3f}, first quarter={median(cpu[:interval]):.3f}, last quarter={median(cpu[-interval:]):.3f}, range={min(cpu):.3f}–{max(cpu):.3f}")
    print("lifetime peak MB",max(float(r["peak_MB"]) for r in readings))
