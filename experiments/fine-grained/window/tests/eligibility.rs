#[path = "../lowering.rs"]
mod lowering;

use lowering::{height, project};
use rui_compiler::Compiler;

const PAGE: &str = include_str!("../src/Dashboard.rui");
const ROWS: &str = include_str!("../src/Rows.rui");

#[test]
fn accepts_reviewed_geometry_only() {
    let c = Compiler::default();
    assert_eq!(height(&c.analyze(ROWS).unwrap()), Some(352));
    for css in [
        "w-full h-full shrink-0",
        "w-full h-[352px]",
        "w-full h-[352px] shrink-0 p-2",
    ] {
        let src = ROWS.replace("w-full h-[352px] shrink-0", css);
        assert_eq!(height(&c.analyze(&src).unwrap()), None);
    }
}

#[test]
fn opaque_sibling_cannot_be_skipped() {
    let c = Compiler::default();
    let src = PAGE.replace("version={state.version}", "version={external(&state)}");
    let mut trial = c.analyze(&src).unwrap();
    assert!(project(&mut trial).is_none());
    // Partial IR is disposable. A normal compile starts from the original source.
    c.compile(&src).unwrap();
}

#[test]
fn require_known_captures_and_scalar_inputs() {
    let c = Compiler::default();
    let mut accepted = c.analyze(PAGE).unwrap();
    project(&mut accepted).unwrap();
    assert!(accepted.project.is_some());
    c.generate(&accepted).unwrap();
    for (before, after) in [
        ("state.target", "state.target + 1"),
        ("state.b } else", "read_price() } else"),
        ("return (", "let cached = state.tick; return ("),
    ] {
        let src = PAGE.replace(before, after);
        assert_ne!(src, PAGE);
        assert!(project(&mut c.analyze(&src).unwrap()).is_none());
    }
}
