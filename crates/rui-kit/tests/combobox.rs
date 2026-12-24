use gpui::{TestAppContext, VisualTestContext, point, px, size};
use rui::{
    Callback,
    native::{Root, Scope, View, init},
};
use rui_kit::{Choice, Combobox};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Model {
    unknown: bool,
    requests: Vec<String>,
    disabled: bool,
    readonly: bool,
    reversed: bool,
}
type Data = Rc<RefCell<Model>>;
fn render(scope: &mut Scope<'_>, data: Data) -> View {
    let mut items = vec![
        Choice::new("a", "Alpha"),
        Choice::new("b", "Beta").disabled(true),
        Choice::new("c", "Gamma"),
        Choice::new("d", "中文"),
    ];
    if data.borrow().reversed {
        items.reverse();
    }
    let disabled = data.borrow().disabled;
    let readonly = data.borrow().readonly;
    let value = if data.borrow().unknown {
        "unknown"
    } else {
        "a"
    };
    Combobox::render(
        scope,
        Combobox::Props::builder()
            .items(items)
            .label("Language".into())
            .value(value.into())
            .disabled(disabled)
            .readonly(readonly)
            .on_change(Callback::new(move |v| data.borrow_mut().requests.push(v)))
            .finish_props(),
    )
}
fn mount(app: &mut TestAppContext) -> (Data, &mut VisualTestContext) {
    app.update(init);
    let data = Data::default();
    let copy = data.clone();
    let (_, cx) = app.add_window_view(move |w, cx| Root::mount_with(render, copy, w, cx));
    cx.simulate_resize(size(px(300.), px(240.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    (data, cx)
}
fn tree(cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    cx.update(|w, _| w.debug_a11y_tree_json().unwrap())
}
fn redraw(cx: &mut VisualTestContext) {
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}
fn key(cx: &mut VisualTestContext, k: &str) {
    cx.simulate_keystrokes(k);
    cx.run_until_parked();
}
fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_click(point(px(x), px(y)), Default::default());
    cx.run_until_parked();
}
#[test]
fn readonly_discards_search_without_losing_focus_or_advertising_an_action() {
    let mut app = TestAppContext::single();
    let (data, cx) = mount(&mut app);
    key(cx, "tab");
    let focus = cx.update(|w, cx| w.focused(cx).unwrap());
    cx.simulate_input("Gam");
    assert!(tree(cx).contains("Gamma"));
    data.borrow_mut().readonly = true;
    redraw(cx);
    let t = tree(cx);
    assert!(
        t.contains("\"value\": \"Alpha\"") && t.contains("\"Focus\""),
        "{t}"
    );
    for action in ["ListBox", "Expand", "SetValue", "ComboBox"] {
        assert!(!t.contains(action), "{action}: {t}");
    }
    assert!(cx.update(|w, _| focus.is_focused(w)));
    // TestAppContext's in-memory clipboard, not the OS clipboard.
    key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-a cmd-c"
        } else {
            "ctrl-a ctrl-c"
        },
    );
    assert_eq!(
        cx.read_from_clipboard()
            .and_then(|item| item.text())
            .as_deref(),
        Some("Alpha")
    );
    click(cx, 20., 16.);
    cx.simulate_input("中文");
    key(cx, "down");
    key(cx, "enter");
    assert!(tree(cx).contains("\"value\": \"Alpha\""));
    assert!(!tree(cx).contains("ListBox"));
    data.borrow_mut().unknown = true;
    redraw(cx);
    assert!(!tree(cx).contains("Alpha"));
    data.borrow_mut().disabled = true;
    redraw(cx);
    assert!(!tree(cx).contains("\"Focus\""));
    data.borrow_mut().disabled = false;
    redraw(cx);
    key(cx, "tab");
    assert!(cx.update(|w, cx| w.focused(cx).is_some()));
    assert!(data.borrow().requests.is_empty());
    data.borrow_mut().readonly = false;
    redraw(cx);
    cx.simulate_input("中文");
    assert!(tree(cx).contains("ListBoxOption"));
    key(cx, "enter");
    assert_eq!(data.borrow().requests, ["d"]);
}

#[test]
fn selection_follows_ids_and_never_overwrites_the_owners_value() {
    let mut app = TestAppContext::single();
    let (data, cx) = mount(&mut app);
    key(cx, "tab");
    let focus = cx.update(|w, cx| w.focused(cx).unwrap());
    key(cx, "down");
    assert!(tree(cx).contains("ListBoxOption"));
    key(cx, "down");
    data.borrow_mut().reversed = true;
    redraw(cx);
    key(cx, "enter");
    assert_eq!(data.borrow().requests, ["c"]);
    assert!(!tree(cx).contains("ListBox"));
    assert!(tree(cx).contains("\"value\": \"Alpha\""));
    assert_eq!(cx.update(|w, cx| w.focused(cx).unwrap()), focus);
    cx.simulate_input("中");
    let t = tree(cx);
    assert!(t.contains("中文") && !t.contains("Gamma"), "{t}");
    key(cx, "enter");
    assert_eq!(data.borrow().requests, ["c", "d"]);
    cx.simulate_input("missing");
    assert!(tree(cx).contains("没有匹配项"));
    key(cx, "enter");
    key(cx, "escape");
    assert!(!tree(cx).contains("ListBox"));
    assert_eq!(data.borrow().requests.len(), 2);
}
#[test]
fn pointer_activation_dismissal_and_disabled_options() {
    let mut app = TestAppContext::single();
    let (data, cx) = mount(&mut app);
    click(cx, 25., 16.);
    assert!(tree(cx).contains("ListBoxOption"));
    click(cx, 42., 88.);
    assert!(data.borrow().requests.is_empty());
    assert!(tree(cx).contains("ListBoxOption"));
    click(cx, 42., 120.);
    assert_eq!(data.borrow().requests, ["c"]);
    assert!(!tree(cx).contains("ListBox"));
    click(cx, 284., 16.);
    assert!(tree(cx).contains("ListBoxOption"));
    click(cx, 50., 220.);
    assert!(!tree(cx).contains("ListBox"));
    // The target spans the field height, not just the 12px glyph.
    click(cx, 284., 4.);
    assert!(tree(cx).contains("ListBoxOption"));
    data.borrow_mut().disabled = true;
    redraw(cx);
    assert!(!tree(cx).contains("ListBox"));
    click(cx, 284., 16.);
    assert!(!tree(cx).contains("ListBox"));
    click(cx, 25., 16.);
    key(cx, "down");
    assert!(!tree(cx).contains("ListBox"));
}

#[test]
fn first_enter_only_opens_when_value_has_no_matching_item() {
    let mut app = TestAppContext::single();
    let (data, cx) = mount(&mut app);
    data.borrow_mut().unknown = true;
    redraw(cx);
    key(cx, "tab");
    key(cx, "enter");
    assert!(data.borrow().requests.is_empty());
    assert!(tree(cx).contains("ListBoxOption"));
    key(cx, "enter");
    assert_eq!(data.borrow().requests, ["a"]);
}
