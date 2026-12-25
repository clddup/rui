"""Build, relocate and smoke-test the CLI against a real Git tag."""
from pathlib import Path
import hashlib
import json
import os
import plistlib
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

from release import REPO, TARGETS, require, run, version

URL = "https://github.com/" + REPO
EXE = "cargo-rui.exe" if os.name == "nt" else "cargo-rui"
CLI_VERSION = tomllib.loads((Path(__file__).resolve().parents[2] / "Cargo.toml").read_text(
    encoding="utf-8"))["workspace"]["package"]["version"]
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


def resolve(app, tag, sha, env, token):
    # Only dependency resolution needs private Git access. Do not persist
    # credentials in the repository, Cargo files or the runner's Git config.
    fetch = dict(env, GH_TOKEN=token, CARGO_NET_GIT_FETCH_WITH_CLI="true",
                 GIT_TERMINAL_PROMPT="0", GIT_CONFIG_COUNT="2",
                 GIT_CONFIG_KEY_0="credential.helper", GIT_CONFIG_VALUE_0="",
                 GIT_CONFIG_KEY_1=f"credential.{URL}.helper",
                 GIT_CONFIG_VALUE_1="!gh auth git-credential")
    subprocess.run(["cargo", "generate-lockfile"], cwd=app, check=True, env=fetch)
    check_lock(app / "Cargo.lock", tag, sha)


def verify_archive(path, binary, identifier, app_version, system, arch):
    with tarfile.open(path, "r:gz") as tar:
        names = [binary.name, "rui-app.json"]
        require(tar.getnames() == names and all(tar.getmember(n).isfile() for n in names),
                "unexpected application archive")
        require(tar.getmember(binary.name).mode == 0o755, "wrong executable mode")
        require(tar.getmember("rui-app.json").mode == 0o644, "wrong manifest mode")
        with tar.extractfile("rui-app.json") as manifest:
            meta = json.load(manifest)
        require(meta.get("schema") == 1 and meta.get("identifier") == identifier
                and meta.get("rui_cli_version") == CLI_VERSION
                and meta.get("version") == app_version and meta.get("os") == system
                and meta.get("arch") == arch and meta.get("name") == binary.stem
                and meta.get("bundled_system_libraries") is False
                and meta.get("executable") == binary.name, "wrong application metadata")
        with tar.extractfile(binary.name) as payload, binary.open("rb") as built:
            require(hashlib.file_digest(payload, "sha256").digest()
                    == hashlib.file_digest(built, "sha256").digest(), "wrong executable")


def verify_distribution(cli, app, env):
    out = app / "dist"
    subprocess.run([cli, "bundle", "--out-dir", out], cwd=app, check=True, env=env, timeout=2400)
    identifier = tomllib.loads((app / "Rui.toml").read_text())["app"]["identifier"]
    app_version = tomllib.loads((app / "Cargo.toml").read_text())["package"]["version"]
    if sys.platform == "darwin":
        bundle = out / (app.name + ".app")
        info = plistlib.loads((bundle / "Contents/Info.plist").read_bytes())
        require(info["CFBundleIdentifier"] == identifier and info["CFBundleExecutable"] == app.name
                and info["RuiCLIVersion"] == CLI_VERSION and info["RuiPackageVersion"] == app_version
                and info["CFBundleVersion"] == app_version.split("+")[0].split("-")[0],
                "wrong application plist")
        subprocess.run(["/usr/bin/codesign", "--verify", "--strict", bundle], check=True, env=env)
    else:
        binary = Path(env["CARGO_TARGET_DIR"]) / "release" / (app.name + (".exe" if os.name == "nt" else ""))
        verify_archive(out / (app.name + ".tar.gz"), binary, identifier, app_version,
                       "windows" if os.name == "nt" else "linux", env["TARGET"].split("-")[0])


def verify_live(cli, app, env):
    # Only the disposable preview needs GPUI test-support. Never ship it in the starter.
    fixtures = Path(__file__).resolve().parents[2] / "xtask/fixtures"
    root = tomllib.loads((fixtures.parents[1] / "Cargo.toml").read_text())
    gpui = root["workspace"]["dependencies"]["gpui"]
    with (app / "Cargo.toml").open("a", encoding="utf-8") as manifest:
        manifest.write(f'\n[dependencies.gpui]\nversion = "{gpui}"\nfeatures = ["test-support"]\n')
    template = app / "src/Live.rui"
    shutil.copyfile(fixtures / "Live.rui", template)
    source = (fixtures / "preview.rs").read_text(encoding="utf-8")
    require(source.count("fn main()") == 1, "unexpected preview fixture")
    source = source.replace("fn main()", "fn verify()")
    source += '\nfn main() { verify(); std::fs::write("preview-passed", b"ok").unwrap(); }\n'
    (app / "src/main.rs").write_text(source, encoding="utf-8")
    subprocess.run([cli, "dev", "--live"], cwd=app, check=True, timeout=1200,
                   env=dict(env, RUI_TEST_TEMPLATE=str(template)))
    require((app / "preview-passed").read_bytes() == b"ok", "Live preview did not finish")


def exercise(cli, work, tag, sha, install, token):
    app = work / "test-app"
    manifest = create(cli, app, tag)
    with tempfile.TemporaryDirectory() as cache:
        env = dict(os.environ, CARGO_HOME=cache)
        resolve(app, tag, sha, env, token)
        if install:
            # The Git tag is already cached. Fetch the CLI's pinned registry
            # dependencies from the workspace, then install wholly offline.
            subprocess.run(["cargo", "fetch", "--locked", "--target", os.environ["TARGET"]],
                           check=True, env=env)
            subprocess.run(["cargo", "install", "--locked", "--offline", "--git", URL,
                            "--tag", tag, "--root", work / "installed", "cargo-rui"],
                           cwd=work, check=True, env=env)
        env["CARGO_TARGET_DIR"] = str(app / "target")
        for command in (["cargo", "build"], [cli, "check"], ["cargo", "test"]):
            subprocess.run([*command, "--locked"], cwd=app, check=True, env=env)
        verify_distribution(cli, app, env)
        check_lock(app / "Cargo.lock", tag, sha)
        verify_live(cli, app, env)
        check_lock(app / "Cargo.lock", tag, sha)
    if install:
        # A source installation must work even once its Git checkout is gone.
        other = create(work / "installed/bin" / EXE, work / "from-git", tag)
        require(all(manifest[k] == other[k] for k in ["build-dependencies", "dependencies"]),
                "Git install differs from binary")


def main():
    token = os.environ.pop("GH_TOKEN")
    tag, sha, target = (os.environ[key] for key in ("GITHUB_REF_NAME", "RELEASE_COMMIT", "TARGET"))
    require(target in TARGETS and f"host: {target}" in run("rustc", "-vV").splitlines(),
            "runner target mismatch")
    archive = Path("payload") / f"cargo-rui-{version(tag)}-{target}.tar.gz"
    archive.parent.mkdir(exist_ok=True)
    downloaded = sys.argv[1:] == ["--downloaded"]
    if not downloaded:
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
        exercise(cli, work, tag, sha, not downloaded and target == TARGETS[0], token)


if __name__ == "__main__":
    main()
