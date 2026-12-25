"""Run visible release windows sequentially. Pass the binary and a NEW output directory."""
import csv
import subprocess
import sys
from pathlib import Path


def run(exe, out):
    out.mkdir(parents=True, exist_ok=False)
    # Rotate the start mode and balance immediate predecessor effects.
    order = ["plain", "select", "both", "keep"]
    with (out / "summary.csv").open("w", newline="", encoding="utf8") as f:
        writer = None
        for group in range(4):
            for pos, offset in enumerate([0, 1, 3, 2]):
                mode = order[(group + offset) % 4]
                index = 4 * group + pos + 1
                proc = subprocess.run(
                    [str(exe), mode], capture_output=True, timeout=30,
                    text=True, encoding="utf8", errors="replace",
                )
                log = out / f"{index:02}-{mode}.txt"
                log.write_text(proc.stdout + proc.stderr, encoding="utf8")
                proc.check_returncode()
                summary, = [line for line in proc.stdout.splitlines() if line.startswith("summary ")]
                values = dict(field.split("=", 1) for field in summary.split()[1:])
                if values["passed"] != "true" or values["mode"] != mode:
                    raise RuntimeError(f"Window validation failed in {log}")
                if writer is None:
                    writer = csv.DictWriter(f, fieldnames=["run", *values])
                    writer.writeheader()
                writer.writerow({"run": index, **values})
                f.flush()
                print(index, summary, flush=True)


if __name__ == "__main__":
    run(Path(sys.argv[1]).resolve(strict=True), Path(sys.argv[2]))
