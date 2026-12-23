"""Compare the visible viewport at the same position after navigation has ended."""
from pathlib import Path
import sys


def counts(name, cached):
    lines = (Path("target/live") / name / "events.log").read_text().splitlines()
    assert f"cache={str(cached).lower()}," in lines[0]
    assert lines[-1].startswith("complete,") and "second_released=true" in lines[-1]
    rows = [s.split(",") for s in lines if s.startswith("sample,")]
    # The driver is chosen by GPUI visibility, not the creation order.
    series = [r for r in rows if 5 <= float(r[1]) < 9 and r[11] == "100000"]
    assert [int(float(r[1])) for r in series] == [5, 6, 7, 8], "viewport did not settle"
    assert len({r[2] for r in series}) == 1
    assert all(r[3] == "true" and r[8] == "0" for r in series)
    batches, script, builds, seq = [
        int(series[-1][i]) - int(series[0][i]) for i in (5, 6, 9, 17)
    ]
    print(name, "batches", batches, "JS", script, "list builds", builds, "sequence builds", seq)
    assert seq > 0 and 0 < script < seq
    return builds, seq


control, total = counts(sys.argv[1], False)
cached, visible = counts(sys.argv[2], True)
assert control == total and cached < visible / 10
