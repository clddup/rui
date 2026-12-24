import tempfile
import unittest
from pathlib import Path

import scroll


class Frames(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.log = Path(folder.name) / "trace.log"
        self.data = "scale=1\n" + "".join(
            f"burst={i} events=120 roots=1 draws=1 siblings=0\n"
            f"trace={i} frame=1 draw_ns=10 request_ns=4 root_ns=2 prepaint_ns=3 paint_ns=2 rest_ns=1\n"
            f"clicked={i*120} latest={i}\n" for i in range(1, 5)
        ) + "initial=0 stress_passed=true\n"

    def test_root_is_part_of_request(self):
        self.log.write_text(self.data)
        scale, frames = scroll.read_run(self.log)
        self.assertEqual((scale, len(frames)), (1, 4))
        with self.assertRaisesRegex(ValueError, "repeated log"):
            scroll.summary([self.log, self.log])

    def test_rejects_incomplete_or_inconsistent_frames(self):
        block = self.data.splitlines(keepends=True)[1:4]
        for old, new in [
            ("scale=1", "scale=nan"), ("siblings=0", "siblings=2"),
            ("".join(block[1:]), ""), ("".join(block), "".join(block*2)),
            ("passed=true", "passed=false"), ("draws=1", "draws=2"),
            ("root_ns=2", "root_ns=5"), ("frame=1", "frame=2"),
            ("draw_ns=10", "draw_ns=12"), ("trace=2", "trace=1"),
            ("clicked=480 latest=4\n", ""), ("clicked=240", "clicked=120"),
        ]:
            with self.subTest(old=old):
                self.log.write_text(self.data.replace(old, new, 1))
                with self.assertRaises(ValueError):
                    scroll.read_run(self.log)


if __name__ == "__main__":
    unittest.main()
