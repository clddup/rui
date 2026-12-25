use gpui::{TestAppContext, VisualTestContext, div, point, prelude::*, px};
use rui::{
    Callback,
    native::{Root, Scope, View, init},
};
use rui_kit::{Tree, TreeNode, TreeNodes};
use std::{cell::RefCell, rc::Rc};

struct Example {
    items: TreeNodes,
    value: String,
    accept: bool,
    disabled: bool,
    requests: Vec<String>,
}
type Model = Rc<RefCell<Example>>;
fn tree(scope: &mut Scope<'_>, model: Model) -> View {
    let data = model.borrow();
    let requests = model.clone();
    let child = scope.child(
        0,
        Tree::render,
        Tree::Props::builder()
            .label("Workspace".into())
            .items(data.items.clone())
            .value(data.value.clone())
            .disabled(data.disabled)
            .height(168.)
            .on_change(Callback::new(move |id: String| {
                let mut data = requests.borrow_mut();
                if data.accept {
                    data.value = id.clone();
                }
                data.requests.push(id);
            }))
            .finish_props(),
    );
    div()
        .id("parent")
        .on_click(|_, _, _| panic!("click reached parent"))
        .child(child)
        .into_any_element()
}
fn files(reverse: bool) -> TreeNodes {
    let mut items = [
        TreeNode::new("src", "Source").children([
            TreeNode::new("build", "Generated").disabled(true),
            TreeNode::new("lib", "Library").children([TreeNode::new("file", "Module")]),
        ]),
        TreeNode::new("tests", "Tests"),
    ];
    if reverse {
        items.reverse();
    }
    TreeNodes::new(items)
}
fn mount(app: &mut TestAppContext, items: TreeNodes) -> (Model, &mut VisualTestContext) {
    app.update(init);
    let model = Rc::new(RefCell::new(Example {
        items,
        value: "src".into(),
        accept: true,
        disabled: false,
        requests: Vec::new(),
    }));
    let copy = model.clone();
    let (_, cx) = app.add_window_view(move |w, cx| Root::mount_with(tree, copy, w, cx));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    (model, cx)
}
// This native fixture stores parent props outside Rui. Unlike a generated
// component event, an accepted RefCell write does not invalidate the root.
fn key(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    snapshot(cx);
}
fn snapshot(cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
        w.debug_a11y_tree_json().unwrap()
    })
}
#[test]
fn disabling_a_tree_keeps_open_branches_and_suppresses_activation() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, files(false));
    key(cx, "right");
    model.borrow_mut().disabled = true;
    let disabled = snapshot(cx);
    assert!(disabled.contains("Library"));
    assert!(!disabled.contains("\"Focus\""));
    for key_name in ["left", "down", "enter"] {
        key(cx, key_name);
    }
    for (x, y) in [(12., 14.), (80., 70.)] {
        cx.simulate_click(point(px(x), px(y)), Default::default());
    }
    assert!(snapshot(cx).contains("Library"));
    assert!(model.borrow().requests.is_empty());
    model.borrow_mut().disabled = false;
    snapshot(cx);
    cx.simulate_click(point(px(80.), px(70.)), Default::default());
    assert_eq!(model.borrow().requests, ["lib"]);
}

#[test]
fn single_visible_root_keeps_disclosure_and_selection_targets() {
    let mut app = TestAppContext::single();
    let nodes =
        TreeNodes::new(
            [TreeNode::new("src", "Source").children([TreeNode::new("lib", "Library")])],
        );
    let (model, cx) = mount(&mut app, nodes);
    for expected in [1, 2, 1] {
        let tree = snapshot(cx);
        assert_eq!(tree.matches("\"TreeItem\"").count(), expected);
        assert_eq!(tree.contains("Library"), expected == 2);
        assert!(model.borrow().requests.is_empty());
        cx.simulate_click(point(px(12.), px(14.)), Default::default());
        cx.run_until_parked();
    }
    assert!(snapshot(cx).contains("Library"));
    cx.simulate_click(point(px(80.), px(42.)), Default::default());
    cx.run_until_parked();
    assert_eq!(model.borrow().requests, ["lib"]);
}

#[test]
fn selection_is_controlled_and_disclosure_follows_ids() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, files(false));
    assert!(!snapshot(cx).contains("Generated"));
    key(cx, "right");
    assert!(snapshot(cx).contains("Library"));
    cx.simulate_click(point(px(45.), px(42.)), Default::default());
    assert!(model.borrow().requests.is_empty());
    model.borrow_mut().accept = false;
    key(cx, "down");
    assert_eq!(model.borrow().requests, ["lib"]);
    assert_eq!(model.borrow().value, "src");
    model.borrow_mut().accept = true;
    for _ in 0..3 {
        key(cx, "right");
    }
    assert_eq!(model.borrow().value, "file");
    model.borrow_mut().items = files(true);
    assert!(snapshot(cx).contains("Module"));
    cx.simulate_click(point(px(12.), px(42.)), Default::default());
    assert!(!snapshot(cx).contains("Module"));
    assert_eq!(model.borrow().value, "file");
    key(cx, "up");
    assert_eq!(model.borrow().value, "tests");
    key(cx, "down");
    key(cx, "right");
    assert!(snapshot(cx).contains("Module"));
    key(cx, "end");
    key(cx, "left");
    assert_eq!(model.borrow().value, "lib");
    key(cx, "left");
    assert!(!snapshot(cx).contains("Module"));
    key(cx, "left");
    assert_eq!(model.borrow().value, "src");
}
#[test]
fn rejects_duplicate_or_blank_keys_even_under_closed_folders() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, files(false));
    for id in ["root", "  "] {
        model.borrow_mut().items =
            TreeNodes::new([TreeNode::new("root", "Folder").children([TreeNode::new(id, "Leaf")])]);
        assert!(!snapshot(cx).contains("TreeItem"));
    }
    assert!(model.borrow().requests.is_empty());
}
#[test]
fn visible_range_tracks_the_accepted_last_key() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(
        &mut app,
        TreeNodes::new((0..10000).map(|i| TreeNode::new(i.to_string(), format!("Item-{i}")))),
    );
    let first = snapshot(cx);
    assert!(first.contains("Item-0"));
    assert!(!first.contains("Item-9999"));
    key(cx, "end");
    assert_eq!(model.borrow().value, "9999");
    let last = snapshot(cx);
    assert!(last.contains("Item-9999"));
    assert!(last.matches("TreeItem").count() < 20);
}

#[test]
fn branch_disclosure_is_named_and_actionable_without_an_extra_tab_stop() {
    use gpui::private::serde_json;

    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, files(false));
    let check = |cx: &mut VisualTestContext, expanded: bool, disabled: bool| {
        let ax: serde_json::Value = serde_json::from_str(&snapshot(cx)).unwrap();
        let disclosure = ax["nodes"]
            .as_object()
            .unwrap()
            .values()
            .map(|node| &node["aria"])
            .find(|node| node["role"] == "Button" && node["label"] == "Source")
            .expect("the branch has a named disclosure target");
        assert_eq!(disclosure["expanded"], expanded);
        if disabled {
            assert!(disclosure["on_action"].is_null());
        } else {
            assert_eq!(disclosure["on_action"], serde_json::json!(["Click"]));
        }
    };
    check(cx, false, false);
    cx.simulate_click(point(px(12.), px(14.)), Default::default());
    check(cx, true, false);
    model.borrow_mut().disabled = true;
    check(cx, true, true);
    assert!(model.borrow().requests.is_empty());
}
