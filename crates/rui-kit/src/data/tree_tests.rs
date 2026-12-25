use super::*;
use crate::data::projected::BUILDS;

#[test]
fn retained_rows_follow_selection_theme_and_latest_parent_handler() {
    use crate::Theme;
    use gpui::{TestAppContext, point, size};
    use rui::Callback;
    use rui::native::{
        Root, Scope, View,
        gpui::{px, rgb},
        init,
    };
    use std::cell::Cell;

    #[derive(Clone)]
    struct Model {
        tree: TreeNodes,
        revision: Rc<Cell<usize>>,
        event: Rc<Cell<usize>>,
        selected: Rc<Cell<bool>>,
        disabled: Rc<Cell<bool>>,
        colors: Rc<Cell<Theme>>,
    }
    fn view(scope: &mut Scope<'_>, model: Model) -> View {
        let revision = model.revision.get();
        rui::provide(model.colors.get(), || {
            crate::Tree::render(
                scope,
                crate::Tree::Props {
                    disabled: model.disabled.get(),
                    items: model.tree,
                    value: if model.selected.get() {
                        "b".into()
                    } else {
                        String::new()
                    },
                    label: "Outline".into(),
                    height: 112.,
                    on_change: Callback::new(move |_| model.event.set(revision)),
                },
            )
        })
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let model = Model {
        tree: TreeNodes::new([TreeNode::new("a", "Folder").children([TreeNode::new("b", "B")])]),
        revision: Rc::default(),
        event: Rc::default(),
        selected: Rc::default(),
        disabled: Rc::default(),
        colors: Rc::new(Cell::new(Theme::light())),
    };
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(view, model.clone(), w, cx));
    cx.simulate_resize(size(px(320.), px(200.)));
    cx.run_until_parked();
    let refresh = |cx: &mut gpui::VisualTestContext| {
        BUILDS.set(0);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        BUILDS.get()
    };
    refresh(cx);
    for revision in 1..=10 {
        model.revision.set(revision);
        assert_eq!(refresh(cx), 0);
    }
    cx.simulate_click(point(px(45.), px(14.)), Default::default());
    cx.run_until_parked();
    assert_eq!(model.event.get(), 10);
    cx.simulate_click(point(px(12.), px(14.)), Default::default());
    cx.run_until_parked();
    model.selected.set(true);
    assert_eq!(refresh(cx), 1);
    model.colors.update(|mut c| {
        c.accent = 0x123456;
        c
    });
    assert_eq!(refresh(cx), 1);
    cx.update(|w, _| {
        assert!(
            w.painted_quads()
                .iter()
                .any(|q| q.background == rgb(0x123456).into())
        )
    });
    refresh(cx);
    assert_eq!(refresh(cx), 0);
    model.disabled.set(true);
    assert_eq!(refresh(cx), 1);
    refresh(cx);
    assert_eq!(refresh(cx), 0);
    model.revision.set(11);
    cx.simulate_click(point(px(45.), px(14.)), Default::default());
    cx.run_until_parked();
    assert_eq!(model.event.get(), 10);
    model.disabled.set(false);
    assert_eq!(refresh(cx), 1);
    cx.simulate_click(point(px(45.), px(14.)), Default::default());
    cx.run_until_parked();
    assert_eq!(model.event.get(), 11);
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    assert_eq!(refresh(cx), 1);
}

#[test]
fn identity_is_per_snapshot_or_diagnostic() {
    let new = || TreeNodes::new([TreeNode::new("a", "A")]);
    let tree = new();
    assert!(tree == tree.clone());
    assert!(tree != new());
    let invalid = |id: &str| TreeNodes::new([TreeNode::new(id, "A"), TreeNode::new(id, "B")]);
    assert!(invalid("a") == invalid("a"));
    assert!(invalid("a") != invalid("b"));
    assert!(invalid("a") != tree);
}

#[test]
fn index_tracks_snapshot_and_disclosure_not_selection() {
    let branch = || TreeNode::new("a", "A").children([TreeNode::new("b", "B")]);
    let first = TreeNodes::new([branch()]).0.unwrap();
    let mut state = State::default();
    let closed = state.visible(&first);
    assert_eq!(cursor_for(&first, &closed, 1), Some(0));
    assert!(Rc::ptr_eq(&closed, &state.visible(&first.clone())));
    state.toggle(&"a".into());
    let open = state.visible(&first);
    assert_eq!(cursor_for(&first, &open, 1), Some(1));
    assert_eq!(closed.as_slice(), &[0]);
    let reordered = TreeNodes::new([TreeNode::new("c", "C"), branch()])
        .0
        .unwrap();
    assert_eq!(state.visible(&reordered).as_slice(), &[0, 1, 2]);
    state.toggle(&"a".into());
    assert_eq!(state.visible(&reordered).as_slice(), &[0, 1]);
    let weak = Rc::downgrade(&reordered);
    drop(reordered);
    assert!(weak.upgrade().is_none());
}

#[test]
fn cursor_matches_enabled_ancestor_scan_across_disclosure_states() {
    let data = TreeNodes::new([
        TreeNode::new("a", "A").children([
            TreeNode::new("b", "B").children([TreeNode::new("c", "C")]),
            TreeNode::new("d", "D")
                .disabled(true)
                .children([TreeNode::new("e", "E")]),
            TreeNode::new("f", "F"),
        ]),
        TreeNode::new("g", "G").disabled(true),
    ])
    .0
    .unwrap();
    let mut state = State::default();
    for toggle in ["a", "b", "a", "b"] {
        state.toggle(&toggle.into());
        let visible = state.visible(&data);
        for selected in 0..data.entries.len() {
            let expected = visible.iter().rposition(|&i| {
                let entry = &data.entries[i];
                !entry.disabled && (i..entry.end).contains(&selected)
            });
            assert_eq!(cursor_for(&data, &visible, selected), expected);
        }
    }
}
