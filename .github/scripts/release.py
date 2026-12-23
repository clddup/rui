"""Tag guard, release manifest and GitHub publication. Python 3.11+, gh."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tomllib

REPO = "clddup/rui"
TARGETS = ("x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc", "aarch64-apple-darwin")
PAYLOAD = Path("payload")
NOTES = "RELEASE.md"
MANIFEST = "release.json"
SUMS = "SHA256SUMS"


def require(condition, reason):
    if not condition:
        raise SystemExit(reason)


def version(tag):
    number = r"(?:0|[1-9][0-9]*)"
    require(re.fullmatch(rf"v{number}\.{number}\.{number}", tag), "expected vX.Y.Z")
    return tag[1:]


def run(*args):
    return subprocess.check_output(args, text=True).strip()


def api(path, *args):
    return json.loads(run("gh", "api", f"repos/{REPO}/{path}", *args))


def tag_commit(tag):
    obj = api(f"git/ref/tags/{tag}")["object"]
    if obj["type"] == "tag":
        obj = api("git/tags/" + obj["sha"])["object"]
    require(obj["type"] == "commit", "not a commit tag")
    return obj["sha"]


def output(key, value):
    with open(os.environ["GITHUB_OUTPUT"], "a") as f:
        print(f"{key}={value}", file=f)


def validate_workspace(root, tag):
    v = version(tag)
    workspace = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]
    require(workspace["package"]["version"] == v, "workspace version != Tag")
    for manifest in (root / "crates").glob("*/Cargo.toml"):
        package = tomllib.loads(manifest.read_text())["package"]
        name = package["name"]
        require(package["version"] == {"workspace": True}, f"{name}: not inherited")
        if name != "cargo-rui":
            dep = workspace["dependencies"][name]
            require(dep["version"] == "=" + v and dep["path"] == f"crates/{name}",
                    f"{name}: update exact workspace dependency")
    notes = (root / NOTES).read_text()
    require(notes.startswith(f"# Rui {v}\n") and f"--tag {tag} cargo-rui" in notes,
            "update RELEASE.md and the installation command")


def gate(tag):
    require(os.environ.get("GITHUB_REF_PROTECTED") == "true", "protect release tags first")
    validate_workspace(Path("."), tag)
    sha = run("git", "rev-parse", "HEAD")
    # An annotated ref and a lightweight tag must resolve to the same commit
    # as the event, including on reruns after a branch has advanced.
    event_commit = run("git", "rev-parse", os.environ["GITHUB_SHA"] + "^{commit}")
    require(sha == event_commit == tag_commit(tag), "Tag moved")
    series = version(tag).rsplit(".", 1)[0]
    runs = api(f"actions/workflows/ci.yml/runs?event=push&head_sha={sha}&per_page=100")
    for branch in ("main", f"hotfix/{series}"):
        ci = next((r for r in runs["workflow_runs"]
                   if r["head_branch"] == branch and r["head_sha"] == sha), None)
        if ci and ci["conclusion"] == "success" and not subprocess.call(
                ["git", "merge-base", "--is-ancestor", sha, f"origin/{branch}"]):
            break
    else:
        raise SystemExit("expected a reviewed commit with successful branch CI")
    output("commit", sha)
    output("version", version(tag))


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def inventory(folder):
    result = {}
    for path in sorted(folder.iterdir()):
        require(path.is_file() and not path.is_symlink() and path.stat().st_size,
                f"invalid asset {path}")
        result[path.name] = digest(path)
    return result


def sums(hashes):
    return "".join(f"{hashes[name]}  {name}\n" for name in sorted(hashes))


def seal(tag):
    v = version(tag)
    plugin = json.loads(Path("editors/vscode/package.json").read_text())["version"]
    version("v" + plugin)
    toolchain = tomllib.loads(Path("rust-toolchain.toml").read_text())["toolchain"]["channel"]
    assets = {f"cargo-rui-{v}-{t}.tar.gz": t for t in TARGETS}
    assets.update({f"rui-{v}-source.tar.gz": "source",
                   f"rui-{v}-macos-arm64.tar.gz": "aarch64-apple-darwin",
                   f"rui-{plugin}.vsix": "vscode", NOTES: "notes"})
    (PAYLOAD / NOTES).write_bytes(Path(NOTES).read_bytes())
    hashes = inventory(PAYLOAD)
    require(hashes.keys() == assets.keys(), f"unexpected/missing assets: {hashes.keys() ^ assets.keys()}")
    data = {
        "version": v, "tag": tag, "commit": os.environ["RELEASE_COMMIT"],
        "rust": toolchain, "vscode": plugin, "lsp": v,
        "workflow": f"https://github.com/{REPO}/actions/runs/{os.environ['GITHUB_RUN_ID']}",
        "signing": "development build; macOS ad hoc, no Developer ID or notarization",
        "assets": [{"name": name, "target": assets[name], "sha256": value,
                    "bytes": (PAYLOAD / name).stat().st_size} for name, value in hashes.items()]
    }
    (PAYLOAD / MANIFEST).write_text(json.dumps(data, indent=2) + "\n")
    hashes[MANIFEST] = digest(PAYLOAD / MANIFEST)
    (PAYLOAD / SUMS).write_text(sums(hashes))
    fingerprint = digest(PAYLOAD / SUMS)
    output("digest", fingerprint)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as f:
        print(f"### {tag} · {data['commit']}\n\nSHA256SUMS: `{fingerprint}`\n", file=f)
        print("~~~\n" + sums(hashes) + "~~~", file=f)


def verify(folder, tag, sha, expected):
    hashes = inventory(folder)
    require(hashes.pop(SUMS) == expected, "candidate digest changed")
    require((folder / SUMS).read_bytes() == sums(hashes).encode(), "asset set or hash changed")
    manifest = json.loads((folder / MANIFEST).read_text())
    require(manifest["tag"] == tag and manifest["commit"] == sha, "wrong release")
    hashes[SUMS] = expected
    return hashes


def require_approval():
    env = api("environments/release")
    require(any(rule["type"] == "required_reviewers" and rule.get("reviewers")
                for rule in env["protection_rules"]), "configure release environment reviewers")
    reviews = api(f"actions/runs/{os.environ['GITHUB_RUN_ID']}/approvals")
    require(any(r["state"] == "approved" and any(e["id"] == env["id"] for e in r["environments"])
                for r in reviews), "no release approval")


def latest(tag, releases):
    def key(name):
        return tuple(map(int, version(name).split(".")))
    return all(key(tag) > key(r["tag_name"]) for r in releases
               if not r["draft"] and not r["prerelease"] and r["tag_name"] != tag
               and re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", r["tag_name"]))


def check_remote(release, hashes, complete):
    seen = set()
    for asset in release["assets"]:
        name = asset["name"]
        require(name in hashes and name not in seen and asset["state"] == "uploaded",
                f"unexpected or incomplete asset: {name}")
        content = subprocess.check_output(["gh", "api", f"repos/{REPO}/releases/assets/{asset['id']}",
                                           "-H", "Accept: application/octet-stream"])
        require(hashlib.sha256(content).hexdigest() == hashes[name], f"remote mismatch: {name}")
        seen.add(name)
    require(not complete or seen == hashes.keys(), "missing uploaded assets")
    return seen


def publish(tag):
    sha, expected = os.environ["RELEASE_COMMIT"], os.environ["CANDIDATE_DIGEST"]
    require_approval()
    require(tag_commit(tag) == sha, "Tag changed after validation")
    hashes = verify(PAYLOAD, tag, sha, expected)
    pages = api("releases?per_page=100", "--paginate", "--slurp")
    releases = [item for page in pages for item in page]
    matches = [r for r in releases if r["tag_name"] == tag]
    require(len(matches) <= 1, "ambiguous Release")
    body = (PAYLOAD / NOTES).read_text().strip() + f"\n\nSHA256SUMS: `{expected}`"
    title = f"Rui {version(tag)}"
    if matches:
        release = matches[0]
    else:
        # --verify-tag prevents gh from silently creating a tag from main.
        run("gh", "release", "create", tag, "--repo", REPO, "--draft", "--verify-tag",
            "--title", title, "--notes", body)
        identifier = run("gh", "release", "view", tag, "--repo", REPO, "--json", "databaseId",
                         "--jq", ".databaseId")
        release = api("releases/" + identifier)
    path = f"releases/{release['id']}"

    def validate(item):
        require(item["tag_name"] == tag and item["name"] == title and not item["prerelease"]
                and item["body"].replace("\r\n", "\n").strip() == body, "Release metadata changed")

    validate(release)
    if release["draft"]:
        existing = check_remote(release, hashes, False)
        missing = [PAYLOAD / name for name in hashes if name not in existing]
        if missing:
            run("gh", "release", "upload", tag, "--repo", REPO, *missing)
        ready = api(path)
        validate(ready)
        check_remote(ready, hashes, True)
        require(ready["draft"] and tag_commit(tag) == sha, "draft or tag changed")
        release = api(path, "-X", "PATCH", "-F", "draft=false", "-f",
                      "make_latest=" + str(latest(tag, releases)).lower())
    validate(release)
    require(not release["draft"], "release still in draft")
    check_remote(release, hashes, True)
    print(release["html_url"])


if __name__ == "__main__":
    tag = os.environ["GITHUB_REF_NAME"]
    version(tag)
    require(os.environ["GITHUB_REPOSITORY"] == REPO and os.environ["GITHUB_EVENT_NAME"] == "push"
            and os.environ["GITHUB_REF"] == "refs/tags/" + tag, "not a release tag push")
    {"gate": gate, "seal": seal, "publish": publish}[sys.argv[1]](tag)
