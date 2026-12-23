"""Run macOS scroll probe in fresh processes; no interaction with desktop windows."""
from windows import root, sample
from pathlib import Path
from statistics import median, quantiles
import csv, os, subprocess, sys
from itertools import permutations

out = Path("target/scroll") / sys.argv[1]
direct = "--gpui" in sys.argv
trials = 6 if direct else 4
phases = "base rows open captured smooth fast repeat metal end".split()
kinds = ["gpui", "native", "script"] if direct else ["native", "script"]
counts = [10000] if direct else [100, 10000]

def run():
    out.mkdir(parents=True)
    with (out/"memory.csv").open("w") as fp:
        writer = csv.writer(fp)
        writer.writerow(["trial", "kind", "count", "phase", "ns", "MB", "RSS", "peak"])
        for trial in range(trials):
            for n in (counts if trial in (0,3) else counts[::-1]):
                order = list(permutations(kinds))[trial] if direct else (kinds if trial%2 == 0 else kinds[::-1])
                for kind in order:
                    exe = root/"gpui-scroll-control" if kind=="gpui" else root/"examples/scroll-probe"
                    dest = out/f"{trial}-{kind}-{n}"
                    dest.mkdir()
                    with (dest/"trace.log").open("w") as log, subprocess.Popen(
                        [exe,kind,str(n),dest],
                        stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=log,
                        text=True, env={**os.environ,"RUI_SAMPLE":"1"}
                    ) as proc:
                        for tag in phases:
                            line = proc.stdout.readline().strip()
                            if not line.startswith(tag+","):
                                raise RuntimeError(f"{dest}: expected {tag}, got {line}")
                            writer.writerow([trial,kind,n,tag,line.split(",")[1],*sample(proc.pid)])
                            proc.stdin.write("\n")
                            proc.stdin.flush()
                        assert proc.stdout.readline().strip()==f"ok,{n}"
                        assert proc.wait(timeout=10)==0
                    fp.flush()
                    print(dest,flush=True)
                for tag in ["first","middle","last","selected"]:
                    images = {(out/f"{trial}-{k}-{n}"/f"{tag}.png").read_bytes() for k in kinds}
                    assert len(images)==1, (trial,n,tag)

def stats():
    mem=list(csv.DictReader((out/"memory.csv").open()))
    for count in counts:
        for kind in kinds:
            rows=[r for r in mem if r["kind"]==kind and int(r["count"])==count]
            def vals(tag,key="MB"):
                x=[float(r[key]) for r in rows if r["phase"]==tag]
                assert len(x)==trials
                return x
            def delta(t0,t1):
                return median(b-a for a,b in zip(vals(t0),vals(t1)))
            print(count,kind,"setup ms",*[f"{tag}={median(vals(tag,'ns'))/1e6:.3f}" for tag in ["rows","open"]])
            print("  MB",*[f"{tag}={median(vals(tag)):.2f}" for tag in phases],
                  "peak=%.2f data=%.3f repeat-growth=%.3f"%(median(vals("end","peak")),delta("base","rows"),delta("fast","repeat")))
            series={}
            for trial in range(trials):
                d=out/f"{trial}-{kind}-{count}"
                trace=(d/"trace.log").read_text()
                assert "scroll JS calls: 0" in trace
                assert f"select JS calls: {int(kind=='script')}" in trace
                seen=set(range(16))
                with (d/"frames.csv").open() as fp:
                    for phase,i,ns,start,end,total,extra in csv.reader(fp):
                        assert int(total)==int(end)-int(start)+int(extra)
                        if phase=="fast": seen.update(range(int(start),int(end)))
                        series.setdefault(phase,[]).append(int(ns)/1e6)
                assert len(seen)==count
            for phase in ["smooth","fast","repeat","metal","jump"]:
                v=series[phase]
                q=quantiles(v,n=100,method='inclusive')
                print(f"  {phase}: n={len(v)} median={median(v):.4f} p95={q[94]:.4f} p99={q[98]:.4f} max={max(v):.4f} >8.33={sum(t>1000/120 for t in v)} >16.67={sum(t>1000/60 for t in v)}")

if __name__=="__main__":
    if "--stats" not in sys.argv:
        run()
    stats()
