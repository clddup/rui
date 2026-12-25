"""Summarize complete recovery --scroll-trace runs. No desktop access."""
import argparse
import hashlib
import math
from pathlib import Path
from statistics import median

PHASES = ("draw_ns", "request_ns", "root_ns", "prepaint_ns", "paint_ns", "rest_ns")


def read_run(path, metrics=None):
    rows, pending = [], []
    samples = []
    scale = None
    burst = 0
    expected = 0
    lines = path.read_text(encoding="utf-8").splitlines()
    if not lines or lines[-1] != "initial=0 stress_passed=true":
        raise ValueError(f"{path}: missing completion")
    for line in lines:
        if line.startswith("scale="):
            if scale is not None:
                raise ValueError(f"{path}: multiple runs")
            scale = float(line.split()[0].split("=")[1])
            if not math.isfinite(scale) or scale <= 0:
                raise ValueError(f"{path}: invalid scale")
        elif line.startswith("phase=stress "):
            if expected or len(samples) != burst:
                raise ValueError(f"{path}: out-of-order sample")
            values = dict(item.split("=") for item in line.split())
            seconds = float(values["seconds"])
            cpu = float(values["cpu_percent"].removeprefix("Some(").removesuffix(")"))
            memory = values["median_mb"]
            mb = None if memory == "None" else float(memory.removeprefix("Some(").removesuffix(")"))
            if (values["active"] != "120/120" or not 0 < seconds < math.inf
                    or not 0 <= cpu < math.inf or int(values["samples"]) != (0 if mb is None else 10)
                    or (mb is not None and not 0 < mb < math.inf)):
                raise ValueError(f"{path}: invalid resource sample")
            samples.append((seconds, cpu, mb))
        elif line.startswith("burst="):
            if expected:
                raise ValueError(f"{path}: missing click")
            fields = dict(item.split("=") for item in line.split())
            burst += 1
            expected = int(fields["draws"])
            if (burst != int(fields["burst"]) or pending or expected <= 0
                    or int(fields["events"]) != 120 or int(fields["roots"]) != expected
                    or not 0 <= int(fields["siblings"]) <= 1):
                raise ValueError(f"{path}: expected one root per recorded draw")
        elif line.startswith("trace="):
            row = {k: int(v) for k, v in (item.split("=") for item in line.split())}
            if (not expected or row["trace"] != burst or row["frame"] != len(pending) + 1
                    or any(row[k] < 0 for k in PHASES)
                    or not 0 < row["root_ns"] <= row["request_ns"]
                    or row["draw_ns"] != sum(row[k] for k in PHASES[1:] if k != "root_ns")):
                raise ValueError(f"{path}: invalid frame {line}")
            pending.append(row)
        elif line.startswith("clicked="):
            if (not pending or len(pending) != expected
                    or line != f"clicked={burst * 120} latest={burst}"):
                raise ValueError(f"{path}: incomplete burst or wrong click")
            rows.extend(pending)
            pending.clear()
            expected = 0
    if not scale or burst != 4 or expected or not rows or (samples and len(samples) != burst):
        raise ValueError(f"{path}: incomplete run")
    if metrics is not None:
        metrics.extend(samples)
    return scale, rows


def summary(paths):
    if len({p.resolve() for p in paths}) != len(paths):
        raise ValueError("repeated log")
    scales, frames, metrics, seen = set(), [], [], set()
    for path in paths:
        digest = hashlib.sha256(path.read_bytes()).digest()
        if digest in seen:
            raise ValueError("repeated log contents")
        seen.add(digest)
        scale, rows = read_run(path, metrics)
        scales.add(scale)
        frames.extend(rows)
    if len(scales) != 1:
        raise ValueError("inconsistent scale")
    # Rank by total duration once. Do not add or subtract percentiles of
    # different phases. Root is nested inside request, not a separate phase.
    slow = sorted(frames, key=lambda r: r["draw_ns"], reverse=True)[:(len(frames) + 19) // 20]
    total = sum(r["draw_ns"] for r in slow)
    print(f"draws={len(frames)} slowest_5pct={len(slow)} scale={scales.pop()}")
    if metrics:
        if len(metrics) != 4 * len(paths):
            raise ValueError("inconsistent resource coverage")
        memory = [mb for _, _, mb in metrics if mb is not None]
        if memory and len(memory) != len(metrics):
            raise ValueError("inconsistent memory coverage")
        cpu = sum(s * pct for s, pct, _ in metrics) / sum(s for s, _, _ in metrics)
        print(f"weighted_cpu_percent={cpu:.2f} burst_median_mb={median(memory) if memory else 'unavailable'}")
    print("phase p50_us p95_us p99_us slow_mean_us slow_share_pct")
    for k in PHASES:
        values = sorted(r[k] for r in frames)
        subtotal = sum(r[k] for r in slow)
        print(k[:-3], f"{median(values)/1000:.2f}",
              f"{values[(95*len(values)-1)//100]/1000:.2f}",
              f"{values[(99*len(values)-1)//100]/1000:.2f}",
              f"{subtotal/len(slow)/1000:.2f}", f"{100*subtotal/total:.2f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("logs", nargs="+", type=Path)
    args = parser.parse_args()
    try:
        summary(args.logs)
    except (ValueError, OSError, KeyError) as error:
        parser.error(str(error))
