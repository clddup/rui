"""Fixtures exercise only the evidence parser; they are never written to an acceptance directory."""
from pathlib import Path
import json
import tempfile
import unittest
from unittest.mock import patch

import r6
from presentation import run, startup


class Gate(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name) / "sample.log"
        self.data = "".join(
            f"frame={i} event={i}.0 handler={i}.001 hook={i}.002 presented={i}.010 callback={i}.011\n"
            for i in range(1, 91))
        self.data += "mode=Plain source=manual issued=90 skipped=12 late=1 final=90 passed=true\n"

    def parse(self, data):
        self.path.write_text(data, encoding="utf-8")
        return run.parse(self.path, "plain", "manual")

    def test_excludes_warmup(self):
        values, skipped, late = self.parse(self.data)
        self.assertEqual((len(values), skipped, late), (75, 12, 1))
        self.assertAlmostEqual(run.p95(values), 10)

    def test_startup_rejects_partial_measurements_and_mixed_scales(self):
        valid = ("first_ms=115.0 submit_ms=100 seconds=3.01 cpu_pct=0.03 "
                 "footprint_mb=52.0 roots=0 draws=0 gpui_draws=0 present_only=0 scale=1.5 first_key=0\n")
        self.path.write_text(valid)
        other = self.path.with_name("other.log")
        with patch("builtins.print"):
            startup.report([self.path])
        for old, new in (("1.5 first_key", "2.0 first_key"), ("=115.0", "=99.0"),
                         ("=3.01", "=2.9"), ("=0.03", "=nan"), ("roots=0", ""),
                         ("gpui_draws=0", "gpui_draws=0.1"), ("present_only=0", ""),
                         ("\n", "\ninvalid=window-unavailable\n")):
            other.write_text(valid.replace(old, new))
            with self.assertRaises(ValueError):
                startup.report([self.path, other])

    def test_press_requires_root_timing_and_cannot_replace_motion(self):
        rows = self.data.splitlines()[:30]
        rows = [f"{line} root={n}.0011 built={n}.0014" for n, line in enumerate(rows, 1)]
        rows.append("mode=Plain source=click issued=30 skipped=0 late=0 final=30 passed=true")
        data = "\n".join(rows)
        self.path.write_text(data)
        parts = []
        self.assertEqual(len(run.parse(self.path, "plain", "click", parts)[0]), 25)
        self.assertEqual(len(parts), 25)
        self.assertAlmostEqual(parts[0][2], .3)
        with self.assertRaises(ValueError):
            self.parse(data)
        for broken in ("", "built=6.003", "built=nan"):
            self.path.write_text(data.replace("built=6.0014", broken))
            with self.assertRaises(ValueError):
                run.parse(self.path, "plain", "click")
        self.path.write_text(data.replace("source=click", "source=quartz-click")
                             .replace("late=0", "late=1"))
        with self.assertRaises(ValueError):
            run.parse(self.path, "plain", "quartz-click")

    def test_keeps_first_fault_when_window_exits(self):
        def fail(cmd, **kwargs):
            self.assertEqual(cmd[-1], "17/20")
            kwargs["stdout"].write("invalid=occluded issued=73\nmode=Both passed=false\n")
            raise run.subprocess.CalledProcessError(2, cmd)

        with patch.object(run.subprocess, "run", side_effect=fail):
            with self.assertRaisesRegex(ValueError, "17/20 both: invalid=occluded issued=73"):
                run.capture("unused", "both", "manual", "17/20", self.path)
        with self.assertRaisesRegex(ValueError, "invalid=occluded"):
            run.parse(self.path, "both", "manual")

    def test_rejects_contamination(self):
        for key, value in (("source=manual", "source=quartz"), ("frame=33", "frame=32"),
                           ("presented=60.010", "presented=0"), ("event=3.0", "event=nan"),
                           ("event=2.0", "event=1.002"), ("mode=Plain", "mode=Both"),
                           ("passed=true", "passed=false"), ("issued=90", "issued=89")):
            with self.subTest(key=key), self.assertRaises(ValueError):
                self.parse(self.data.replace(key, value))

    def test_ax_is_not_listening(self):
        with self.assertRaises(ValueError):
            r6.check_hearing({"mode": "ax", "ax": "pass"})

    def test_modal_node_does_not_prove_app_focus(self):
        rows = [dict(expectedTop=top, matched=True, targetedDialogs=[], focusedDialogs=[top],
                     modal=[top], windowTarget=True)
                for top in ("", "审阅订单", "确认订单", "审阅订单", "")]
        with self.assertRaises(ValueError):
            r6.check_ax(dict(mode="ax", ax="pass", desktopAvailable=True, axTrusted=True, stages=rows))

    def test_no_partial_tray_evidence(self):
        self.path.write_text('{"passed":true}\n')
        with self.assertRaises(ValueError):
            r6.check_windows(self.path)

    def test_rejects_alternate_reader(self):
        alt = dict(binary=dict(sha256="1" * 64, workspaceReader=False))
        with self.assertRaises(ValueError):
            r6.same_reader(alt, alt)
        alt["binary"]["workspaceReader"] = True
        with self.assertRaises(ValueError):
            r6.same_reader(alt, dict(binary=dict(sha256="2" * 64, workspaceReader=True)))

    def test_recheck_windows_transitions(self):
        states = []
        names = ("Start Updating Hide Hiding Restore Showing Restart Hide Hiding "
                 "Restore Showing Finish Passed").split()
        for i, step in enumerate(names):
            shell = 2 if i < 7 else 3
            states.append(dict(step=step, pid=1, hwnd=4, shell=shell, observed_shell=shell,
                               ms=1000 * i, round=1 if i < 7 else 2, max_gap_ms=70,
                               visible=step not in ("Restore", "Showing"), ack=8, full=True))
        rows = [dict(pid=1, session=5, shell=2), dict(first_render_ms=30),
                *states[:2], dict(submit_ms=10), *states[2:], dict(passed=True, exit_ms=1)]

        def validate():
            self.path.write_text("\n".join(map(json.dumps, rows)), encoding="utf-8-sig")
            r6.check_windows(self.path)

        validate()
        for index, key, value in [(7, "shell", 2), (3, "hwnd", 8), (9, "visible", True),
                                  (2, "max_gap_ms", 260), (4, "full", False), (2, "ack", 7)]:
            old = states[index][key]
            states[index][key] = value
            with self.subTest(key=key), self.assertRaises(ValueError):
                validate()
            states[index][key] = old

    def test_missing_observation(self):
        active = dict(desktopAvailable=True, voiceOver=True)
        rows = [dict(step=s, passed=True, note="fixture") for s in r6.reader.STEPS]
        report = dict(mode="manual", hearing="pass", observations=rows, after=active, **active)
        r6.check_hearing(report)
        rows[-1]["note"] = " "
        with self.assertRaises(ValueError):
            r6.check_hearing(report)


if __name__ == "__main__":
    unittest.main()
