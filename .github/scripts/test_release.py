"""Offline release policy regression tests. No token, pushes or uploads."""
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import consumer
import release as r

TAG = "v" + r.tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
SHA = "a" * 40


class Policy(unittest.TestCase):
    def test_canonical_tag(self):
        r.validate_workspace(Path("."), TAG)
        for bad in ["main", "latest", "v0.4", "v0.4.0-rc.1", "0.4.0", "v2.01.0", "v1.2.3.4"]:
            with self.subTest(bad=bad), self.assertRaises(SystemExit):
                r.version(bad)
        with self.assertRaises(SystemExit):
            r.validate_workspace(Path("."), TAG + "1")

    def test_requires_protected_tag_and_successful_ci_on_that_commit(self):
        env = self.enterContext(patch.dict(os.environ, GITHUB_SHA=SHA, GITHUB_REF_PROTECTED="false"))
        output = self.enterContext(patch.object(r, "output"))
        self.enterContext(patch.object(r, "run", return_value=SHA))
        self.enterContext(patch.object(r, "tag_commit", return_value=SHA))
        ci = self.enterContext(patch.object(r, "api"))
        ancestor = self.enterContext(patch.object(r.subprocess, "call", return_value=0))
        with self.assertRaises(SystemExit):
            r.gate(TAG)
        env["GITHUB_REF_PROTECTED"] = "true"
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

    def test_cannot_publish_without_reviewers_and_matching_approval(self):
        with patch.dict(os.environ, GITHUB_RUN_ID="123"), patch.object(r, "api") as api:
            api.return_value = {"protection_rules": []}
            with self.assertRaises(SystemExit):
                r.require_approval()
            env = {"id": 7, "protection_rules": [{"type": "required_reviewers", "reviewers": [1]}]}
            for state, ident in [("rejected", 7), ("approved", 8)]:
                api.side_effect = [env, [{"state": state, "environments": [{"id": ident}]}]]
                with self.assertRaises(SystemExit):
                    r.require_approval()
            api.side_effect = [env, [{"state": "approved", "environments": [{"id": 7}]}]]
            r.require_approval()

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
        self.enterContext(patch.dict(os.environ, RELEASE_COMMIT=SHA, GITHUB_RUN_ID="42",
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
        with patch.object(r, "require_approval"), patch.object(r, "tag_commit", return_value="other"), \
             patch.object(r, "run") as run, self.assertRaises(SystemExit):
            r.publish(TAG)
        run.assert_not_called()

    def test_fresh_draft_requires_existing_tag(self):
        with patch.object(r, "require_approval"), patch.object(r, "tag_commit", return_value=SHA), \
             patch.object(r, "api", return_value=[[]]), patch.object(r, "run") as run:
            run.side_effect = SystemExit("simulate missing tag")
            with self.assertRaisesRegex(SystemExit, "missing tag"):
                r.publish(TAG)
            run.assert_called_once()
            args = run.call_args.args
            self.assertEqual(args[:4], ("gh", "release", "create", TAG))
            self.assertIn("--verify-tag", args)
            self.assertIn("--draft", args)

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

        with patch.object(r, "require_approval"), patch.object(r, "tag_commit", return_value=SHA), \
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
