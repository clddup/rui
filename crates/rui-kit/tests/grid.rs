use gpui::{
    Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point, px, size,
};
use rui::{
    Callback,
    native::{Root, init},
};
use rui_kit::{DataGrid, Row, Rows};
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

fn rows(range: impl Iterator<Item = usize>) -> Rows {
    Rows::new(range.map(|n| Row::new(format!("k{n}"), (0..4).map(|col| format!("r{n}c{col}")))))
}

struct Model {
    props: DataGrid::Props,
    changes: Rc<RefCell<Vec<BTreeSet<String>>>>,
    edits: Rc<RefCell<Vec<DataGrid::Edit>>>,
}

fn mount(app: &mut TestAppContext) -> (Rc<RefCell<Model>>, &mut VisualTestContext) {
    app.update(init);
    let changes = Rc::new(RefCell::new(Vec::new()));
    let edits = Rc::new(RefCell::new(Vec::new()));
    let select = changes.clone();
    let edit = edits.clone();
    let props = DataGrid::Props::builder()
        .rows(rows(0..10_000))
        .headers(["A", "B", "C", "D"].map(String::from).to_vec())
        .column_width(120.)
        .height(96.)
        .value(BTreeSet::new())
        .on_change(Callback::new(move |ids| select.borrow_mut().push(ids)))
        .on_edit(Callback::new(move |cell| edit.borrow_mut().push(cell)))
        .finish_props();
    let model = Rc::new(RefCell::new(Model {
        props,
        changes,
        edits,
    }));
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, model: Rc<RefCell<Model>>| {
                DataGrid::render(scope, model.borrow().props.clone())
            },
            model.clone(),
            w,
            cx,
        )
    });
    cx.simulate_resize(size(px(240.), px(300.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    (model, cx)
}

fn click(cx: &mut VisualTestContext, x: f32, y: f32, modifiers: Modifiers) {
    cx.simulate_click(point(px(x), px(y)), modifiers);
    cx.run_until_parked();
}

fn key(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    cx.run_until_parked();
}

fn tree(cx: &mut VisualTestContext) -> String {
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        w.debug_a11y_tree_json().unwrap()
    })
}

fn scroll(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_event(ScrollEvent {
        position: point(px(80.), px(48.)),
        delta: ScrollDelta::Pixels(point(px(-x), px(-y))),
        ..Default::default()
    });
    cx.run_until_parked();
}

#[test]
fn selection_requests_use_parent_keys_and_ranges_follow_display_order() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    let changes = model.borrow().changes.clone();
    let control = Modifiers {
        control: true,
        ..Default::default()
    };
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    let keys = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<BTreeSet<_>>();
    click(cx, 40., 48., Modifiers::none());
    click(cx, 40., 80., control);
    assert_eq!(*changes.borrow(), [keys(&["k0"]), keys(&["k1"])]);
    model.borrow_mut().props.value = keys(&["k1"]);
    tree(cx);
    click(cx, 40., 48., control);
    assert_eq!(changes.borrow().last(), Some(&keys(&["k0", "k1"])));
    model.borrow_mut().props.rows = rows((0..3).rev());
    tree(cx);
    click(cx, 40., 48., shift);
    assert_eq!(changes.borrow().last(), Some(&keys(&["k0", "k1", "k2"])));
    key(cx, "shift-down");
    assert_eq!(changes.borrow().last(), Some(&keys(&["k0", "k1"])));
    key(cx, "space");
    assert_eq!(changes.borrow().last(), Some(&keys(&[])));
    model.borrow_mut().props.rows = rows(5..8);
    tree(cx);
    click(cx, 40., 112., shift);
    assert_eq!(changes.borrow().last(), Some(&keys(&["k7"])));
}

#[test]
fn horizontal_then_vertical_scroll_hits_the_visible_cell_and_edit_is_controlled() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    let edits = model.borrow().edits.clone();
    let info = tree(cx);
    assert!(info.contains("\"row_count\": 10001"));
    assert!(info.matches("\"Cell\"").count() <= 12);
    scroll(cx, 240., 0.);
    scroll(cx, 0., 160_000.);
    click(cx, 160., 48., Modifiers::none());
    key(cx, "enter");
    let info = tree(cx);
    assert!(info.contains("k5000 · D"), "{info}");
    cx.simulate_input("新值");
    scroll(cx, 0., 32_000.);
    assert!(tree(cx).contains("k5000 · D"));
    key(cx, "enter");
    assert_eq!(
        *edits.borrow(),
        [DataGrid::Edit {
            id: "k5000".into(),
            column: 3,
            value: "新值".into()
        }]
    );
    key(cx, "enter");
    assert!(tree(cx).contains("\"value\": \"r5000c3\""));
    cx.simulate_input("discard");
    key(cx, "escape");
    assert!(!tree(cx).contains("TextInput"));
    assert_eq!(edits.borrow().len(), 1);
}

#[test]
fn double_click_edit_follows_row_id_but_discards_stale_drafts() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    let edits = model.borrow().edits.clone();
    let position = point(px(160.), px(48.));
    click(cx, 160., 48., Modifiers::none());
    cx.simulate_event(MouseDownEvent {
        position,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position,
        button: MouseButton::Left,
        modifiers: Modifiers::none(),
        click_count: 2,
    });
    cx.run_until_parked();
    assert!(tree(cx).contains("k0 · B"));
    cx.simulate_input("accepted");
    model.borrow_mut().props.rows = rows((0..3).rev());
    tree(cx);
    key(cx, "enter");
    assert_eq!(
        *edits.borrow(),
        [DataGrid::Edit {
            id: "k0".into(),
            column: 1,
            value: "accepted".into()
        }]
    );
    key(cx, "enter");
    cx.simulate_input("obsolete");
    let mut row = model.borrow().props.rows.get("k0").unwrap().clone();
    row.cells[1] = "external".into();
    model.borrow_mut().props.rows.replace(row).unwrap();
    assert!(!tree(cx).contains("TextInput"));
    key(cx, "enter");
    assert!(tree(cx).contains("\"value\": \"external\""));
    model.borrow_mut().props.headers.swap(0, 1);
    assert!(!tree(cx).contains("TextInput"));
    key(cx, "enter");
    model.borrow_mut().props.rows = rows(1..4);
    assert!(!tree(cx).contains("TextInput"));
    assert_eq!(edits.borrow().len(), 1);
}

#[test]
fn keyboard_reveals_offscreen_targets_and_read_only_cells_never_open_an_editor() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    key(cx, "tab end right right right");
    click(cx, 160., 112., Modifiers::none());
    key(cx, "enter");
    assert!(tree(cx).contains("k9999 · D"));
    cx.simulate_input("discard");
    click(cx, 40., 112., Modifiers::none());
    assert!(!tree(cx).contains("TextInput"));
    assert!(model.borrow().edits.borrow().is_empty());
    model.borrow_mut().props.rows = Rows::new([Row::new("k9999", ["only A"])]);
    tree(cx);
    key(cx, "enter");
    assert!(!tree(cx).contains("TextInput"));
    key(cx, "left left enter");
    assert!(tree(cx).contains("k9999 · A"));
    model.borrow_mut().props.on_edit = None;
    assert!(!tree(cx).contains("TextInput"));
    key(cx, "enter");
    assert!(!tree(cx).contains("TextInput"));
}

#[test]
fn marked_text_cannot_be_submitted_as_a_cell_edit() {
    use gpui::EntityInputHandler;
    use gpui_base::input::InputState;

    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    let editor = Rc::new(RefCell::new(None));
    let observer = editor.clone();
    let _watch = cx.update(|_, cx| {
        cx.observe_new::<InputState>(move |_, _, cx| {
            *observer.borrow_mut() = Some(cx.entity());
        })
    });
    key(cx, "tab enter");
    let editor = editor.borrow_mut().take().unwrap();
    cx.update(|w, cx| {
        editor.update(cx, |input, cx| {
            input.replace_and_mark_text_in_range(None, "ni", None, w, cx);
            assert!(input.is_composing());
        })
    });
    key(cx, "enter");
    assert!(model.borrow().edits.borrow().is_empty());
    assert!(tree(cx).contains("TextInput"));
    cx.update(|w, cx| {
        editor.update(cx, |input, cx| {
            input.replace_text_in_range(None, "你", w, cx);
        })
    });
    key(cx, "enter");
    assert_eq!(model.borrow().edits.borrow()[0].value, "你");
}
