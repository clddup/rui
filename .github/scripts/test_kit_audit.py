"""Mutate an isolated copy: red tests for the source inventory gate."""
import contextlib
import io
import shutil
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import kit_audit as audit


class InventoryTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        root = Path(work.name)
        kit = root / "crates/rui-kit/src"
        shutil.copytree(audit.KIT, kit)
        self.root = root
        for name in ("crates/rui/src/icon.rs", "docs/core-capabilities.md", "docs/core-validation.md", "docs/kit.md",
                     "crates/cargo-rui/src/lsp/completion/kit.rs", "crates/rui-kit/build.rs"):
            dest = root / name
            dest.parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(audit.ROOT / name, dest)
        overrides = patch.multiple(audit, ROOT=root, KIT=kit)
        overrides.start()
        self.addCleanup(overrides.stop)
        self.assertFalse(self.errors())

    def errors(self):
        with contextlib.redirect_stdout(io.StringIO()):
            return audit.audit()

    def test_registry_and_unknown_native_origin(self):
        for entry in ("pub use data::grid as AnotherGrid;", "pub use templates::data::Tree;",
                      "#[doc(hidden)] pub use data::grid as HiddenGrid;",
                      "pub mod chart;", "#[doc(hidden)] pub mod chart {}"):
            with self.subTest(entry):
                self.reject(audit.KIT / "lib.rs", entry)
        for expression in ('compiler.register("widget", spec);',
                           'compiler\n    .utility("custom", "crate::widget")?;',
                           'let other = &mut compiler; other.register_all(specs)?;',
                           'let install = rui_build::Compiler::utility;',
                           'mod helpers;'):
            with self.subTest(expression):
                self.reject(audit.KIT.parent / "build.rs", expression)

    def test_indirect_api_and_legacy_paths(self):
        for expression in ("use rui::{native as platform};", "macro_rules! leak {()=>{gpui::div()}}",
                           "use ::rui::{native as platform};",
                           "use rui as r; use r::{native as platform};",
                           "use rui :: {__private as engine};",
                           "rui::Styles::default().native(|div| div);",
                           'let url = "https://example.test"; rui::native::callback(f);',
                           'include! { "helper.rs" }',
                           '#[path = "../other.rs"] mod other;',
                           "use crate::primitives::TableViewport as Legacy;"):
            with self.subTest(expression):
                self.reject(audit.KIT / "theme.rs", expression)

    def test_native_exceptions_do_not_extend_to_new_files_or_platform_exports(self):
        (audit.KIT / "data/grid/extra.rs").write_text("use rui::native::View;")
        self.assertTrue(self.errors())
        (audit.KIT / "data/grid/extra.rs").unlink()
        root = audit.KIT / "lib.rs"
        root.write_text(root.read_text().replace("#[cfg(any(windows, test))]\npub mod title_bar;",
                                                "pub mod title_bar;"))
        self.assertTrue(self.errors())

    def test_native_hosts_cannot_export_extra_bridges(self):
        data = audit.KIT / "data/mod.rs"
        theme = audit.KIT / "theme.rs"
        original = theme.read_text()
        theme.write_text(original + """
pub(crate) fn render_extra() -> crate::data::host::Div { crate::data::host::div() }
""")
        exported = data.read_text()
        data.write_text(exported + "\npub(crate) use rui::native::gpui as host;\n")
        self.assertIn("src/data/mod.rs: unreviewed native re-export or type alias", self.errors())
        data.write_text(exported)
        theme.write_text(original)
        self.reject(theme, "use crate::{data as host};")
        self.reject(theme, "use crate::data::ring;")
        self.reject(audit.KIT / "data/tree.rs", "use super::Scope as Host;")
        for leak in ("pub(super) use rui::native::{gpui as host};",
                     "use rui::native::gpui as platform; pub(crate) use platform as host;",
                     "pub use rui::native::*;",
                     "pub(crate) type Node = rui::native::gpui::Div;",
                     "pub(crate) fn node() -> Div { div() }",
                     "#[macro_export] macro_rules! node { () => { gpui::div() } }"):
            with self.subTest(leak):
                self.reject(audit.KIT / "data/grid.rs", leak)

    def test_lost_body_or_capability(self):
        self.reject(self.root / "docs/core-capabilities.md", "| D4 | duplicate |")
        spec = self.root / "docs/core-capabilities.md"
        original = spec.read_text()
        spec.write_text(original.replace("| Button | 模板 |", "| Button | Rust |"))
        self.assertTrue(self.errors())
        spec.write_text(original)
        (audit.KIT / "forms/Checkbox.rui").write_text("// fn Checkbox()")
        self.assertTrue(self.errors())
        (audit.KIT / "forms/Checkbox.rui").unlink()
        self.assertTrue(self.errors())

    def test_evidence_requires_a_passing_run_and_exact_inventory(self):
        row = "| A1 | slot | `lib::slot` |\n"
        ok = "test lib::slot ... ok\n"
        self.assertFalse(audit.evidence(row, {"A1"}, ok))
        for output in ("", "test lib::slot ... ignored", ok + "test result: FAILED."):
            self.assertTrue(audit.evidence(row, {"A1"}, output))
        self.assertTrue(audit.evidence(row * 2, {"A1"}, ok))
        self.assertTrue(audit.evidence(row, {"A1", "A2"}, ok))
        group = row.replace("`lib::slot`", "`lib::slot`、`lib::empty`")
        self.assertTrue(audit.evidence(group, {"A1"}, ok))
        self.assertFalse(audit.evidence(group, {"A1"}, ok + "test lib::empty ... ok\n"))
        self.assertTrue(audit.evidence(group.replace("`lib::empty`", "empty"), {"A1"}, ok))

    def test_wrong_render_origin_is_not_a_template(self):
        directory = self.root / "doc"
        for name in ("icon", "Button"):
            (directory / name).mkdir(parents=True)
        (directory / "index.html").write_text(
            '<dt id="reexport.Icon"><a href="icon/index.html">icon</a></dt><a href="Button/index.html">Button</a>')
        (directory / "icon/fn.render.html").write_text('href="../../src/rui_kit/icon.rs.html#1"')
        button = directory / "Button/fn.render.html"
        button.write_text('href="../../src/rui_kit/build/out/rui/actions/Button.rs.html#1"')
        self.assertFalse(audit.compiled_entries(directory, {"Icon", "Button"}))
        index = directory / "index.html"
        original = index.read_text()
        index.write_text(original + '<dt id="reexport.SecondButton"><a href="Button/index.html">Button</a></dt>')
        self.assertTrue(audit.compiled_entries(directory, {"Icon", "Button"}))
        index.write_text(original)
        button.write_text('href="../../src/rui_kit/actions/button.rs.html#1"')
        self.assertTrue(audit.compiled_entries(directory, {"Icon", "Button"}))

    def reject(self, path, addition):
        original = path.read_text()
        try:
            path.write_text(original + "\n" + addition + "\n")
            self.assertTrue(self.errors())
        finally:
            path.write_text(original)


if __name__ == "__main__":
    unittest.main()
