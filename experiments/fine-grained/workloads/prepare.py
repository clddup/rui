"""Create a private, disposable runtime for the scroll-boundary experiment."""
from pathlib import Path
import shutil

root = Path(__file__).resolve().parents[3]
out = root / "target" / "fine-app-runtime"
out.mkdir(parents=True, exist_ok=False)
manifest = (root / "Cargo.toml").read_text(encoding="utf8")
manifest = manifest.split("[profile.dev]")[0].splitlines()
(out / "Cargo.toml").write_text("\n".join(
    'members = ["crates/*"]' if line.startswith("members =") else line
    for line in manifest
), encoding="utf8")
for name in ["rui", "rui-kit", "rui-compiler", "rui-build", "rui-contract",
             "rui-sourcemap", "rui-style", "rui-syntax"]:
    shutil.copytree(root / "crates" / name, out / "crates" / name,
                    ignore=shutil.ignore_patterns("target", ".git"))

def replace(file, old, new):
    path = out / "crates/rui/src" / file
    body = path.read_text(encoding="utf8")
    assert body.count(old) == 1, old
    path.write_text(body.replace(old, new), encoding="utf8")

replace("lib.rs", "pub mod __private {",
        "pub mod __private {\n    pub use crate::task::Instance;")
# Give the outer flex box its original constraints. The inner GPUI view
# needs explicit size even if it is laid out as an independent root.
replace("retained.rs", "    element.w_full().h(px(height)).flex_shrink_0()", """
    if height < 0. {
        element.flex().flex_col().size_full().min_h_0()
    } else {
        element.w_full().h(px(height)).flex_shrink_0()
    }""")
replace("retained.rs", "        self.mount_boundary(height, component, props, PartialEq::eq, false)", """
        let child = self.mount_boundary(height, component, props, PartialEq::eq, false);
        if height == -1. {
            div().flex().flex_col().flex_1().min_h_0().child(child).into_any_element()
        } else if height == -2. {
            div().flex().flex_col().w(px(210.)).min_h_0().flex_shrink_0().child(child).into_any_element()
        } else {
            child
        }""")
# Unlike arbitrary with_context users, this specific GPUI spring requests
# another frame for its current view until settled. Keep all other guards.
replace("runtime.rs","    pub(crate) fn is_a11y_active(&self) -> bool {","""
    pub(crate) fn sample_spring<R>(&mut self, f: impl FnOnce(&mut Window,&mut App)->R)->R {
        f(self.window,self.cx)
    }
    pub(crate) fn is_a11y_active(&self) -> bool {""")
replace("primitives/surface.rs", "let n = scope.with_context(|w, cx| match p.channel {",
        "let n = scope.sample_spring(|w, cx| match p.channel {")
print(out)
