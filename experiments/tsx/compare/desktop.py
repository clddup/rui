"""Launch only our own visible application. Avoid input, focus manipulation and screen grabs."""
import csv
import sys
import time
from pathlib import Path
import subprocess
from windows import root, sample
from check_desktop import check

out = Path("target/live") / sys.argv[1]
seconds = int(sys.argv[2])
assert seconds >= 12
out.mkdir(parents=True)
with (out/"memory.csv").open("x") as fp, (out/"events.log").open("x") as log:
    writer=csv.writer(fp)
    writer.writerow(["seconds","footprint_MB","RSS_MB","peak_MB"])
    started=time.monotonic()
    with subprocess.Popen([root/"system-monitor","--verify",str(seconds),*sys.argv[3:]],
                          stdout=log, stderr=subprocess.STDOUT) as app:
        print(out,app.pid,flush=True)
        while app.poll() is None:
            elapsed=time.monotonic()-started
            if elapsed > seconds+45:
                app.terminate()
                raise RuntimeError("monitor timed out")
            try:
                writer.writerow([round(elapsed,3),*sample(app.pid)])
                fp.flush()
            except OSError:
                app.wait(timeout=2)
                break
            time.sleep(.25)
        assert app.returncode == 0
check(out)
if "--cover" in sys.argv:
    samples=[l.split(",") for l in (out/"events.log").read_text().splitlines() if l.startswith("sample,")]
    hidden=[r for r in samples if r[2]=="0" and r[3]=="false" and 2<float(r[1])<seconds/2-1]
    assert len(hidden)>=3, "occlusion not observed"
    assert len({(r[6],r[7]) for r in hidden})==1,"JS work or patches while covered"
    resumed=[r for r in samples if r[2]=="0" and r[3]=="true" and float(r[1])>seconds/2+1]
    assert resumed and int(resumed[-1][7])>int(hidden[-1][7])
    print("PASS hidden for",len(hidden),"samples without patches or JS, resumed with current values")
