"""Offline release policy regression tests. No token, pushes or uploads."""
import io
import json
import os
from pathlib import Path
import tempfile
import tarfile
import unittest
from unittest.mock import patch

import consumer
import release as r

TAG = "v" + r.tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
SHA = "a" * 40
OWNER = dict(GITHUB_ACTOR="clddup", GITHUB_TRIGGERING_ACTOR="clddup",
             GITHUB_ACTOR_ID="123", GITHUB_REPOSITORY_OWNER_ID="123")


class Policy(unittest.TestCase):
    def test_canonical_tag(self):
        r.validate_workspace(Path("."), TAG)
        for bad in ["main", "latest", "v0.4", "v0.4.0-rc.1", "0.4.0", "v2.01.0", "v1.2.3.4"]:
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                r.version(bad)
        with self.assertRaises(SystemExit):
            r.validate_workspace(Path("."), TAG + "1")

    def test_unprotected_tag_still_requires_successful_ci_on_that_commit(self):
        self.enterContext(patch.dict(os.environ, GITHUB_SHA=SHA, GITHUB_REF_PROTECTED="false", **OWNER))
        output = self.enterContext(patch.object(r, "output"))
        self.enterContext(patch.object(r, "run", return_value=SHA))
        self.enterContext(patch.object(r, "tag_commit", return_value=SHA))
        ci = self.enterContext(patch.object(r, "api"))
        ancestor = self.enterContext(patch.object(r.subprocess, "call", return_value=0))
        for branch, sha, status in [("feature", SHA, "success"), ("main", "other", "success"),
                                    ("main", SHA, "cancelled"), ("main", SHA, None)]:
            ci.return_value = {"workflow_runs": [
                {"head_branch": branch, "head_sha": sha, "conclusion": status}]}
            with self.assertRaises(SystemExit):
                r.gate(TAG)
        ci.return_value = {"workflow_runs": [
            {"head_branch": "main", "head_sha": SHA, "conclusion": "success"}]}
        ancestor.return_value = 1
        with self.assertRaises(SystemExit):
            r.gate(TAG)
        output.assert_not_called()
        ancestor.return_value = 0
        r.gate(TAG)
        output.assert_any_call("commit", SHA)

    def test_owner_only_on_push_and_rerun_including_publish_retry(self):
        for changed in ({"GITHUB_ACTOR": "other"}, {"GITHUB_TRIGGERING_ACTOR": "other"},
                        {"GITHUB_ACTOR_ID": "456"}, {"GITHUB_REPOSITORY_OWNER_ID": "456"},
                        {"GITHUB_TRIGGERING_ACTOR": ""}, {"GITHUB_ACTOR_ID": ""}):
            with self.subTest(changed=changed), patch.dict(os.environ, OWNER | changed), \
                 patch.object(r, "api") as api, patch.object(r, "run") as run:
                for step in [r.gate, r.publish]:
                    with self.assertRaisesRegex(SystemExit, "repository owner"):
                        step(TAG)
                api.assert_not_called()
                run.assert_not_called()

    def test_only_lock_resolution_gets_the_read_token(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, TARGET=r.TARGETS[0]), \
             patch.object(consumer, "create", return_value={"dependencies": {}, "build-dependencies": {}}), \
             patch.object(consumer, "verify_distribution") as bundle, patch.object(consumer, "verify_live") as live, \
             patch.object(consumer, "check_lock") as check, patch.object(consumer.subprocess, "run") as run:
            os.environ.pop("GH_TOKEN", None)
            consumer.exercise("cli", Path(tmp), TAG, SHA, True, "read-only")
            for step in [bundle, live]:
                step.assert_called_once()
                self.assertNotIn("GH_TOKEN", step.call_args.args[2])
            self.assertEqual(check.call_count, 3)
            check.assert_called_with(Path(tmp) / "test-app/Cargo.lock", TAG, SHA)
            fetch, *rest = run.call_args_list
            self.assertEqual(fetch.args[0], ["cargo", "generate-lockfile"])
            env = fetch.kwargs["env"]
            self.assertEqual(env["GIT_CONFIG_KEY_1"], f"credential.{consumer.URL}.helper")
            self.assertEqual(env["GH_TOKEN"], "read-only")
            self.assertEqual(env["CARGO_NET_GIT_FETCH_WITH_CLI"], "true")
            for call in rest:
                self.assertNotIn("GH_TOKEN", call.kwargs["env"])
                self.assertNotIn("read-only", str(call.args))
                self.assertIn("--locked", call.args[0])
            self.assertTrue(any("install" in c.args[0] and "--offline" in c.args[0] for c in rest))

    def test_application_archive_matches_the_selected_release_binary(self):
        with tempfile.TemporaryDirectory() as tmp:
            binary = Path(tmp) / "app.exe"
            binary.write_bytes(b"compiled")
            archive = Path(tmp) / "app.tar.gz"
            info = dict(schema=1, identifier="org.example.app", version="1.0.0",
                        rui_cli_version=TAG[1:],
                        name="app", arch="x86_64", bundled_system_libraries=False,
                        os="windows", executable=binary.name)
            with tarfile.open(archive, "w:gz") as tar:
                for name, data in [(binary.name, binary.read_bytes()),
                                   ("rui-app.json", json.dumps(info).encode())]:
                    entry = tarfile.TarInfo(name)
                    entry.size = len(data)
                    entry.mode = 0o755 if name == binary.name else 0o644
                    tar.addfile(entry, io.BytesIO(data))
            args = (archive, binary, info["identifier"], "1.0.0")
            consumer.verify_archive(*args, "windows", "x86_64")
            with patch.object(consumer, "CLI_VERSION", "0.0.0"), self.assertRaisesRegex(SystemExit, "metadata"):
                consumer.verify_archive(*args, "windows", "x86_64")
            with self.assertRaisesRegex(SystemExit, "metadata"):
                consumer.verify_archive(*args, "linux", "x86_64")
            with self.assertRaisesRegex(SystemExit, "metadata"):
                consumer.verify_archive(*args, "windows", "aarch64")
            binary.write_bytes(b"another build")
            with self.assertRaisesRegex(SystemExit, "executable"):
                consumer.verify_archive(*args, "windows", "x86_64")

    def test_hotfix_cannot_steal_latest(self):
        releases = [dict(draft=False, prerelease=False, tag_name="v0.10.0")]
        self.assertFalse(r.latest("v0.9.11", releases))
        self.assertTrue(r.latest("v0.10.1", releases))

    def test_single_git_source(self):
        with tempfile.TemporaryDirectory() as tmp:
            lock = Path(tmp) / "Cargo.lock"
            blocks = [f'[[package]]\nname="{n}"\nversion="{TAG[1:]}"\n'
                      f'source="git+{consumer.URL}?tag={TAG}#{SHA}"\n' for n in consumer.PACKAGES]
            lock.write_text("".join(blocks))
            consumer.check_lock(lock, TAG, SHA)
            for bad in [blocks[0], blocks[0].replace(SHA, "b" * 40),
                        '[[package]]\nname="rui"\nversion="0.4.0"\n']:
                lock.write_text("".join(blocks[1:]) + blocks[0] + bad)
                with self.assertRaises(SystemExit):
                    consumer.check_lock(lock, TAG, SHA)


class Publication(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name) / "payload"
        self.folder.mkdir()
        self.enterContext(patch.object(r, "PAYLOAD", self.folder))
        self.enterContext(patch.dict(os.environ, OWNER, RELEASE_COMMIT=SHA, GITHUB_RUN_ID="42",
                                     GITHUB_OUTPUT=tmp.name + "/output",
                                     GITHUB_STEP_SUMMARY=tmp.name + "/summary"))
        plugin = json.loads(Path("editors/vscode/package.json").read_text())["version"]
        for platform in r.TARGETS:
            (self.folder / f"cargo-rui-{TAG[1:]}-{platform}.tar.gz").write_bytes(b"cli")
        for platform in ("macos-arm64", "source"):
            (self.folder / f"rui-{TAG[1:]}-{platform}.tar.gz").write_bytes(b"archive")
        (self.folder / f"rui-{plugin}.vsix").write_bytes(b"vsix")
        r.seal(TAG)
        self.expected = r.digest(self.folder / r.SUMS)
        os.environ["CANDIDATE_DIGEST"] = self.expected

    def test_changed_assets_block_release(self):
        r.verify(self.folder, TAG, SHA, self.expected)
        (self.folder / r.NOTES).write_text("different")
        with self.assertRaises(SystemExit):
            r.verify(self.folder, TAG, SHA, self.expected)
        (self.folder / r.MANIFEST).unlink()
        (self.folder / r.SUMS).unlink()
        (self.folder / f"cargo-rui-{TAG[1:]}-{r.TARGETS[0]}.tar.gz").unlink()
        with self.assertRaises(SystemExit):
            r.seal(TAG)

    def test_tag_drift_stops_before_writes(self):
        with patch.object(r, "tag_commit", return_value="other"), \
             patch.object(r, "run") as run, self.assertRaises(SystemExit):
            r.publish(TAG)
        run.assert_not_called()

    def test_fresh_draft_requires_existing_tag(self):
        with patch.object(r, "tag_commit", return_value=SHA), \
             patch.object(r, "api", return_value=[[]]), patch.object(r, "run") as run:
            run.side_effect = SystemExit("simulate missing tag")
            with self.assertRaisesRegex(SystemExit, "missing tag"):
                r.publish(TAG)
            run.assert_called_once()
            args = run.call_args.args
            self.assertEqual(args[:4], ("gh", "release", "create", TAG))
            self.assertIn("--verify-tag", args)
            self.assertIn("--draft", args)

    def test_cannot_replace_published_version_with_new_digest(self):
        existing = dict(id=1, tag_name=TAG, name="Rui " + TAG[1:], draft=False,
                        prerelease=False, body="different release")
        with patch.object(r, "tag_commit", return_value=SHA), \
             patch.object(r, "api", return_value=[[existing]]) as api, patch.object(r, "run") as run:
            with self.assertRaisesRegex(SystemExit, "metadata changed"):
                r.publish(TAG)
            api.assert_called_once_with("releases?per_page=100", "--paginate", "--slurp")
            run.assert_not_called()

    def test_resume_only_missing_assets_and_recheck_before_publish(self):
        remote = {r.NOTES: (self.folder / r.NOTES).read_bytes()}
        draft = dict(id=1, draft=True, prerelease=False, name="Rui " + TAG[1:], tag_name=TAG,
                     body=remote[r.NOTES].decode().strip() + f"\n\nSHA256SUMS: `{self.expected}`",
                     html_url="offline")
        uploads = []

        def api(path, *args):
            draft["assets"] = [dict(id=name, name=name, state="uploaded") for name in remote]
            if path.startswith("releases?"):
                return [[draft]]
            self.assertEqual(path, "releases/1")
            if args:
                self.assertIn("draft=false", args)
                self.assertEqual(set(remote), set(r.inventory(self.folder)))
                draft["draft"] = False
            return draft

        def gh(*args):
            self.assertEqual(args[:3], ("gh", "release", "upload"))
            for asset in args[6:]:
                self.assertNotIn(asset.name, remote)
                uploads.append(asset.name)
                remote[asset.name] = asset.read_bytes()

        def download(cmd):
            return remote[cmd[2].split("/")[-1]]

        with patch.object(r, "tag_commit", return_value=SHA), \
             patch.object(r, "api", api), patch.object(r, "run", gh), \
             patch.object(r.subprocess, "check_output", download):
            original = remote[r.NOTES]
            remote[r.NOTES] = b"corrupt"
            with self.assertRaises(SystemExit):
                r.publish(TAG)
            self.assertEqual(uploads, [])
            remote[r.NOTES] = original
            r.publish(TAG)
            self.assertFalse(draft["draft"])
            r.publish(TAG)
            self.assertEqual(len(uploads), len(remote) - 1)
