use gpui::{
    KeyUpEvent, Keystroke, Modifiers, MouseButton, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, div, point, prelude::*, px, rgb, size,
};
use rui::{
    Callback,
    native::{Root, init},
};
use rui_kit::{Row, Rows, Table, Theme, VirtualList};
use std::{cell::RefCell, rc::Rc};

fn rows(ids: impl IntoIterator<Item = usize>) -> Rows {
    Rows::new(ids.into_iter().map(|i| {
        Row::new(
            format!("key/{i}"),
            ["same label".to_owned(), format!("cell-{i}")],
        )
    }))
}

fn click(cx: &mut VisualTestContext, y: f32) {
    cx.simulate_click(point(px(280.), px(y)), Modifiers::none());
    cx.run_until_parked();
}

fn scroll(cx: &mut VisualTestContext, y: f32, amount: f32) {
    cx.simulate_event(ScrollEvent {
        position: point(px(80.), px(y)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-amount))),
        ..Default::default()
    });
    cx.run_until_parked();
}

fn tree(cx: &mut VisualTestContext) -> String {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.debug_a11y_tree_json().unwrap()
    })
}

fn paint(cx: &mut VisualTestContext, colors: &[u32]) -> Vec<f32> {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        let mut ys = window
            .painted_quads()
            .iter()
            .filter(|q| {
                q.bounds.size.height.0 == 32. * scale
                    && colors.iter().any(|&c| q.background == rgb(c).into())
            })
            .map(|q| q.bounds.origin.y.0 / scale)
            .collect::<Vec<_>>();
        ys.sort_by(f32::total_cmp);
        ys
    })
}

#[test]
fn ten_thousand_rows_paint_only_the_viewport_with_the_nearest_theme() {
    let mut app = TestAppContext::single();
    app.update(init);
    let events = Rc::new(RefCell::new(Vec::new()));
    let output = events.clone();
    let props = Table::Props::builder()
        .rows(rows(0..10_000))
        .headers(vec!["Name".into(), "Code".into()])
        .height(96.)
        .value("key/1".into())
        .on_change(Callback::new(move |id| output.borrow_mut().push(id)))
        .finish_props();
    let local = Theme {
        surface: 0x142638,
        accent: 0xaabbcc,
        subtle: 0x335577,
        subtle_hover: 0x708090,
        ..Theme::dark()
    };
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, (local, props)| {
                rui::provide(Theme::light(), || {
                    rui::provide(local, || Table::render(scope, props))
                })
            },
            (local, props),
            w,
            cx,
        )
    });
    cx.simulate_resize(size(px(400.), px(600.)));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let body = [local.surface, local.subtle_hover, local.accent];
    assert_eq!(paint(cx, &body), [32., 64., 96.]);
    assert_eq!(paint(cx, &[local.accent]), [64.]);
    let info = tree(cx);
    assert_eq!(info.matches("\"ColumnHeader\"").count(), 2);
    assert_eq!(info.matches("\"Cell\"").count(), 6);
    assert!(info.contains("\"row_count\": 10001"));
    click(cx, 16.); // second column header
    click(cx, 80.); // selected row
    click(cx, 150.); // below the body
    assert!(events.borrow().is_empty());
    scroll(cx, 48., 160_000.);
    assert_eq!(paint(cx, &body), [32., 64., 96.]);
    assert_eq!(paint(cx, &[local.subtle]), [0.]);
    assert!(paint(cx, &[local.accent]).is_empty());
    click(cx, 48.);
    assert_eq!(*events.borrow(), ["key/5000"]);
    cx.simulate_keystrokes("down");
    // Parent rejected the click. Navigation still starts at key/1.
    assert_eq!(*events.borrow(), ["key/5000", "key/2"]);
}

#[test]
fn headers_request_only_on_activation_and_follow_the_parent_order() {
    use Table::Sort::{Ascending, Descending};

    let mut app = TestAppContext::single();
    app.update(init);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let selections = Rc::new(RefCell::new(Vec::new()));
    let sorts = requests.clone();
    let changes = selections.clone();
    let props = Table::Props::builder()
        .rows(rows(0..10_000))
        .headers(vec!["Name".into(), "Code".into()])
        .height(96.)
        .value("key/0".into())
        .on_change(Callback::new(move |id| changes.borrow_mut().push(id)))
        .on_sort(Callback::new(move |sort| sorts.borrow_mut().push(sort)))
        .finish_props();
    let model = Rc::new(RefCell::new(props));
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, model: Rc<RefCell<Table::Props>>| Table::render(scope, model.borrow().clone()),
            model.clone(),
            w,
            cx,
        )
    });
    cx.simulate_resize(size(px(400.), px(600.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let press = |cx: &mut VisualTestContext, key: &'static str| {
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse(key).unwrap(),
        });
        cx.run_until_parked();
    };
    let selected = [Theme::light().accent];
    for y in [16., 80.] {
        let pos = point(px(280.), px(y));
        cx.simulate_mouse_down(pos, MouseButton::Left, Default::default());
        cx.simulate_mouse_up(pos, MouseButton::Right, Default::default());
        cx.run_until_parked();
    }
    assert!(requests.borrow().is_empty() && selections.borrow().is_empty());
    for y in [16., 80.] {
        let pos = point(px(280.), px(y));
        cx.simulate_mouse_down(pos, MouseButton::Left, Default::default());
        for disabled in [true, false] {
            model.borrow_mut().disabled = disabled;
            cx.update(|w, _| w.refresh());
            cx.run_until_parked();
            tree(cx);
        }
        cx.simulate_mouse_up(pos, MouseButton::Left, Default::default());
        cx.run_until_parked();
    }
    assert!(
        requests.borrow().is_empty() && selections.borrow().is_empty(),
        "stale press after re-enable"
    );
    cx.update(|w, cx| w.blur(cx));
    cx.simulate_keystrokes("tab"); // table
    press(cx, "enter");
    cx.simulate_keystrokes("tab tab"); // second header
    cx.simulate_keystrokes("down pagedown end");
    assert_eq!(*selections.borrow(), ["key/1", "key/3", "key/9999"]);
    selections.borrow_mut().clear();
    assert!(requests.borrow().is_empty());
    press(cx, "enter");
    assert_eq!(*requests.borrow(), [Ascending(1)]);
    // Ignoring a request does not change the indicator, direction or body.
    assert!(tree(cx).contains("Code ↕"));
    assert_eq!(paint(cx, &selected), [32.]);
    click(cx, 16.);
    assert_eq!(*requests.borrow(), [Ascending(1), Ascending(1)]);
    model.borrow_mut().sort = Some(Ascending(1));
    assert!(tree(cx).contains("Code ↑"));
    press(cx, "space");
    assert_eq!(requests.borrow().last(), Some(&Descending(1)));
    // Updating only the indicator must not reorder even one row.
    model.borrow_mut().sort = Some(Descending(1));
    assert!(tree(cx).contains("Code ↓"));
    assert_eq!(paint(cx, &selected), [32.]);
    model.borrow_mut().rows = rows((0..10_000).rev());
    assert_eq!(paint(cx, &selected), [96.]);
    let info = tree(cx);
    assert_eq!(info.matches("\"ColumnHeader\"").count(), 2);
    assert_eq!(info.matches("\"Cell\"").count(), 6);
    assert!(info.contains("\"row_count\": 10001"));
    assert!(selections.borrow().is_empty());
    click(cx, 16.);
    cx.simulate_keystrokes("shift-tab");
    press(cx, "enter");
    click(cx, 96.); // selected key/0
    cx.simulate_keystrokes("up");
    assert_eq!(*selections.borrow(), ["key/1"]);
    assert_eq!(
        *requests.borrow(),
        [
            Ascending(1),
            Ascending(1),
            Descending(1),
            Ascending(1),
            Ascending(0)
        ]
    );
}

#[test]
fn disabled_viewports_keep_scrolling_and_selection_but_drop_activation_and_focus() {
    for table in [false, true] {
        let mut app = TestAppContext::single();
        app.update(init);
        let events = Rc::new(RefCell::new(Vec::new()));
        let out = events.clone();
        let props = Rc::new(RefCell::new(
            VirtualList::Props::builder()
                .rows(rows(0..10_000))
                .height(96.)
                .value("key/0".into())
                .label("Records".into())
                .on_change(Callback::new(move |id| out.borrow_mut().push(id)))
                .finish_props(),
        ));
        let (_, cx) = app.add_window_view(|w, cx| {
            Root::mount_with(
                |scope, (data, table): (Rc<RefCell<VirtualList::Props>>, bool)| {
                    let p = data.borrow().clone();
                    let view = if table {
                        let sort = p.on_change.clone();
                        scope.child(
                            0,
                            Table::render,
                            Table::Props::builder()
                                .rows(p.rows)
                                .height(p.height)
                                .value(p.value)
                                .disabled(p.disabled)
                                .label(p.label)
                                .headers(vec!["Name".into(), "Code".into()])
                                .sort(Table::Sort::Ascending(0))
                                .on_sort(rui::native::callback(move |_: Table::Sort, cx| {
                                    sort.emit("sorted".into(), cx)
                                }))
                                .on_change(p.on_change)
                                .finish_props(),
                        )
                    } else {
                        scope.child(0, VirtualList::render, p)
                    };
                    div()
                        .id("parent")
                        .on_click(|_, _, _| panic!("click escaped"))
                        .child(view)
                        .into_any_element()
                },
                (props.clone(), table),
                w,
                cx,
            )
        });
        cx.simulate_resize(size(px(400.), px(320.)));
        cx.update(|w, _| w.activate_window());
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        let top = if table { 32. } else { 0. };
        let refresh = |cx: &mut VisualTestContext| {
            cx.update(|w, _| w.refresh());
            cx.run_until_parked();
            tree(cx)
        };
        let t = Theme::light();
        cx.simulate_keystrokes("tab down");
        assert_eq!(events.borrow_mut().pop().as_deref(), Some("key/1"));
        props.borrow_mut().disabled = true;
        let disabled = refresh(cx);
        assert!(disabled.contains("Records"));
        assert!(
            !disabled.contains("\"Click\"") && !disabled.contains("\"Focus\""),
            "{disabled}"
        );
        assert_eq!(paint(cx, &[t.disabled_surface]), [top]);
        if table {
            assert!(disabled.contains("Name ↑"));
            click(cx, 16.);
        }
        click(cx, top + 48.);
        cx.simulate_keystrokes("tab down enter");
        assert!(events.borrow().is_empty());
        props.borrow_mut().value = "key/1".into();
        refresh(cx);
        assert_eq!(paint(cx, &[t.disabled_surface]), [top + 32.]);
        scroll(cx, top + 48., 320.);
        assert!(paint(cx, &[t.disabled_surface]).is_empty());
        props.borrow_mut().disabled = false;
        refresh(cx);
        click(cx, top + 16.);
        assert_eq!(*events.borrow(), ["key/10"]);
        if table {
            click(cx, 16.);
            assert_eq!(*events.borrow(), ["key/10", "sorted"]);
        }
    }
}

#[test]
fn keyboard_reveals_accepted_keys_after_reorder_and_shrink() {
    let mut app = TestAppContext::single();
    app.update(init);
    let events = Rc::new(RefCell::new(Vec::new()));
    let output = events.clone();
    let model = Rc::new(RefCell::new(VirtualList::Props {
        disabled: false,
        label: String::new(),
        rows: rows(0..10_000),
        value: "missing".into(),
        on_change: Callback::new(move |id| output.borrow_mut().push(id)),
        height: 96.,
    }));
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, model: Rc<RefCell<VirtualList::Props>>| {
                VirtualList::render(scope, model.borrow().clone())
            },
            model.clone(),
            w,
            cx,
        )
    });
    cx.simulate_resize(size(px(400.), px(600.)));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    let selected = [Theme::light().accent];
    assert!(paint(cx, &selected).is_empty());
    cx.simulate_keystrokes("tab down end");
    assert_eq!(*events.borrow(), ["key/0", "key/9999"]);
    model.borrow_mut().value = "key/9999".into();
    assert_eq!(paint(cx, &selected), [64.]);
    cx.simulate_keystrokes("down pageup");
    assert_eq!(*events.borrow(), ["key/0", "key/9999", "key/9996"]);
    click(cx, 16.);
    assert_eq!(events.borrow().last().unwrap(), "key/9997");
    let original = model.borrow().rows.clone();
    model.borrow_mut().rows = original.sorted_by(|a, b| {
        let key = |row: &Row| row.id[4..].parse::<usize>().unwrap();
        key(b).cmp(&key(a))
    });
    assert_eq!(paint(cx, &selected), [0.]);
    cx.simulate_keystrokes("down");
    assert_eq!(events.borrow().last().unwrap(), "key/9998");
    scroll(cx, 16., 32_000.);
    assert!(paint(cx, &selected).is_empty());
    click(cx, 16.);
    assert_eq!(events.borrow().last().unwrap(), "key/8999");
    model.borrow_mut().rows = rows([42, 9999]);
    assert_eq!(paint(cx, &selected), [32.]);
    cx.simulate_keystrokes("up");
    assert_eq!(events.borrow().last().unwrap(), "key/42");
    model.borrow_mut().rows = rows([12, 87]);
    assert!(paint(cx, &selected).is_empty());
    cx.simulate_keystrokes("home");
    assert_eq!(events.borrow().last().unwrap(), "key/12");
    model.borrow_mut().rows = Rows::default();
    assert!(paint(cx, &selected).is_empty());
    cx.simulate_keystrokes("end");
    click(cx, 16.);
    assert_eq!(events.borrow().last().unwrap(), "key/12");
}

#[test]
fn shared_snapshot_does_not_share_focus_scroll_or_palette() {
    let mut app = TestAppContext::single();
    app.update(init);
    let events = Rc::new(RefCell::new(Vec::new()));
    let record = |source| {
        let events = events.clone();
        Callback::new(move |id: String| events.borrow_mut().push(format!("{source}:{id}")))
    };
    let data = rows(0..100);
    let list = VirtualList::Props {
        disabled: false,
        label: String::new(),
        rows: data.clone(),
        height: 64.,
        value: "key/0".into(),
        on_change: record("list"),
    };
    let table = Table::Props::builder()
        .rows(data)
        .headers(vec!["Label".into(), "Number".into()])
        .value("key/0".into())
        .on_change(record("table"))
        .finish_props();
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, (list, table)| {
                let outer = Theme {
                    surface: 0x152A34,
                    ..Theme::dark()
                };
                rui::provide(outer, || {
                    div()
                        .flex()
                        .flex_col()
                        .child(rui::provide(Theme::light(), || {
                            scope.child(0, VirtualList::render, list)
                        }))
                        .child(scope.child(1, Table::render, table))
                        .into_any_element()
                })
            },
            (list, table),
            w,
            cx,
        )
    });
    cx.simulate_resize(size(px(400.), px(600.)));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    assert_eq!(paint(cx, &[Theme::light().accent]), [0.]);
    assert_eq!(paint(cx, &[Theme::dark().accent]), [96.]);
    cx.simulate_keystrokes("tab down tab pagedown");
    scroll(cx, 16., 640.);
    assert!(paint(cx, &[Theme::light().accent]).is_empty());
    assert_eq!(paint(cx, &[Theme::dark().accent]), [96.]);
    click(cx, 16.);
    click(cx, 144.);
    assert_eq!(
        *events.borrow(),
        ["list:key/1", "table:key/8", "list:key/20", "table:key/1"]
    );
}

#[test]
fn table_names_distinguish_identical_headers_and_rows() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, data: Rows| {
                let table = |label: &str| {
                    Table::Props::builder()
                        .label(label.into())
                        .rows(data.clone())
                        .headers(vec!["Label".into(), "Number".into()])
                        .value(String::new())
                        .on_change(Callback::new(|_| {}))
                        .height(64.)
                        .finish_props()
                };
                div()
                    .flex()
                    .flex_col()
                    .child(scope.child(0, Table::render, table("Pending")))
                    .child(scope.child(1, Table::render, table("Approved")))
                    .into_any_element()
            },
            rows(0..2),
            w,
            cx,
        )
    });
    cx.simulate_resize(size(px(400.), px(600.)));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let nodes = tree(cx);
    assert_eq!(nodes.matches("\"Table\"").count(), 2);
    assert!(nodes.contains("Pending") && nodes.contains("Approved"));
}

#[test]
fn singleton_and_partial_rows_respect_offset_clip_and_selection() {
    let mut app = TestAppContext::single();
    app.update(init);
    let events = Rc::new(RefCell::new(Vec::new()));
    let output = events.clone();
    let props = VirtualList::Props::builder()
        .rows(rows(0..10))
        .height(32.)
        .value("key/0".into())
        .on_change(Callback::new(move |id| output.borrow_mut().push(id)))
        .finish_props();
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, props| {
                div()
                    .pt(px(40.))
                    .child(VirtualList::render(scope, props))
                    .into_any_element()
            },
            props,
            w,
            cx,
        )
    });
    cx.simulate_resize(size(px(400.), px(150.)));
    cx.simulate_scale_factor_change(1.5);
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let options = |cx: &mut VisualTestContext| tree(cx).matches("\"ListBoxOption\"").count();
    assert_eq!(options(cx), 1);
    click(cx, 56.); // selected, no callback
    scroll(cx, 56., 16.);
    assert_eq!(options(cx), 2);
    click(cx, 38.);
    click(cx, 74.);
    click(cx, 48.); // selected half
    assert!(events.borrow().is_empty());
    click(cx, 64.);
    assert_eq!(*events.borrow(), ["key/1"]);
    scroll(cx, 56., -16.);
    assert_eq!(options(cx), 1);
    click(cx, 64.);
    assert_eq!(*events.borrow(), ["key/1"]);
}

#[test]
fn default_height_and_invalid_ids_do_not_mount_ambiguous_rows() {
    for (data, expected) in [
        (rows(0..0), 0),
        (rows(0..1), 1),
        (rows(0..100), 8),
        (rows((0..100).chain([0])), 0),
        (Rows::new([Row::new("", ["empty"])]), 0),
    ] {
        let mut app = TestAppContext::single();
        app.update(init);
        let props = VirtualList::Props::builder()
            .rows(data)
            .value(String::new())
            .on_change(Callback::new(|_| panic!("unexpected selection")))
            .finish_props();
        let (_, cx) =
            app.add_window_view(|w, cx| Root::mount_with(VirtualList::render, props, w, cx));
        cx.simulate_resize(size(px(400.), px(600.)));
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        assert_eq!(tree(cx).matches("\"ListBoxOption\"").count(), expected);
        if expected == 0 {
            click(cx, 16.);
            cx.simulate_keystrokes("down");
        }
    }
}
