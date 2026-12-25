"""Check an actual Win32 click on a retained control, sent only to the probe HWND."""
import ctypes as c
import os
from pathlib import Path
import subprocess
import sys
import time

from PIL import ImageChops
from compare import client


def check(exe, app, point, out):
    # Logical coordinates in a 980 x 710 client. Check the changed part of
    # the control as well as matching all client pixels across the two modes.
    reference = None
    resized = None
    for mode in ("plain", "split"):
        name = f"{app}_{mode}"
        with subprocess.Popen([exe, name], stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, encoding="utf8",
                              env=dict(os.environ, RUI_PROBE_CAPTURE="1")) as p:
            for line in p.stdout:
                if not line.startswith("edited "):
                    continue
                hwnd, previous = client(p.pid)
                x = round(previous.width * point[0] / 980)
                y = round(previous.height * point[1] / 710)
                pos = x | (y << 16)
                for message, button in [(0x200, 0), (0x201, 1), (0x202, 0)]:
                    if not c.windll.user32.PostMessageW(hwnd, message, button, pos):
                        raise RuntimeError("post failed")
                time.sleep(0.33)
                _, result = client(p.pid)
                result.save(out / f"{name}.png")
                change = ImageChops.difference(previous, result)
                if not change.crop((x-10, y-10, x+10, y+10)).getbbox():
                    raise RuntimeError(f"no visible response in {name}")
                # Distinguish a click from a hover by checking a second output.
                secondary = {"starter": (355, 660, 630, 710),
                             "notes": (280, 184, 600, 236),
                             "workbench": (40, 242, 221, 296)}[app]
                area = tuple(round(v * previous.width / 980) for v in secondary)
                if not change.crop(area).getbbox():
                    raise RuntimeError(f"dependent output unchanged in {name}")
                if reference is not None and ImageChops.difference(reference, result).getbbox():
                    raise RuntimeError(f"click mismatch in {name}")
                reference = result
                print(name, change.getbbox(), flush=True)
                break
            else:
                raise RuntimeError(f"no edit phase for {name}")
            for line in p.stdout:
                if line.startswith("step 3 "):
                    rect = (c.c_long * 4)()
                    u = c.windll.user32
                    if not u.GetWindowRect(hwnd, rect):
                        raise RuntimeError("missing probe window")
                    width, height = rect[2]-rect[0], rect[3]-rect[1]
                    # SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE
                    if not u.SetWindowPos(hwnd, 0, 0, 0, width-90, height-60, 22):
                        raise RuntimeError("resize failed")
                if line.startswith("step 4 "):
                    _, current = client(p.pid)
                    current.save(out / f"{name}-resize.png")
                    if current.width >= previous.width or current.height >= previous.height:
                        raise RuntimeError("window did not shrink")
                    if resized is not None and (resized.size != current.size or
                            ImageChops.difference(resized, current).getbbox()):
                        raise RuntimeError(f"resize mismatch in {name}")
                    resized = current
                    break
            else:
                raise RuntimeError(f"no resize phase for {name}")
            log, _ = p.communicate(timeout=20)
            if p.returncode:
                raise RuntimeError(log[:600])


if __name__ == "__main__":
    exe = Path(sys.argv[1]).resolve(strict=True)
    out = Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=False)
    for name, point in [("starter", (24, 118)), ("notes", (60, 188)), ("workbench", (52, 223))]:
        check(exe, name, point, out)
