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
    mount_with_ax(app, true)
}

fn mount_with_ax(
    app: &mut TestAppContext,
    ax: bool,
) -> (Rc<RefCell<Model>>, &mut VisualTestContext) {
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
    if ax {
        cx.simulate_accessibility_activation();
    }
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
fn disabling_discards_the_draft_without_commit_and_keeps_scrolling() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    let changes = model.borrow().changes.clone();
    let edits = model.borrow().edits.clone();
    click(cx, 40., 48., Modifiers::none());
    key(cx, "enter");
    assert!(tree(cx).contains("TextInput"));
    cx.simulate_input("discard");
    changes.borrow_mut().clear();
    model.borrow_mut().props.disabled = true;
    let disabled = tree(cx);
    assert!(disabled.contains("r0c0"));
    for action in ["TextInput", "\"Click\"", "\"Focus\""] {
        assert!(!disabled.contains(action), "{action}");
    }
    click(cx, 40., 80., Modifiers::none());
    for k in ["tab", "down", "space", "enter"] {
        key(cx, k);
    }
    assert!(!tree(cx).contains("TextInput"));
    assert!(changes.borrow().is_empty() && edits.borrow().is_empty());
    scroll(cx, 0., 320.);
    assert!(tree(cx).contains("r10c0"));
    model.borrow_mut().props.disabled = false;
    tree(cx);
    click(cx, 40., 48., Modifiers::none());
    assert_cursor(cx, "r10c0", 0);
    key(cx, "enter");
    assert!(tree(cx).contains("k10 · A"));
}

#[test]
fn disabling_data_controls_keeps_escape_in_the_dialog() {
    use gpui::private::serde_json;
    use rui::Children;
    use rui_kit::{Dialog, Table, Tree, TreeNode, TreeNodes};
    use std::cell::Cell;
    let mut app = TestAppContext::single();
    app.update(init);
    let disabled = Rc::new(Cell::new(false));
    let closed = Rc::new(Cell::new(0));
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, (disabled, closed): (Rc<Cell<bool>>, Rc<Cell<usize>>)| {
                let mut children = Children::default();
                children.push(
                    scope.child(
                        2,
                        Tree::render,
                        Tree::Props::builder()
                            .label("Workspace".into())
                            .items(TreeNodes::new([TreeNode::new("folder", "Folder")
                                .children([TreeNode::new("file", "Nested item")])]))
                            .value("folder".into())
                            .disabled(disabled.get())
                            .height(64.)
                            .on_change(Callback::new(|_| panic!("unexpected selection")))
                            .finish_props(),
                    ),
                );
                children.push(
                    scope.child(
                        0,
                        DataGrid::render,
                        DataGrid::Props::builder()
                            .rows(rows(0..2))
                            .headers(["A", "B", "C", "D"].map(String::from).to_vec())
                            .height(64.)
                            .disabled(disabled.get())
                            .value(BTreeSet::new())
                            .on_change(Callback::new(|_| panic!("unexpected selection")))
                            .on_edit(Callback::new(|_| panic!("unexpected edit")))
                            .finish_props(),
                    ),
                );
                children.push(
                    scope.child(
                        3,
                        Table::render,
                        Table::Props::builder()
                            .rows(rows(0..2))
                            .headers(["A", "B", "C", "D"].map(String::from).to_vec())
                            .height(64.)
                            .disabled(disabled.get())
                            .value("k0".into())
                            .on_change(Callback::new(|_| panic!("unexpected selection")))
                            .on_sort(Callback::new(|_| panic!("unexpected sort")))
                            .finish_props(),
                    ),
                );
                scope.child(
                    1,
                    Dialog::render,
                    Dialog::Props {
                        open: true,
                        title: "Review".into(),
                        children,
                        on_dismiss: Callback::new(move |_| closed.set(closed.get() + 1)),
                    },
                )
            },
            (disabled.clone(), closed.clone()),
            w,
            cx,
        )
    });
    cx.simulate_resize(size(px(760.), px(500.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let active = |cx: &mut VisualTestContext| {
        let ax: serde_json::Value = serde_json::from_str(&tree(cx)).unwrap();
        ax["active_descendant_focus"]
            .as_str()
            .map(|id| ax["nodes"][id]["aria"]["role"].clone())
    };
    assert_eq!(active(cx), None);
    cx.run_until_parked();
    key(cx, "tab");
    assert_eq!(active(cx).unwrap(), "TreeItem");
    key(cx, "enter");
    assert!(tree(cx).contains("Nested item"));
    disabled.set(true);
    assert!(tree(cx).contains("Nested item"));
    key(cx, "escape");
    assert_eq!(closed.get(), 1);
    // The controlled dialog stays open. Now disable during editing.
    disabled.set(false);
    tree(cx);
    key(cx, "tab");
    key(cx, "tab");
    key(cx, "enter");
    assert!(tree(cx).contains("TextInput"));
    assert_eq!(active(cx), None);
    disabled.set(true);
    assert!(!tree(cx).contains("TextInput"));
    key(cx, "escape");
    assert_eq!(closed.get(), 2);
    // Check a descendant of the table's focus owner, not just the root.
    disabled.set(false);
    tree(cx);
    for _ in 0..3 {
        key(cx, "tab");
    }
    assert_eq!(active(cx).unwrap(), "Row");
    key(cx, "tab");
    let ax: serde_json::Value = serde_json::from_str(&tree(cx)).unwrap();
    assert!(ax["active_descendant_focus"].is_null());
    assert_eq!(
        ax["nodes"][ax["gpui_focus"].as_str().unwrap()]["aria"]["role"],
        "ColumnHeader"
    );
    disabled.set(true);
    tree(cx);
    key(cx, "escape");
    assert_eq!(closed.get(), 3);
}

#[test]
fn reenable_restores_keyboard_cursor_without_reopening_the_editor() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    click(cx, 160., 80., Modifiers::none());
    key(cx, "enter");
    assert!(tree(cx).contains("k1 · B"));
    model.borrow_mut().props.disabled = true;
    tree(cx);
    assert!(cx.update(|w, cx| w.focused(cx).is_none()));
    model.borrow_mut().props.disabled = false;
    assert!(!tree(cx).contains("TextInput"));
    key(cx, "tab");
    assert_cursor(cx, "r1c1", 1);
    key(cx, "enter");
    assert!(tree(cx).contains("k1 · B"));
}

#[test]
fn disabled_variable_rows_expose_parent_selection_to_custom_cells() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    let drawn = Rc::new(std::cell::Cell::new(None));
    let seen = drawn.clone();
    {
        let props = &mut model.borrow_mut().props;
        props.row_heights = DataGrid::RowHeights::new([("k0", 64.)]);
        props.disabled = true;
        props.value.insert("k0".into());
        props.cell_renderer = Some(DataGrid::CellRenderer::new(move |cell| {
            if cell.row.id == "k0" && cell.column == 0 {
                seen.set(Some((cell.selected, cell.disabled)));
            }
            None
        }));
    }
    tree(cx);
    assert_eq!(drawn.get(), Some((true, true)));
    click(cx, 40., 84., Modifiers::none());
    assert!(model.borrow().changes.borrow().is_empty());
    model.borrow_mut().props.value.clear();
    tree(cx);
    assert_eq!(drawn.get(), Some((false, true)));
    model.borrow_mut().props.disabled = false;
    tree(cx);
    assert_eq!(drawn.get(), Some((false, false)));
    click(cx, 40., 84., Modifiers::none());
    assert_cursor(cx, "r0c0", 0);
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

fn double_click_second_column(cx: &mut VisualTestContext) {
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
}

#[test]
fn double_click_edit_follows_row_id_but_discards_stale_drafts() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    let edits = model.borrow().edits.clone();
    double_click_second_column(cx);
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

fn wide(model: &RefCell<Model>, columns: usize) {
    let mut model = model.borrow_mut();
    model.props.headers = (0..columns).map(|i| format!("field-{i:04}")).collect();
    model.props.rows = Rows::new(
        (0..40).map(|i| Row::new(format!("k{i}"), (0..columns).map(|c| format!("r{i}c{c}")))),
    );
}

fn snapshot(cx: &mut VisualTestContext) -> String {
    cx.update(|w, _| w.debug_a11y_tree_json().unwrap())
}

fn assert_cursor(cx: &mut VisualTestContext, label: &str, column: usize) {
    use gpui::private::serde_json;
    let json: serde_json::Value = serde_json::from_str(&snapshot(cx)).unwrap();
    let nodes = &json["nodes"];
    let owner = json["gpui_focus"].as_str().expect("focused grid");
    assert_eq!(nodes[owner]["aria"]["role"], "Group");
    let active = json["active_descendant_focus"]
        .as_str()
        .expect("active cell");
    let cell = &nodes[active]["aria"];
    assert_eq!(cell["role"], "Cell");
    assert_eq!(cell["label"], label);
    assert_eq!(cell["column_index"], column + 1);
}

#[test]
fn single_row_wide_grid_defers_cells_until_visible_and_preserves_editing() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    wide(&model, 512);
    let cells = Rc::new(RefCell::new(Vec::new()));
    {
        let mut data = model.borrow_mut();
        data.props.height = 32.;
        let seen = cells.clone();
        data.props.cell_renderer = Some(DataGrid::CellRenderer::new(move |cell| {
            seen.borrow_mut().push((cell.row.id.clone(), cell.column));
            None
        }));
    }
    cx.simulate_scale_factor_change(1.25);
    tree(cx);
    scroll(cx, 48_000., 0.);
    cells.borrow_mut().clear();
    let first = tree(cx);
    assert!(first.contains("r0c401"));
    assert_eq!(first.matches("\"Cell\"").count(), cells.borrow().len());
    double_click_second_column(cx);
    assert!(tree(cx).contains("k0 · field-0401"));
    key(cx, "escape");
    assert_cursor(cx, "r0c401", 401);
    cells.borrow_mut().clear();
    scroll(cx, 0., 320.);
    assert!(snapshot(cx).contains("r10c401"));
    assert!(!cells.borrow().is_empty());
    assert!(cells.borrow().iter().all(|(id, _)| id == "k10"));
}

#[test]
fn wide_grid_scrolls_both_axes_and_keeps_absolute_indices() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    wide(&model, 512);
    let first = tree(cx);
    assert!(first.contains("\"column_count\": 512"));
    assert!(first.matches("\"ColumnHeader\"").count() <= 4);
    assert!(first.matches("\"Cell\"").count() <= 12);
    assert!(!first.contains("field-0400"));
    scroll(cx, 48_000., 0.);
    let jumped = snapshot(cx);
    assert!(jumped.contains("field-0400") && jumped.contains("r0c400"));
    assert!(!jumped.contains("field-0000"));
    assert!(jumped.contains("\"column_index\": 401"));
    scroll(cx, 0., 320.);
    assert!(snapshot(cx).contains("r10c401"));
    click(cx, 160., 48., Modifiers::none());
    assert_cursor(cx, "r10c401", 401);
    key(cx, "enter");
    assert!(snapshot(cx).contains("k10 · field-0401"));
    cx.simulate_input("updated");
    scroll(cx, -48_000., 0.);
    let away = snapshot(cx);
    assert!(away.contains("r10c0") && !away.contains("r10c401"));
    assert!(away.contains("k10 · field-0401"));
    key(cx, "enter");
    assert_eq!(
        *model.borrow().edits.borrow(),
        [DataGrid::Edit {
            id: "k10".into(),
            column: 401,
            value: "updated".into()
        }]
    );
}

#[test]
fn wide_grid_resizes_reaches_the_end_and_clamps_after_replacement() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    wide(&model, 100);
    model.borrow_mut().props.column_width = 119.5;
    cx.simulate_scale_factor_change(1.25);
    cx.simulate_resize(size(px(270.), px(220.)));
    tree(cx);
    scroll(cx, 50_000., 0.);
    let end = snapshot(cx);
    assert!(end.contains("field-0099") && end.contains("r0c99"));
    click(cx, 215., 48., Modifiers::none());
    key(cx, "enter");
    assert!(snapshot(cx).contains("k0 · field-0099"));
    key(cx, "escape");
    cx.simulate_resize(size(px(500.), px(220.)));
    cx.run_until_parked();
    assert!(snapshot(cx).contains("field-0099"));
    wide(&model, 20);
    assert!(tree(cx).contains("field-0019"));
    key(cx, "left left left left left left");
    assert_cursor(cx, "r0c13", 13);
    key(cx, "enter");
    assert!(snapshot(cx).contains("k0 · field-0013"));
    key(cx, "escape");
    wide(&model, 2);
    let small = tree(cx);
    assert!(small.contains("field-0000") && small.contains("field-0001"));
    click(cx, 400., 48., Modifiers::none());
    assert_cursor(cx, "r0c1", 1);
    key(cx, "enter");
    assert!(snapshot(cx).contains("k0 · field-0001"));
}

#[test]
fn wide_grid_distributes_extra_width_before_clipping_columns() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    wide(&model, 9);
    cx.simulate_resize(size(px(1260.), px(220.)));
    assert!(tree(cx).contains("field-0008"));
    click(cx, 128., 48., Modifiers::none());
    assert_cursor(cx, "r0c0", 0);
    cx.simulate_resize(size(px(240.), px(220.)));
    cx.run_until_parked();
    assert!(!snapshot(cx).contains("field-0008"));
    click(cx, 128., 48., Modifiers::none());
    assert_cursor(cx, "r0c1", 1);
}

#[test]
#[ignore = "Release only: compare horizontal scrolling in an isolated GPUI test window"]
fn wide_grid_cost() {
    for ax in [false, true] {
        let mut app = TestAppContext::single();
        let (model, cx) = mount_with_ax(&mut app, ax);
        for count in [4, 32, 512] {
            wide(&model, count);
            cx.update(|w, cx| w.draw(cx).clear(cx));
            let nodes = if ax {
                let first = snapshot(cx);
                format!(
                    "headers={} cells={}",
                    first.matches("\"ColumnHeader\"").count(),
                    first.matches("\"Cell\"").count()
                )
            } else {
                String::new()
            };
            let mut samples = Vec::new();
            for i in 0..70 {
                let start = std::time::Instant::now();
                scroll(cx, if i % 2 == 0 { 120. } else { -120. }, 0.);
                if i >= 10 {
                    samples.push(start.elapsed().as_micros());
                }
            }
            samples.sort_unstable();
            println!(
                "ax={ax} columns={count} {nodes} p50_us={} p95_us={}",
                samples[29], samples[56]
            );
        }
    }
}

#[test]
#[ignore = "Release only: scroll a dense height index on the GPUI test platform"]
fn variable_grid_cost() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount_with_ax(&mut app, false);
    {
        let mut model = model.borrow_mut();
        model.props.rows = rows(0..100_000);
        model.props.row_heights = DataGrid::RowHeights::new(
            (0..100_000).map(|i| (format!("k{i}"), if i % 2 == 0 { 32.25 } else { 32.75 })),
        );
        model.props.height = 1040.;
    }
    cx.simulate_resize(size(px(480.), px(1100.)));
    cx.update(|w, cx| w.draw(cx).clear(cx));
    cx.run_until_parked();
    let mut samples = Vec::with_capacity(200);
    for step in 0..210 {
        let start = std::time::Instant::now();
        scroll(cx, 0., 65.);
        if step >= 10 {
            samples.push(start.elapsed().as_micros());
        }
    }
    click(cx, 40., 48., Modifiers::none());
    assert_eq!(
        model.borrow().changes.borrow().last().unwrap(),
        &BTreeSet::from(["k420".into()])
    );
    samples.sort_unstable();
    println!(
        "variable_grid p50_us={} p95_us={} p99_us={}",
        samples[99], samples[189], samples[197]
    );
}

#[test]
fn keyed_heights_follow_sort_and_switch_back_to_uniform_rows() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    let heights = DataGrid::RowHeights::new([("k0", 64.), ("k2", 80.)]);
    model.borrow_mut().props.row_heights = heights.clone();
    let first = tree(cx);
    assert!(first.contains("r1c0") && !first.contains("r2c0"));
    click(cx, 40., 84., Modifiers::none());
    assert_cursor(cx, "r0c0", 0);
    click(cx, 40., 102., Modifiers::none());
    assert_cursor(cx, "r1c0", 0);
    model.borrow_mut().props.rows = rows(0..3).sorted_by(|a, b| b.id.cmp(&a.id));
    tree(cx);
    click(cx, 40., 103., Modifiers::none());
    assert_cursor(cx, "r2c0", 0);
    model
        .borrow_mut()
        .props
        .rows
        .replace(Row::new("k2", ["changed", "b", "c", "d"]))
        .unwrap();
    tree(cx);
    assert_cursor(cx, "changed", 0);
    key(cx, "end");
    assert_cursor(cx, "r0c0", 0);
    model.borrow_mut().props.row_heights = Default::default();
    tree(cx);
    click(cx, 40., 103., Modifiers::none());
    assert_cursor(cx, "r0c0", 0);
    model.borrow_mut().props.row_heights = heights;
    model.borrow_mut().props.rows = rows(0..0);
    assert!(!tree(cx).contains("\"Cell\""));
}

#[test]
fn variable_pages_reveal_tall_rows_and_reach_distant_keys() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    model.borrow_mut().props.row_heights =
        DataGrid::RowHeights::new([("k0", 64.), ("k2", 240.), ("k9999", 52.)]);
    tree(cx);
    key(cx, "tab home pagedown");
    assert_cursor(cx, "r2c0", 0);
    key(cx, "pagedown");
    assert_cursor(cx, "r3c0", 0);
    key(cx, "pageup");
    assert_cursor(cx, "r2c0", 0);
    key(cx, "end");
    assert_cursor(cx, "r9999c0", 0);
    key(cx, "enter");
    assert!(snapshot(cx).contains("k9999 · A"));
    key(cx, "escape home");
    assert_cursor(cx, "r0c0", 0);
}

#[test]
fn custom_cells_clip_in_both_axes_and_edit_the_original_value() {
    use gpui::{div, prelude::*};
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    wide(&model, 512);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let recorder = seen.clone();
    {
        let p = &mut model.borrow_mut().props;
        p.row_heights = DataGrid::RowHeights::new([("k0", 64.), ("k10", 64.)]);
        p.cell_renderer = Some(DataGrid::CellRenderer::new(move |cell| {
            recorder.borrow_mut().push((
                cell.row.id.clone(),
                cell.column,
                cell.current,
                cell.selected,
            ));
            if cell.column != 401 {
                return None;
            }
            assert_eq!(cell.header, "field-0401");
            assert!(cell.text.unwrap().ends_with("c401"));
            Some(
                div()
                    .id("badge")
                    .role(gpui::Role::Label)
                    .aria_label("custom badge")
                    .child("custom badge")
                    .into_any_element(),
            )
        }));
        p.value.insert("k10".to_owned());
    }
    cx.simulate_scale_factor_change(1.25);
    tree(cx);
    assert!(
        seen.borrow()
            .iter()
            .all(|(id, c, ..)| *c < 4 && matches!(id.as_str(), "k0" | "k1"))
    );
    scroll(cx, 48_000., 0.);
    seen.borrow_mut().clear();
    scroll(cx, 0., 352.);
    let jumped = snapshot(cx);
    assert!(jumped.contains("r10c400") && jumped.contains("custom badge"));
    assert!(!jumped.contains("r9c400") && !jumped.contains("r12c400"));
    click(cx, 160., 80., Modifiers::none());
    assert_cursor(cx, "r10c401", 401);
    assert!(seen.borrow().contains(&("k10".to_owned(), 401, true, true)));
    key(cx, "enter");
    cx.simulate_input("new");
    scroll(cx, 0., 200.);
    assert!(!snapshot(cx).contains("r10c400"));
    key(cx, "enter");
    let edits = model.borrow().edits.clone();
    assert_eq!(
        edits.borrow().as_slice(),
        &[DataGrid::Edit {
            id: "k10".into(),
            column: 401,
            value: "new".into()
        }]
    );
    model.borrow_mut().props.cell_renderer = None;
    assert!(!tree(cx).contains("custom badge"));
}

#[test]
fn clicking_inside_a_tall_row_does_not_lose_the_reading_position() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    model.borrow_mut().props.row_heights = DataGrid::RowHeights::new([("k0", 240.)]);
    tree(cx);
    scroll(cx, 0., 72.);
    click(cx, 40., 80., Modifiers::none());
    key(cx, "right");
    assert_cursor(cx, "r0c1", 1);
    scroll(cx, 0., 88.);
    assert!(snapshot(cx).contains("r1c1"));
    key(cx, "down up");
    assert_cursor(cx, "r0c1", 1);
    assert!(!snapshot(cx).contains("r1c1"));
    scroll(cx, 0., 88.);
    assert!(snapshot(cx).contains("r1c1"));
}

#[test]
fn navigation_resolves_the_business_key_after_parent_relayout() {
    for initially_tall in [false, true] {
        let mut app = TestAppContext::single();
        let (model, cx) = mount(&mut app);
        let owner = Rc::downgrade(&model);
        model.borrow_mut().props.on_change = Callback::new(move |ids: BTreeSet<String>| {
            if ids.contains("k1") {
                let owner = owner.upgrade().unwrap();
                let mut model = owner.borrow_mut();
                model.props.row_heights = DataGrid::RowHeights::new([("k0", 256.)]);
                model.props.rows = rows([0, 4, 5, 1, 3, 2].into_iter());
            }
        });
        if initially_tall {
            model.borrow_mut().props.row_heights = DataGrid::RowHeights::new([("k0", 64.)]);
        }
        tree(cx);
        key(cx, "tab home down");
        assert_cursor(cx, "r1c0", 0);
        scroll(cx, 0., -500.);
        assert!(tree(cx).contains("r0c0"));
    }
}

#[test]
fn fractional_heights_do_not_accumulate_gaps_or_shift_hit_targets() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    model.borrow_mut().props.height = 324.;
    model.borrow_mut().props.row_heights =
        DataGrid::RowHeights::new((0..100).map(|i| (format!("k{i}"), 32.4)));
    for scale in [1., 1.25, 1.5, 2.] {
        cx.simulate_scale_factor_change(scale);
        cx.simulate_resize(size(px(240.), px(400.)));
        tree(cx);
        scroll(cx, 0., -4000.);
        click(cx, 40., 354., Modifiers::none());
        assert_cursor(cx, "r9c0", 0);
        scroll(cx, 0., 324.);
        click(cx, 40., 33., Modifiers::none());
        assert_cursor(cx, "r10c0", 0);
    }
}

#[test]
fn typed_fragments_are_lazy_and_track_the_horizontal_band_and_business_key() {
    use rui::{Part, primitives::Readable};
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    wide(&model, 512);
    let headings = Rc::new(RefCell::new(BTreeSet::new()));
    let cells = Rc::new(RefCell::new(BTreeSet::new()));
    {
        let mut data = model.borrow_mut();
        data.props.height = 32.;
        let seen = headings.clone();
        data.props.header_part = Some(Part::new(Readable::render, move |h: DataGrid::Heading| {
            seen.borrow_mut().insert(h.column);
            Readable::Props { text: h.label }
        }));
        let seen = cells.clone();
        data.props.cell_part = Some(Part::new(
            Readable::render,
            move |c: DataGrid::CellContent| {
                seen.borrow_mut().insert((c.id, c.column));
                Readable::Props {
                    text: c.text.unwrap(),
                }
            },
        ));
    }
    cx.simulate_scale_factor_change(1.25);
    tree(cx);
    assert!(headings.borrow().contains(&0));
    assert!(cells.borrow().contains(&("k0".to_owned(), 0)));
    assert!(headings.borrow().len() < 10 && cells.borrow().len() < 10);
    scroll(cx, 48_000., 0.);
    scroll(cx, 0., 320.);
    headings.borrow_mut().clear();
    cells.borrow_mut().clear();
    tree(cx);
    assert!(headings.borrow().contains(&401));
    assert!(cells.borrow().contains(&("k10".to_owned(), 401)));
    assert!(
        cells
            .borrow()
            .iter()
            .all(|(id, i)| id == "k10" && headings.borrow().contains(i))
    );
    assert!(headings.borrow().len() < 10 && cells.borrow().len() < 10);
}

#[test]
fn compact_resize_reports_the_adjacent_pair_once_and_does_not_activate_a_header() {
    let mut app = TestAppContext::single();
    let (state, cx) = mount(&mut app);
    let changes = Rc::new(RefCell::new(Vec::new()));
    {
        let mut state = state.borrow_mut();
        let p = &mut state.props;
        p.on_edit = None;
        p.single = true;
        p.fit_columns = true;
        p.resizable = true;
        let out = changes.clone();
        p.on_resize = Some(Callback::new(move |change| out.borrow_mut().push(change)));
        p.on_header = Some(Callback::new(|_| panic!("resizing is not sorting")));
    }
    cx.simulate_resize(size(px(800.), px(300.)));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    assert!(tree(cx).contains("Splitter"));
    let position = point(px(240.), px(12.));
    cx.simulate_mouse_down(
        point(px(199.), px(12.)),
        MouseButton::Left,
        Default::default(),
    );
    for _ in 0..2 {
        cx.simulate_mouse_move(position, Some(MouseButton::Left), Default::default());
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(position, MouseButton::Left, Default::default());
    cx.run_until_parked();
    let changes = changes.borrow();
    assert_eq!(changes.len(), 1, "{changes:?}");
    assert_eq!(changes[0].column, 0);
    assert!((changes[0].width - 240.).abs() < 0.01);
    assert!((changes[0].following_width - 160.).abs() < 0.01);
    assert!(state.borrow().changes.borrow().is_empty());
}

#[test]
fn header_activation_does_not_select_or_edit_the_current_row() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    let activated = Rc::new(RefCell::new(vec![]));
    let log = activated.clone();
    model.borrow_mut().props.on_header = Some(Callback::new(move |n| log.borrow_mut().push(n)));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    tree(cx);
    key(cx, "tab tab");
    key(cx, "space");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    cx.run_until_parked();
    assert!(activated.borrow().is_empty(), "mismatched activation keys");
    for k in ["space", "enter"] {
        key(cx, k);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(k).unwrap(),
        });
        cx.run_until_parked();
        assert!(
            model.borrow().changes.borrow().is_empty(),
            "{k} changed row selection"
        );
        assert!(!tree(cx).contains("TextInput"), "{k} started editing");
    }
    assert_eq!(*activated.borrow(), vec![0, 0]);
}

#[test]
fn grid_ignores_unpaired_mouse_releases_in_header_and_body() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    let headers = Rc::new(RefCell::new(vec![]));
    let calls = headers.clone();
    model.borrow_mut().props.on_header =
        Some(Callback::new(move |col| calls.borrow_mut().push(col)));
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    tree(cx);
    for y in [16., 48.] {
        let pos = point(px(40.), px(y));
        cx.simulate_mouse_down(pos, MouseButton::Left, Default::default());
        cx.simulate_mouse_up(pos, MouseButton::Right, Default::default());
        cx.run_until_parked();
    }
    assert!(headers.borrow().is_empty());
    assert!(model.borrow().changes.borrow().is_empty());
    for y in [16., 48.] {
        let pos = point(px(40.), px(y));
        cx.simulate_mouse_down(pos, MouseButton::Left, Default::default());
        for disabled in [true, false] {
            model.borrow_mut().props.disabled = disabled;
            cx.update(|w, _| w.refresh());
            cx.run_until_parked();
            tree(cx);
        }
        cx.simulate_mouse_up(pos, MouseButton::Left, Default::default());
        cx.run_until_parked();
    }
    assert!(headers.borrow().is_empty(), "header fired after re-enable");
    assert!(
        model.borrow().changes.borrow().is_empty(),
        "cell fired after re-enable"
    );
    click(cx, 40., 16., Modifiers::none());
    click(cx, 40., 48., Modifiers::none());
    assert_eq!(*headers.borrow(), [0]);
    assert_eq!(model.borrow().changes.borrow().len(), 1);
}
