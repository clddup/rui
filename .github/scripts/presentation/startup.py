"""Profile a disposable macOS app from Rust main to first Metal presentation."""
import argparse
import math
from pathlib import Path
import statistics
import subprocess

if __package__:
    from . import build
    from .run import fields, p95
else:
    import build
    from run import fields, p95


def instrument(out, apps):
    work = build.prepare(out)
    runtime = work / "crates/rui/src/runtime.rs"
    root = "        self.pointer.wrap(view, window, cx)"
    runtime.write_text(build.insert(runtime.read_text(), root,
        '        unsafe extern "C" { fn app_root(); } unsafe { app_root(); }\n' + root))
    # Metal renderer entries also include presentations of the old scene.
    window = out / "gpui/src/window.rs"
    code = window.read_text()
    for anchor, counter in [
            ("    pub fn draw(&mut self, cx: &mut App) -> ArenaClearNeeded {", "app_draw"),
            ("                } else if needs_present {", "app_represent")]:
        code = build.insert(code, anchor, anchor +
            f'\n    unsafe extern "C" {{ fn {counter}(); }} unsafe {{ {counter}(); }}')
    window.write_text(code)
    for app in apps:
        main = work / f"examples/{app}/src/main.rs"
        entry = "fn main() -> std::io::Result<()> {"
        main.write_text(build.insert(main.read_text(), entry,
            entry + '\n    unsafe extern "C" { fn app_started(); } unsafe { app_started(); }'))
        package = "rui-" + app
        build.link(out, "startup", ["-p", package, "--bin", package], package, package,
                   instrument_window=True)


def report(paths):
    rows = []
    if not paths or len({p.resolve() for p in paths}) != len(paths):
        raise ValueError("missing or repeated run")
    for path in paths:
        lines = path.read_text().splitlines()
        if any(line.startswith("invalid=") for line in lines):
            raise ValueError(f"invalid run: {path}")
        first, = [line for line in lines if line.startswith("first_ms=")]
        row = {k: float(v) for k, v in fields(first).items()}
        if (set(row) != {"first_ms", "submit_ms", "seconds", "cpu_pct", "footprint_mb",
                         "roots", "draws", "gpui_draws", "present_only", "scale", "first_key"}
                or not all(math.isfinite(v) and v >= 0 for v in row.values())
                or row["first_key"] not in (0, 1)
                or not all(row[k].is_integer() for k in ("roots", "draws", "gpui_draws", "present_only"))
                or not 0 < row["submit_ms"] < row["first_ms"]
                or row["seconds"] < 3 or not row["scale"] or not row["footprint_mb"]):
            raise ValueError(f"incomplete timing: {path}")
        rows.append(row)
    if len({r["scale"] for r in rows}) != 1:
        raise ValueError("mixed display scale")
    print(paths[0].stem, "runs", len(rows), "scale", rows[0]["scale"])
    for key in ("first_ms", "submit_ms", "first_key", "cpu_pct", "footprint_mb", "roots",
                "gpui_draws", "present_only", "draws"):
        series = [r[key] for r in rows]
        print(key, "first", series[0], "median", statistics.median(series), "p95", p95(series))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["build", "run", "report"])
    parser.add_argument("out", type=Path)
    parser.add_argument("apps", nargs="+", choices=["tint", "monitor"])
    parser.add_argument("--rounds", type=int, default=5)
    args = parser.parse_args()
    out = args.out.resolve()
    if args.rounds < 1 or len(set(args.apps)) != len(args.apps):
        parser.error("expected positive rounds and distinct apps")
    if args.action == "build":
        instrument(out, args.apps)
    else:
        logs = {app: [out / f"{app}-{i}.log" for i in range(args.rounds)] for app in args.apps}
        if args.action == "run":
            for i in range(args.rounds):
                for app in (args.apps if i % 2 == 0 else reversed(args.apps)):
                    path = logs[app][i]
                    try:
                        with path.open("x") as stream:
                            subprocess.run([out / ("rui-" + app)], stdout=stream,
                                           stderr=subprocess.STDOUT, timeout=30, check=True)
                    except (subprocess.CalledProcessError, subprocess.TimeoutExpired) as error:
                        with path.open("a") as stream:
                            print(f"\ninvalid={type(error).__name__}", file=stream)
                        raise ValueError(f"startup probe failed: {path}") from error
        for paths in logs.values():
            report(paths)
