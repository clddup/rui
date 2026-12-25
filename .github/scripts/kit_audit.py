"""Check Kit's public inventory and detect native escape hatches. Not a behavior test."""
import argparse
from pathlib import Path
import re
from collections import Counter

ROOT = Path(__file__).resolve().parents[2]
KIT = ROOT / "crates/rui-kit/src"
NATIVE = {"Icon", "VirtualList", "DataGrid"}
TYPES = set("Row Rows TreeNode TreeNodes Date ButtonVariant Choice ContrastIssue ControlMetrics ControlSize ButtonSize Theme Variant TitleBar".split())
BRIDGES = r"\b(?:TreeViewport|TableViewport|RangeTrack|ChoicePopup|EditorAction|ModalHeading)\b"
COMPAT_EXPORT = r"pub use crate::templates::compat::\{TableViewport,\s*TreeViewport\};"
# Reserve these identifiers in non-native modules. Checking only the apparent
# root path misses grouped imports through aliases and Styles::native calls.
RAW = r"\b(?:gpui|gpui_base|native|__private)\b"
# A native host may import GPUI privately, not give ordinary components new
# access to it. Review new outward-facing functions, macros and aliases even
# in a previously approved file. Keep duplicates (e.g. Row::new and Rows::new).
NATIVE_FILES = {
    "src/icon.rs": "inherited render",
    "src/title_bar.rs": "render",
    "src/title_bar/tests.rs": "",
    "src/data/mod.rs": "new new get row_at replace sorted_by sorted_by_source_index render ring inert",
    "src/data/columns.rs": "new measure fits_minima cell head",
    "src/data/projected.rs": "new immutable render",
    "src/data/grid.rs": "new render",
    "src/data/grid/editor.rs": "begin valid editor",
    "src/data/grid/heights.rs": "new resolve page reveal body",
    "src/data/grid/resize.rs": "resolve measure handle",
    "src/data/viewport.rs": "body_height fixed_rows table_root render line",
    "src/data/viewport/tests.rs": "",
    "src/data/rows_tests.rs": "",
    "src/data/tree_tests.rs": "",
}
BUILDER = "pub use rui::native::builder_props as Props"
NATIVE_EXPORTS = {
    "src/icon.rs": ("pub use __rui_kit_svg as builtin_svg", "pub type Props = rui::Icon::Props",
                    "pub use crate::__rui_kit_icon_props as Props"),
    "src/title_bar.rs": (BUILDER,),
    "src/data/grid.rs": ("pub use heights::RowHeights", BUILDER),
    "src/data/mod.rs": ("pub use virtual_list as VirtualList", "pub use super::projected as Projected", BUILDER),
}
PUBLIC = r"\bpub\b\s*(?:\([^)]*\)\s*)?"
# Match strings before looking for line comments: a URL in a literal must not
# hide code later on the same line. This is lexical screening, not macro expansion.
NON_CODE = re.compile(
    r'''//[^\n]*|/\*.*?\*/|r(#*)".*?"\1|'(?:\\.|[^'\\\n])'|"(?:\\.|[^"\\])*"''', re.S
)


def imports(text, prefix=""):
    """Expand nested Rust use trees, keeping both aliases and source paths."""
    depth = start = 0
    for i, ch in enumerate(text + ","):
        if ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
        elif ch == "," and depth == 0:
            item = text[start:i].strip()
            start = i + 1
            if "{" in item:
                head, body = item.split("{", 1)
                yield from imports(body[:-1], prefix + head.strip())
            elif item:
                path, _, alias = item.partition(" as ")
                yield alias or path.split("::")[-1], prefix + path
    if depth:
        raise ValueError("unbalanced use tree")


def native_boundary(rel, body):
    issues = []
    # Match the complete declaration, not only a path's first segment:
    # pub(crate) use alias as host; can refer to a private native import.
    exports = re.findall(PUBLIC + r"(?:use|type|extern\s+crate)\b[^;]*", body)
    if Counter(" ".join(e.split()) for e in exports) != Counter(NATIVE_EXPORTS.get(rel, ())):
        issues.append(f"{rel}: unreviewed native re-export or type alias")
    functions = re.findall(PUBLIC + r"(?:(?:async|unsafe|const|extern)\s+)*fn\s+(\w+)", body)
    if Counter(functions) != Counter(NATIVE_FILES[rel].split()):
        issues.append(f"{rel}: native function inventory changed")
    macros = re.findall(r"\bmacro_rules\s*!\s*(\w+)", body)
    approved = ["catalog", "__rui_kit_svg", "__rui_kit_icon_props", "glyphs"] if rel == "src/icon.rs" else []
    if Counter(macros) != Counter(approved):
        issues.append(f"{rel}: native macro inventory changed")
    return issues


def compiled_entries(directory, expected):
    """Cross-check the resolved exports, not a second scan of the Rust use statements."""
    issues = []
    index = (directory / "index.html").read_text()
    modules = set(re.findall(r'href="(\w+)/index.html"', index))
    # rustdoc renders a public module alias as a re-export, not a new module.
    if 'id="reexport.Icon"' not in index or "icon" not in modules:
        issues.append("missing compiled icon alias")
    aliases = set(re.findall(r'id="reexport\.(\w+)"', index)) - TYPES - {"Icon"}
    if aliases:
        issues.append(f"unexpected compiled re-exports: {sorted(aliases)}")
    public = (modules - {"primitives", "icon", "title_bar", "TitleBar"}) | {"Icon"}
    if public != expected:
        issues.append(f"rustdoc inventory mismatch: {sorted(public ^ expected)}")
    for name in sorted(expected):
        module = "icon" if name == "Icon" else name
        render = directory / module / "fn.render.html"
        origin = re.findall(r'href="[^"]*src/rui_kit/([^"]+\.rs)\.html#', render.read_text()) if render.is_file() else []
        source = {"Icon": "icon.rs", "VirtualList": "data/mod.rs", "DataGrid": "data/grid.rs"}.get(name)
        if len(origin) != 1 or not (origin[0] == source if source else
                                   re.search(rf"/out/rui/\w+/{name}\.rs$", origin[0])):
            issues.append(f"{name}: unexpected compiled render source {origin}")
    return issues


def evidence(document, required, output):
    rows = re.findall(r"^\| ([A-Za-z]\w*) \| .+ \| ([^|\n]+) \|$", document, re.M | re.ASCII)
    issues = []
    if Counter(name for name, _ in rows) != Counter(required):
        issues.append("incomplete, unknown or duplicate evidence rows")
    if output is not None:
        passed = set(re.findall(r"^test ([\w:]+) \.\.\. ok$", output, re.M))
        if re.search(r"^test result: FAILED|^error:|^test .* \.\.\. FAILED$", output, re.M):
            issues.append("test run contains failures")
    for name, cell in rows:
        for entry in re.split(r"\s*(?:[,、，]|<br\s*/?>)\s*", cell):
            match = re.fullmatch(r"`([\w:]+)`", entry)
            if not match:
                issues.append(f"{name}: invalid evidence {entry!r}")
            elif output is not None and (test := match[1]) not in passed:
                issues.append(f"{name}: no passing test {test}")
    return issues


def audit(results=None, rustdoc=None):
    issues = []
    spec = (ROOT / "docs/core-capabilities.md").read_text()
    rows = re.findall(r"^\| (\w+) \| (Rust|模板|原生保留) \|", spec, re.M)
    expected = {name for name, _ in rows}
    if (len(expected) != 39 or {n for n, k in rows if k == "原生保留"} != NATIVE
            or Counter(k for _, k in rows) != {"Rust": 20, "模板": 16, "原生保留": 3}):
        issues.append("expected 20 Rust, 16 templates and exactly Icon, VirtualList, DataGrid native")
    ids = re.findall(r"^\| ([A-E]\d+) \|", spec, re.M)
    document = (ROOT / "docs/core-validation.md").read_text()
    issues.extend(evidence(document, expected.union(ids), results))
    if rustdoc:
        issues.extend(compiled_entries(rustdoc, expected))
    if Counter(ids) != Counter(f"{a}{i+1}" for a, count in zip("ABCDE", (5,5,7,5,2)) for i in range(count)):
        issues.append("capability IDs incomplete or duplicated")
    catalog = (ROOT / "crates/cargo-rui/src/lsp/completion/kit.rs").read_text().split("catalog! {",1)[1].split("}",1)[0]
    paths = re.findall(r'(\w+) => "([^"]+)"', catalog)
    public = NON_CODE.sub(" ", (KIT / "lib.rs").read_text())
    public, compat = re.subn(COMPAT_EXPORT, "", public)
    if compat != 1:
        issues.append("expected one compatibility re-export")
    exports = [(n,p) for stmt in re.findall(r"\bpub\s+use\s+([^;]+);", public)
               for n,p in imports(stmt) if n not in TYPES]
    docs = re.findall(r"^\| [^|]+ \| \[(\w+)\]\(",(ROOT/"docs/kit.md").read_text(),re.M)
    for source, names in [("LSP",[n for n,_ in paths]),("Kit",[n for n,_ in exports]),
                          ("docs",[n for n in docs if n != "TitleBar"])]:
        counts = Counter(names)
        if counts != Counter(expected):
            issues.append(f"{source}: missing {sorted(expected-set(names))}, unexpected or repeated {sorted((counts-Counter(expected)).elements())}")
    template = 0
    native_paths = {
        "Icon": ("icon", "../../rui/src/icon.rs"),
        "VirtualList": ("data::VirtualList", "data/mod.rs"),
        "DataGrid": ("data::grid", "data/grid.rs"),
    }
    for name, path in paths:
        location = dict(exports).get(name, "").removeprefix("templates::").replace("::", "/") + ".rui"
        if name in NATIVE:
            location = {"Icon": "icon.rs", "DataGrid": "data/grid.rs", "VirtualList": "data/mod.rs"}[name]
        if f"| {name} | `{location}` |" not in document:
            issues.append(f"{name}: evidence points at the wrong entry")
        if not (KIT/path).is_file():
            issues.append(f"{name}: missing {path}")
        if name in NATIVE:
            if (dict(exports).get(name), path) != native_paths[name]:
                issues.append(f"{name}: native origin changed")
            continue
        module = dict(exports).get(name, "")
        if not module.startswith("templates::"):
            issues.append(f"{name}: Rust entry {module}")
            continue
        actual = KIT / (module.removeprefix("templates::").replace("::","/")+".rui")
        body = NON_CODE.sub(" ", actual.read_text()) if actual.is_file() else ""
        if not re.search(rf"\bfn {name}\(", body):
            issues.append(f"{name}: missing template body for {module}")
        elif KIT/path != actual and not (name == "Drawer" and path == "overlay/Dialog.rui"
                                         and "pub type Props = crate::Dialog::Props;" in body):
            issues.append(f"{name}: LSP path disagrees with {module}")
        else:
            template += 1
    print(f"capabilities={len(ids)} inventory={len(rows)} templates={template}/36 native={sorted(NATIVE)}")
    if not re.search(r"#\[cfg\(test\)\]\s*#\[path\s*=\s*\"tree_tests.rs\"\]\s*mod tests;", (KIT/"data/tree.rs").read_text()):
        issues.append("tree_tests must remain test-only")
    if "pub use super::projected as Projected;" not in (KIT/"data/mod.rs").read_text():
        issues.append("missing VirtualList::Projected")
    if sorted(re.findall(r"\bpub\s+mod\s+(\w+)", public)) != ["icon", "primitives", "title_bar"]:
        issues.append("unexpected public module")
    if not (re.search(r"#\[cfg\(windows\)\]\s*pub use title_bar as TitleBar;", public)
            and re.search(r"#\[cfg\(any\(windows,\s*test\)\)\]\s*pub mod title_bar;", public)):
        issues.append("TitleBar must be Windows-only")
    for path in sorted([*KIT.rglob("*.rui"), *KIT.rglob("*.rs"), KIT.parent/"build.rs"]):
        rel = path.relative_to(KIT.parent).as_posix()
        body = path.read_text()
        if rel == "src/data/tree.rs":
            body = body.replace('#[path = "tree_tests.rs"]', "", 1)
        if rel == "src/icon.rs":
            body = body.replace('include!("lucide.rs")', "", 1)
            body = body.replace('include_str!("../LICENSE-Lucide")', "", 1)
        body = NON_CODE.sub(" ", body)
        if rel == "src/lib.rs":
            body = re.sub(COMPAT_EXPORT, "", body)
        if rel in ("src/compat/TableViewport.rui","src/compat/TreeViewport.rui"):
            body = body.replace(f"fn {path.stem}(", "fn compat(", 1)
            target = "DataGrid" if path.stem == "TableViewport" else "TreeBody"
            if not re.search(rf"<{target}\s",body):
                issues.append(f"{rel}: not forwarding")
        if re.search(BRIDGES,body):
            issues.append(f"{rel}: obsolete bridge")
        if rel == "build.rs" and re.search(
            r"\b(?:register|register_all|utility|mod)\b|\bcompiler\s*\.\s*(?!appearance\b)\w+\s*\(", body
        ):
            issues.append("unexpected compiler registration")
        if re.search(r"\b(?:include|include_bytes|include_str)\s*!|#\s*\[[^\]]*\bpath\s*=", body):
            issues.append(f"{rel}: unreviewed include or module path")
        if rel in NATIVE_FILES:
            issues.extend(native_boundary(rel, body))
        else:
            hits = sorted(set(re.findall(RAW, body)))
            # Go through the public host APIs, never through their helpers.
            # The pure tree model and generated template namespace are not hosts.
            if rel != "src/lib.rs":
                clean = re.sub(r"\btemplates\s*::\s*data\b|\bdata\s*::\s*tree\b", "", body)
                if re.search(r"\b(?:data|icon|title_bar)\s*::|\buse\b[^;]*\b(?:data|icon|title_bar)\b"
                             r"|\b(?:TitleBar|Glyph)\b", clean):
                    hits.append("private native host path")
                if rel.startswith(("src/data/", "src/icon/", "src/title_bar/")) and path.suffix == ".rs":
                    if re.search(r"\bsuper\b", body):
                        hits.append("private native parent")
            if hits:
                issues.append(f"{rel}: {', '.join(hits)}")
    return issues


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--results", type=Path, help="combined cargo test output (default test formatter)")
    parser.add_argument("--rustdoc", type=Path, help="fresh cargo doc output directory for rui_kit")
    args = parser.parse_args()
    errors = audit(args.results.read_text() if args.results else None, args.rustdoc)
    for error in errors:
        print("-", error)
    print("BLOCKED" if errors else f"Inventory OK; test results checked={bool(args.results)}, compiled exports checked={bool(args.rustdoc)}")
    raise SystemExit(bool(errors))
