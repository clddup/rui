"""Link the isolated Mac probe. Never edit Cargo cache, original manifests, or SDK sources."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import tomllib

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]


def insert(text, anchor, replacement):
    if text.count(anchor) != 1:
        raise ValueError(f"upstream changed: {anchor}")
    return text.replace(anchor, replacement)


def prepare(out):
    if any(out.is_relative_to(ROOT / name) for name in ("crates", "tests", "examples", "xtask")):
        raise ValueError("use a fresh directory outside the copied source trees")
    out.mkdir(parents=True, exist_ok=False)
    meta = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--format-version=1", "--locked", "--offline",
         "--filter-platform=aarch64-apple-darwin"], cwd=ROOT))
    apple, = (Path(p["manifest_path"]).parent for p in meta["packages"]
              if p["name"] == "gpui_platform_apple" and p["version"] == "0.3.0")
    work = out / "work"
    work.mkdir()
    for name in ("crates", "examples", "tests", "xtask"):
        shutil.copytree(ROOT / name, work / name, symlinks=True,
                        ignore=shutil.ignore_patterns("target", ".DS_Store", ".git"))
        if any(p.is_symlink() for p in (work / name).rglob("*")):
            raise ValueError("unexpected source symlink")
    for name in ("Cargo.toml", "Cargo.lock", "rust-toolchain.toml"):
        shutil.copyfile(ROOT / name, work / name)
    shutil.copytree(apple, out / "apple")
    gpui, = (Path(p["manifest_path"]).parent for p in meta["packages"]
             if p["name"] == "gpui" and p["version"] == "0.3.0")
    shutil.copytree(gpui, out / "gpui")
    renderer = out / "apple/src/metal_renderer.rs"
    hook = """        unsafe extern "C" { fn r6_drawable(d: *const core::ffi::c_void); }
        // Borrowed until addPresentedHandler returns; Metal owns the copied block.
        unsafe { r6_drawable(&*drawable as *const _ as *const core::ffi::c_void); }
"""
    key = "        if self.presents_with_transaction {"
    code = insert(renderer.read_text(), key, hook + key)
    key = "    pub fn draw(&mut self, scene: &Scene) {"
    renderer.write_text(insert(code, key, key + """
        unsafe extern "C" { fn r6_prepare(); }
        unsafe { r6_prepare(); }
"""))
    return work


def build(out):
    work = prepare(out)
    path = work / "tests/consumer/examples/epochs.rs"
    views, rest = path.read_text().split("struct Host(AnyView);")
    views = insert(views, '    __private::take_boundary_paints,', '')
    views = insert(views, '#[path = "support/metrics.rs"]\nmod metrics;', '')
    # Only tag the painted scene; a render that never reached paint is not a frame.
    anchor = "        .child(child)\n        .into_any_element()"
    views = insert(views, anchor, """        .child(gpui::canvas(|_,_,_| (), move |_,_,_,_| {
            COUNTS.with(|stats| assert_eq!(stats.dark.get(), (n / 25) % 2 != 0));
            unsafe { r6_render(n as u32); }
        }).absolute().size_full())
""" + anchor)
    for start in ("let stats = input.stats.clone();", "let (n, dark, _) = self.0.get();"):
        views = insert(views, start, "unsafe { r6_build_started(); } " + start)
    for stats in ("&self.1", "&input.stats"):
        call = f"screen(n, {stats}, child)"
        views = insert(views, call, "assert_eq!(dark, (n / 25) % 2 != 0); let node = " + call +
                       "; unsafe { r6_built(n as u32); } node")
    main = rest[rest.index("fn main()"):rest.index("fn run(")]
    main = insert(main, 'Some("both") => Mode::Both,',
                  'Some("both" | "direct") => Mode::Both,')
    main = insert(main, "fn main() {", """fn main() {
        if unsafe { r6_desktop() } == 0 {
            eprintln!("invalid=locked-or-no-console");
            std::process::exit(2);
        }""")
    path = path.with_name("r6_input.rs")
    path.write_text(views + main + (HERE / "probe.rs").read_text())
    link(out, "probe", ["-p", "rui-consumer-tests", "--features",
         "binding-probe,profile-updates", "--example", "r6_input"], "r6_input", "r6-input")


def link(out, probe, flags, name, output, *, instrument_window=False):
    work = out / "work"
    obj = out / f"{probe}.o"
    subprocess.run(["clang", "-fobjc-arc", "-fblocks", "-Wall", "-Wextra", "-Werror",
                    "-c", HERE / f"{probe}.m", "-o", obj], check=True)
    # cargo rustc publishes an un-hashed top-level executable, even for our
    # throwaway workspaces. Never replace a developer's normal release apps.
    target = ROOT / "target/presentation"
    before = tomllib.loads((ROOT / "Cargo.lock").read_text())
    patched = {"gpui_platform_apple": "apple"}
    if instrument_window:
        patched["gpui"] = "gpui"
    config = []
    for crate, dirname in patched.items():
        config.extend(["--config", f"patch.crates-io.{crate}.path=" + json.dumps(str(out / dirname))])
        package, = (p for p in before["package"] if p["name"] == crate)
        del package["source"], package["checksum"]
    result = subprocess.check_output(["cargo", "rustc", "--offline", "--release",
                    "--message-format=json-render-diagnostics", "--target-dir", target,
                    *config, *flags, "--", "-C", f"link-arg={obj}"], cwd=work)
    if before != tomllib.loads((work / "Cargo.lock").read_text()):
        raise ValueError("unexpected dependency changes")
    exe, = (msg["executable"] for msg in map(json.loads, result.splitlines())
            if msg["reason"] == "compiler-artifact" and msg["target"]["name"] == name
            and msg["executable"])
    shutil.copy2(exe, out / output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("out", type=Path)
    build(parser.parse_args().out.resolve())
