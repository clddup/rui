"""Offline GPUI 0.3.0 press invalidation A/B. Never patch the SDK or Cargo registry."""
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[2]
PATCH = Path(__file__).with_name("gpui-press.patch").resolve()
TARGET = ROOT / "dist" / "press-target"


def output(cwd, *args):
    return subprocess.check_output(args, cwd=cwd, text=True)


def snapshot(work):
    host = next(line.split()[1] for line in output(ROOT, "rustc", "-vV").splitlines()
                if line.startswith("host: "))
    packages = json.loads(output(ROOT, "cargo", "metadata", "--offline", "--locked",
                                 "--format-version=1", "--filter-platform", host))["packages"]
    package, = [p for p in packages if p["name"] == "gpui"]
    if package["version"] != "0.3.0" or not (package["source"] or "").startswith("registry+"):
        raise ValueError("expected registry GPUI 0.3.0")
    shutil.copytree(Path(package["manifest_path"]).parent, work / "gpui")
    for directory in ("crates", "tests", "examples", "xtask"):
        shutil.copytree(ROOT / directory, work / directory,
                        ignore=shutil.ignore_patterns("target", ".DS_Store", ".git"))
    for file in ("Cargo.toml", "Cargo.lock"):
        shutil.copyfile(ROOT / file, work / file)


def patch(work):
    directory = (work / "gpui").relative_to(ROOT).as_posix()
    subprocess.run(["git", "apply", "--no-index", "--directory=" + directory, PATCH],
                   cwd=ROOT, check=True)
    with (work / "Cargo.toml").open("a", encoding="utf-8") as f:
        f.write('\n[patch.crates-io]\ngpui = { path = "gpui" }\n')
    # Change only this package's provenance. Refuse any other dependency update.
    lock = work / "Cargo.lock"
    data, count = re.subn(r'(\nname = "gpui"\nversion = "0\.3\.0"\n)source = .*\nchecksum = .*\n',
                          r'\1', lock.read_text(encoding="utf-8"))
    if count != 1:
        raise ValueError("unexpected GPUI lock entry")
    lock.write_text(data, encoding="utf-8")


def check(work, mode):
    flags = ["--locked", "--offline", "--target-dir", TARGET, "-p", "rui-core-probe",
             "--features", "binding-probe"]
    subprocess.run(["cargo", "test", *flags, "--lib", "--bins", "-p", "rui-monitor"],
                   cwd=work, check=True)
    subprocess.run(["cargo", "build", *flags, "--example", "press_scope",
                    "--example", "cache_input"], cwd=work, check=True)
    examples = TARGET / "debug" / "examples"
    print(output(work, examples / "press_scope", mode), end="", flush=True)
    for scene in ("template", "publish", "click", "button", "switch"):
        result = output(work, examples / "cache_input", scene)
        counts = re.search(r"roots=(\d+) children=(\d+)\npaints=\[(\d+), (\d+), (\d+)\]", result)
        if scene in ("template", "publish"):
            expected = (300, 300, 18900, 0, 300)
        elif mode == "stock":
            expected = (600, 38400, 0, 38100, 300)
        elif scene == "switch":
            expected = (600, 19500, 18900, 19200, 300)
        else:
            expected = (600, 600, 37800, 300, 300)
        if not counts or tuple(map(int, counts.groups())) != expected:
            raise ValueError(f"{mode} {scene}: expected {expected}, got {result}")
        print(mode, scene, counts[0].replace("\n", " "), flush=True)


if __name__ == "__main__":
    TARGET.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=TARGET.parent, prefix="press-") as scratch:
        workspace = Path(scratch)
        snapshot(workspace)
        check(workspace, "stock")
        patch(workspace)
        check(workspace, "press")
