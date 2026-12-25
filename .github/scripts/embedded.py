"""Offline CLI and application relocation smoke test; no Git tag or SDK directory."""
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib

from consumer import EXE, PACKAGES, require, run, verify_distribution, verify_live


def check_authoring(work, env):
    """Use the relocated SDK as both a library author and its independent caller."""
    fixtures = Path(__file__).resolve().parents[2] / "tests"
    # Do not reuse the Live harness: it adds a direct GPUI test dependency.
    project = "parts-client"
    subprocess.run(["cargo", "rui", "new", project], cwd=work, env=env, check=True)
    app = work / project
    library = app / "widget-lib"
    (library / "src").mkdir(parents=True)
    (library / "Cargo.toml").write_text(
        """[package]
name = "widget-lib"
edition = "2024"
version = "0.1.0"
[dependencies]
rui = { path = "../vendor/rui/crates/rui" }
[build-dependencies]
rui-build = { path = "../vendor/rui/crates/rui-build" }
""", encoding="utf-8")
    (library / "src/lib.rs").write_text("rui::components!();\n", encoding="utf-8")
    shutil.copyfile(app / "build.rs", library / "build.rs")
    shutil.copyfile(fixtures / "widget-lib/src/ChoiceList.rui", library / "src/ChoiceList.rui")
    with (app / "Cargo.toml").open("a", encoding="utf-8") as manifest:
        manifest.write('\n[dependencies.widget-lib]\npath = "widget-lib"\n')
    for name in ("TagFilter.rui", "TagRow.rui", "VirtualParts.rui"):
        shutil.copyfile(fixtures / "consumer/src" / name, app / "src" / name)
    (app / "src/App.rui").write_text(
        "use crate::TagFilter;\nuse rui_kit::Panel;\n"
        "fn App() -> View { return (<Panel><TagFilter/></Panel>); }\n",
        encoding="utf-8")
    subprocess.run(["cargo", "rui", "check"], cwd=app, env=env, check=True)
    relocated = work / "组件库验证" / project
    relocated.parent.mkdir()
    app.rename(relocated)
    subprocess.run(["cargo", "rui", "check", "--locked"], cwd=relocated, env=env, check=True)
    subprocess.run(["cargo", "build", "--locked"], cwd=relocated, env=env, check=True)
    print("PASS: standalone .rui library and caller with typed row parts and adapted events")


def check(cli, work, cache):
    host, = [line.split()[1] for line in run("rustc", "-vV").splitlines()
             if line.startswith("host: ")]
    env = dict(os.environ, CARGO_NET_OFFLINE="true", CARGO_TARGET_DIR=str(cache),
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_TERM_COLOR="never", TARGET=host,
               PATH=str(cli.parent) + os.pathsep + os.environ["PATH"])
    project = "demo-client"
    subprocess.run(["cargo", "rui", "new", project], cwd=work, env=env, check=True)
    app = work / project
    manifest = tomllib.loads((app / "Cargo.toml").read_text(encoding="utf-8"))
    for section in ("dependencies", "build-dependencies"):
        for name, spec in manifest[section].items():
            require(spec["path"] == f"vendor/rui/crates/{name}", "external Rui source")
    subprocess.run(["cargo", "rui", "check"], cwd=app, env=env, check=True)
    lock = (app / "Cargo.lock").read_bytes()
    packages = tomllib.loads(lock.decode())["package"]
    seen = [p for p in packages if p["name"] in PACKAGES]
    require(len(seen) == len(PACKAGES) and {p["name"] for p in seen} == PACKAGES
            and all("source" not in p and "=" + p["version"] == manifest["dependencies"]["rui"]["version"]
                    for p in seen), "mixed Rui versions or sources")
    moved = work / "迁移后" / project
    moved.parent.mkdir()
    app.rename(moved)
    template = moved / "src/App.rui"
    original = template.read_bytes()
    template.write_text('fn App() -> View { return (<div><Unclosed></div>); }', encoding="utf-8")
    failed = subprocess.run(["cargo", "rui", "check", "--locked"], cwd=moved, env=env,
                            capture_output=True)
    require(failed.returncode != 0 and b"App.rui:1:" in failed.stderr,
            "missing template diagnostic: " + failed.stderr.decode(errors="replace"))
    template.write_bytes(original)
    subprocess.run(["cargo", "rui", "check", "--locked"], cwd=moved, env=env, check=True)
    verify_distribution(cli, moved, env)
    require(lock == (moved / "Cargo.lock").read_bytes(), "lock drift after relocation")
    verify_live(cli, moved, env)
    print("PASS: local sources, relocation, diagnostics, locked rebuild, bundle and Live")
    check_authoring(work, env)


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="Rui 单文件 ") as directory:
        root = Path(directory).resolve()
        executable = root / "bin" / EXE
        executable.parent.mkdir()
        shutil.copy2(sys.argv[1], executable)
        check(executable, root, Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else root / "target")
