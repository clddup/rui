"""Build, relocate and smoke-test the CLI against a real Git tag."""
from pathlib import Path
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

from release import REPO, TARGETS, require, run, version

URL = "https://github.com/" + REPO
EXE = "cargo-rui.exe" if os.name == "nt" else "cargo-rui"
PACKAGES = {"rui", "rui-build", "rui-kit", "rui-compiler", "rui-contract",
            "rui-syntax", "rui-style", "rui-sourcemap"}


def create(cli, app, tag):
    subprocess.run([cli, "new", app.name], cwd=app.parent, check=True,
                   env=dict(os.environ, CARGO_NET_OFFLINE="true"))
    require(not (app / "Cargo.lock").exists(), "copied workspace lock")
    manifest = tomllib.loads((app / "Cargo.toml").read_text())
    for key in ("dependencies", "build-dependencies"):
        for name, dep in manifest[key].items():
            require(dep == {"git": URL, "tag": tag, "version": "=" + version(tag)},
                    f"unexpected dependency for {name}")
    return manifest


def check_lock(path, tag, sha):
    seen = set()
    for package in tomllib.loads(path.read_text())["package"]:
        name = package["name"]
        if name in PACKAGES:
            require(name not in seen and package["version"] == version(tag)
                    and package.get("source") == f"git+{URL}?tag={tag}#{sha}",
                    f"mixed versions or sources for {name}")
            seen.add(name)
    require(seen == PACKAGES, f"missing Rui packages: {PACKAGES - seen}")


def exercise(cli, work, tag, sha, install):
    app = work / "test-app"
    manifest = create(cli, app, tag)
    if install:
        # A source installation must work even once its Git checkout is gone.
        with tempfile.TemporaryDirectory() as cache:
            subprocess.run(["cargo", "install", "--locked", "--git", URL, "--tag", tag,
                            "--root", work / "installed", "cargo-rui"], cwd=work, check=True,
                           env=dict(os.environ, CARGO_HOME=cache))
        other = create(work / "installed/bin" / EXE, work / "from-git", tag)
        require(all(manifest[k] == other[k] for k in ["build-dependencies", "dependencies"]),
                "Git install differs from binary")
    subprocess.run(["cargo", "build"], cwd=app, check=True)
    check_lock(app / "Cargo.lock", tag, sha)
    subprocess.run([cli, "check", "--locked"], cwd=app, check=True)
    subprocess.run(["cargo", "test", "--locked"], cwd=app, check=True)


def main():
    tag, sha, target = (os.environ[key] for key in ("GITHUB_REF_NAME", "RELEASE_COMMIT", "TARGET"))
    require(target in TARGETS and f"host: {target}" in run("rustc", "-vV").splitlines(),
            "runner target mismatch")
    archive = Path("payload") / f"cargo-rui-{version(tag)}-{target}.tar.gz"
    archive.parent.mkdir(exist_ok=True)
    public = sys.argv[1:] == ["--public"]
    if not public:
        with tarfile.open(archive, "x:gz") as tar:
            tar.add(Path("target/release") / EXE, arcname=EXE)
    with tempfile.TemporaryDirectory(prefix="Rui 独立应用 ") as directory:
        work = Path(directory).resolve()
        cli = work / EXE
        with tarfile.open(archive) as tar:
            require(tar.getnames() == [EXE] and tar.getmember(EXE).isfile(), "invalid CLI archive")
            with tar.extractfile(EXE) as src, cli.open("xb") as dest:
                shutil.copyfileobj(src, dest)
        cli.chmod(0o755)
        exercise(cli, work, tag, sha, not public and target == TARGETS[0])


if __name__ == "__main__":
    main()
