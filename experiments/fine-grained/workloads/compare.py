"""Paired release trials. Optional Windows client-pixel comparison uses Pillow."""
import csv
import os
import subprocess
import sys
from pathlib import Path


def client(pid):
    import ctypes as c
    from PIL import Image

    u = c.windll.user32
    u.SetThreadDpiAwarenessContext(c.c_void_p(-4))
    windows = []

    @c.WINFUNCTYPE(c.c_int, c.c_void_p, c.c_void_p)
    def collect(hwnd, _):
        owner = c.c_uint()
        u.GetWindowThreadProcessId(hwnd, c.byref(owner))
        if owner.value == pid and u.IsWindowVisible(hwnd) and u.GetWindowTextLengthW(hwnd):
            windows.append(hwnd)
        return 1

    u.EnumWindows(collect, 0)
    hwnd, = windows
    g = c.windll.gdi32
    u.GetDC.restype = g.CreateCompatibleDC.restype = c.c_void_p
    g.CreateCompatibleBitmap.restype = g.SelectObject.restype = c.c_void_p
    hwnd = c.c_void_p(hwnd)
    rect = (c.c_long * 4)()
    u.GetClientRect(hwnd, rect)
    w, h = rect[2:]
    dc = c.c_void_p(u.GetDC(hwnd))
    mem = c.c_void_p(g.CreateCompatibleDC(dc))
    bitmap = c.c_void_p(g.CreateCompatibleBitmap(dc, w, h))
    old = c.c_void_p(g.SelectObject(mem, bitmap))
    try:
        if not u.PrintWindow(hwnd, mem, 3):
            raise RuntimeError("PrintWindow failed")
        data = c.create_string_buffer(w*h*4)
        if g.GetBitmapBits(bitmap, len(data), data) != len(data):
            raise RuntimeError("readback failed")
        img = Image.frombytes("RGB", (w,h), data.raw, "raw", "BGRX")
    finally:
        g.SelectObject(mem, old)
        g.DeleteObject(bitmap)
        g.DeleteDC(mem)
        u.ReleaseDC(hwnd, dc)
    if max(b-a for a, b in img.getextrema()) < 40:
        raise RuntimeError("blank window")
    return hwnd, img


def capture(pid, step, out):
    from PIL import Image, ImageChops
    _, img = client(pid)
    path = out / f"{step}.png"
    if path.exists():
        with Image.open(path) as original:
            if original.size != img.size:
                raise RuntimeError("geometry changed")
            diff = ImageChops.difference(original, img)
        changed = diff.getbbox()
        if changed:
            img.save(out / f"{step}-other.png")
            diff.save(out / f"{step}-diff.png")
        print("pixels",step,changed,flush=True)
        return changed is None
    img.save(path)
    return True


def trial(exe, out, run, app, mode, pixels):
    env = os.environ.copy()
    env.pop("RUI_PROBE_CAPTURE", None)
    if pixels:
        env["RUI_PROBE_CAPTURE"] = "1"
    name = f"{app}_{mode}"
    log = out / f"{run:02}-{name}.txt"
    same = True
    if pixels:
        with subprocess.Popen([exe, name],stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              text=True, encoding="utf8",env=env) as p:
            lines = []
            for line in p.stdout:
                lines.append(line)
                if line.startswith(("edited ", "step ")):
                    phase = "edit" if line.startswith("edited ") else line.split()[1]
                    same &= capture(p.pid,f"{app}-{phase}",out)
            log.write_text("".join(lines),encoding="utf8")
            if p.wait(timeout=15):
                raise RuntimeError(log)
    else:
        for attempt in range(3):
            proc = subprocess.run([exe,name], capture_output=True, timeout=35,
                                  text=True, encoding="utf8", env=env)
            log.write_text(proc.stdout+proc.stderr, encoding="utf8")
            if not proc.returncode:
                break
            if ("assertion failed: visible(cx)" not in proc.stderr or
                    "changed.len()" in proc.stderr or attempt == 2):
                proc.check_returncode()
            log.rename(log.with_suffix(f".hidden-{attempt}.txt"))
            print("discarded visibility change", run, name, flush=True)
    lines = log.read_text(encoding="utf8").splitlines()
    summary, = [line for line in lines if line.startswith("summary ")]
    fields = dict(x.split("=") for x in summary.split()[1:])
    trace = [line.split(" visits=")[0] for line in lines
             if line.startswith(("step ","edited ","setup ","changed "))]
    if fields["mode"] != name or len(trace) != (15 if app=="notes" else 11):
        raise RuntimeError(log)
    if app == "notes" and [line.split("|")[1] for line in trace[-5:-1]] != ["0","1","0","96"]:
        raise RuntimeError("Search did not track body edits")
    print(run,summary,flush=True)
    return trace, fields, same


def main(exe,out,pixels):
    out.mkdir(parents=True, exist_ok=False)
    same=True
    with (out/"summary.csv").open("w",newline="",encoding="utf8") as f:
        writer=None
        for run in range(1,2 if pixels else 5):
            for app in ["starter","notes","workbench"]:
                reference=None
                for mode in (["plain","split"] if run%2 else ["split","plain"]):
                    trace, row, ok=trial(exe,out,run,app,mode,pixels)
                    same &= ok
                    if reference is not None and trace != reference:
                        raise RuntimeError(f"state mismatch for {app} round {run}")
                    reference=trace
                    if writer is None:
                        writer=csv.DictWriter(f,fieldnames=["run",*row])
                        writer.writeheader()
                    writer.writerow(dict(run=run,**row))
                    f.flush()
    if not same:
        raise RuntimeError("pixel mismatch: inspect diff PNGs")


if __name__=="__main__":
    main(Path(sys.argv[1]).resolve(strict=True),Path(sys.argv[2]),"--pixels" in sys.argv)
