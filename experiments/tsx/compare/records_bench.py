"""Four-way virtual table: fresh processes, same GPUI events, paired pictures."""
import csv
import os
from pathlib import Path
import subprocess
import sys

from windows import root, sample

kinds = ("gpui", "native", "script", "full")
phases = "base rows open captured actions smooth fast repeat metal end".split()
images = "first filter sort edit restored middle last selected".split()
# Balanced order: each condition occurs once at each position in a block.
orders = ("0132", "1203", "2310", "3021")


def run(out, trial, kind, writer):
    exe = root / ("gpui-scroll-control" if kind == "gpui" else "examples/scroll-probe")
    dest = out / f"{trial}-{kind}"
    dest.mkdir()
    with (dest/"trace.log").open("w") as log, subprocess.Popen(
        [exe, kind, "10000", dest], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=log, text=True, env={**os.environ, "RUI_RECORDS":"1", "RUI_SAMPLE":"1"}
    ) as p:
        try:
            for tag in phases:
                line = p.stdout.readline().strip()
                if not line.startswith(tag + ","):
                    raise RuntimeError(f"{dest}: expected {tag}, got {line}; see trace.log")
                writer.writerow([trial, kind, p.pid, tag, line.split(",")[1], *sample(p.pid)])
                p.stdin.write("\n")
                p.stdin.flush()
            assert p.stdout.readline().strip() == "ok,10000"
            assert p.wait(timeout=10) == 0
        finally:
            if p.poll() is None:
                p.kill()
    print(dest, flush=True)


def check(out, trial):
    reference = out / f"{trial}-gpui"
    for kind in kinds:
        dest = out / f"{trial}-{kind}"
        for name in images:
            assert (dest/f"{name}.png").read_bytes() == (reference/f"{name}.png").read_bytes(), (dest,name)
        trace = (dest/"trace.log").read_text()
        signature = [line for line in trace.splitlines() if line.startswith("signature ")]
        assert len(signature) == 12
        assert signature == [line for line in (reference/"trace.log").read_text().splitlines()
                             if line.startswith("signature ")]
        assert f"select JS calls: {int(kind in ('script','full'))}" in trace
        assert "selected: R-10000" in trace
        assert ("scroll JS calls: 0," in trace) == (kind != "full")
    assert (reference/"restored.png").read_bytes() == (reference/"first.png").read_bytes()
    assert len({(reference/f"{name}.png").read_bytes() for name in images}) == 6  # filter and stable sort both start with 工程


if __name__ == "__main__":
    out = Path("target/records") / sys.argv[1]
    out.mkdir(parents=True)
    with (out/"memory.csv").open("x") as fp:
        writer = csv.writer(fp)
        writer.writerow(["trial", "kind", "pid", "phase", "ns", "MB", "RSS", "peak"])
        for trial, order in enumerate(orders + orders[::-1]):
            for i in order:
                run(out, trial, kinds[int(i)], writer)
                fp.flush()
            check(out, trial)
    print("PASS 32 processes; 8 matching states per trial")
