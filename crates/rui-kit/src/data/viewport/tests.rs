use super::*;
use crate::{Row, Rows, Table, VirtualList};
use gpui::{ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, size};
use rui::native::{Root, init};
use std::cell::{Cell, RefCell};

thread_local! {
    pub(super) static RENDERS: Cell<usize> = const { Cell::new(0) };
    pub(super) static PAINTED: Cell<usize> = const { Cell::new(0) };
    pub(super) static ITEMS: Cell<usize> = const { Cell::new(0) };
    pub(super) static EXPECT: Cell<Option<&'static str>> = const { Cell::new(None) };
}

struct Model {
    height: f32,
    rows: Rows,
    selected: String,
    theme: Theme,
    revision: usize,
    disabled: bool,
    headers: Option<Vec<String>>,
    event: Rc<RefCell<Option<(usize, String)>>>,
}

fn view(scope: &mut Scope<'_>, model: Rc<RefCell<Model>>) -> View {
    let model = model.borrow();
    let revision = model.revision;
    let event = model.event.clone();
    let on_change = Callback::new(move |id| *event.borrow_mut() = Some((revision, id)));
    rui::provide(model.theme, || {
        if let Some(headers) = &model.headers {
            Table::render(
                scope,
                Table::Props::builder()
                    .disabled(model.disabled)
                    .label(format!("Data {revision}"))
                    .rows(model.rows.clone())
                    .headers(headers.clone())
                    .value(model.selected.clone())
                    .height(model.height)
                    .on_change(on_change)
                    .finish_props(),
            )
        } else {
            VirtualList::render(
                scope,
                VirtualList::Props {
                    disabled: model.disabled,
                    label: format!("Data {revision}"),
                    rows: model.rows.clone(),
                    value: model.selected.clone(),
                    height: model.height,
                    on_change,
                },
            )
        }
    })
}

#[test]
fn fixed_height_scroll_builds_only_the_painted_band() {
    let rows = Rows::new((0..100_000).map(|i| Row::new(i.to_string(), ["record"])));
    let mut counts = Vec::new();
    for table in [false, true] {
        let mut app = TestAppContext::single();
        app.update(init);
        let model = Rc::new(RefCell::new(Model {
            height: 256.,
            rows: rows.clone(),
            selected: String::new(),
            theme: Theme::light(),
            revision: 0,
            disabled: false,
            headers: table.then(|| vec!["Key".into()]),
            event: Rc::default(),
        }));
        let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(view, model.clone(), w, cx));
        cx.simulate_resize(size(px(400.), px(320.)));
        cx.run_until_parked();
        RENDERS.set(0);
        ITEMS.set(0);
        PAINTED.set(0);
        let position = point(px(80.), px(if table { 48. } else { 16. }));
        for _ in 0..120 {
            cx.simulate_event(ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(0.), px(-32.))),
                ..Default::default()
            });
            cx.run_until_parked();
        }
        println!(
            "table={table} renders={} items={} painted={}",
            RENDERS.get(),
            ITEMS.get(),
            PAINTED.get()
        );
        assert_eq!(RENDERS.get(), 120);
        assert_eq!(PAINTED.get(), 120 * 8);
        counts.push(ITEMS.get());
        cx.simulate_click(position, Default::default());
        cx.run_until_parked();
        assert_eq!(model.borrow().event.take(), Some((0, "120".into())));
    }
    assert_eq!(counts, [960; 2]);
}

#[test]
fn offscreen_edits_replay_until_scrolled_into_view() {
    for table in [false, true] {
        let mut app = TestAppContext::single();
        app.update(init);
        let model = Rc::new(RefCell::new(Model {
            height: 96.,
            rows: Rows::new((0..10_000).map(|i| Row::new(format!("r{i:04}"), ["same"]))),
            selected: String::new(),
            theme: Theme::light(),
            revision: 0,
            disabled: false,
            headers: table.then(|| vec!["Key".into()]),
            event: Rc::default(),
        }));
        let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(view, model.clone(), w, cx));
        cx.simulate_resize(size(px(400.), px(300.)));
        cx.run_until_parked();
        let refresh = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
        };
        let pos = point(px(80.), px(if table { 48. } else { 16. }));
        let scroll = |cx: &mut VisualTestContext, rows: f32| {
            cx.simulate_event(ScrollEvent {
                position: pos,
                delta: ScrollDelta::Pixels(point(px(0.), px(-32. * rows))),
                ..Default::default()
            });
            cx.run_until_parked();
        };
        refresh(cx);
        RENDERS.set(0);
        for revision in 1..=100 {
            model.borrow_mut().revision = revision;
            assert!(
                model
                    .borrow_mut()
                    .rows
                    .replace(Row::new("r5000", [format!("v{revision}")]))
                    .unwrap()
            );
            refresh(cx);
        }
        assert_eq!(RENDERS.get(), 0);
        EXPECT.set(Some("v100"));
        scroll(cx, 5000.);
        assert_eq!(EXPECT.get(), None);
        cx.simulate_click(pos, Default::default());
        cx.run_until_parked();
        assert_eq!(model.borrow().event.take(), Some((100, "r5000".into())));

        // Unlike AX tests this exercises cached GPUI rows. The transition
        // renders uncached, and the following frame populates the cache.
        refresh(cx);
        for disabled in [true, false] {
            RENDERS.set(0);
            model.borrow_mut().disabled = disabled;
            refresh(cx);
            assert_eq!(RENDERS.get(), 1);
            refresh(cx);
            RENDERS.set(0);
            for _ in 0..5 {
                refresh(cx);
            }
            assert_eq!(RENDERS.get(), 0);
            cx.simulate_click(pos, Default::default());
            cx.run_until_parked();
            assert_eq!(
                model.borrow().event.take(),
                (!disabled).then(|| (100, "r5000".into()))
            );
        }

        // Only painted rows are dependencies, even when row zero changes.
        refresh(cx);
        RENDERS.set(0);
        model
            .borrow_mut()
            .rows
            .replace(Row::new("r2499", ["hidden"]))
            .unwrap();
        refresh(cx);
        assert_eq!(RENDERS.get(), 0);
        EXPECT.set(Some("bottom"));
        model
            .borrow_mut()
            .rows
            .replace(Row::new("r5002", ["bottom"]))
            .unwrap();
        refresh(cx);
        assert_eq!(RENDERS.get(), 1);
        assert_eq!(EXPECT.get(), None);
        refresh(cx);
        RENDERS.set(0);
        model
            .borrow_mut()
            .rows
            .replace(Row::new("r0000", ["measure"]))
            .unwrap();
        refresh(cx);
        assert_eq!(RENDERS.get(), 0);
        EXPECT.set(Some("measure"));
        scroll(cx, -5000.);
        assert_eq!(EXPECT.get(), None);
        cx.simulate_click(pos, Default::default());
        cx.run_until_parked();
        assert_eq!(model.borrow().event.take(), Some((100, "r0000".into())));

        // Move away from a selection and then select a different key at the
        // same index. Even identical visible rows must not swallow this scroll.
        model.borrow_mut().selected = "r5000".into();
        refresh(cx);
        scroll(cx, -5000.);
        refresh(cx);
        EXPECT.set(Some("arrived"));
        model.borrow_mut().rows = Rows::new((0..10_000).map(|i| {
            if i == 5000 {
                Row::new("new", ["arrived"])
            } else {
                Row::new(
                    format!("r{i:04}"),
                    [if i == 0 { "measure" } else { "same" }],
                )
            }
        }));
        model.borrow_mut().selected = "new".into();
        refresh(cx);
        assert_eq!(EXPECT.get(), None);

        // Fractional scroll leaves both the first and fourth rows clipped.
        model.borrow_mut().selected.clear();
        refresh(cx);
        scroll(cx, -10_000.);
        scroll(cx, 0.5);
        refresh(cx);
        EXPECT.set(Some("partial"));
        model
            .borrow_mut()
            .rows
            .replace(Row::new("r0003", ["partial"]))
            .unwrap();
        refresh(cx);
        assert_eq!(EXPECT.get(), None);
    }
}

#[test]
fn replay_tracks_only_displayed_columns_and_keeps_the_latest_snapshot() {
    for columns in [0, 1, 2] {
        let mut app = TestAppContext::single();
        app.update(init);
        let row = |revision: usize| {
            let mut cells = ["Name".into(), "Count".into(), "Detail".into()];
            cells[columns.max(1)] = format!("hidden-{revision}");
            Row::new("item", cells)
        };
        let model = Rc::new(RefCell::new(Model {
            height: 96.,
            rows: Rows::new([row(0)]),
            selected: String::new(),
            theme: Theme::light(),
            revision: 0,
            disabled: false,
            headers: (columns > 0).then(|| vec!["Key".into(); columns]),
            event: Rc::default(),
        }));
        let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(view, model.clone(), w, cx));
        cx.simulate_resize(size(px(400.), px(300.)));
        cx.run_until_parked();
        let refresh = |cx: &mut VisualTestContext| {
            RENDERS.set(0);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
            RENDERS.get()
        };
        refresh(cx);
        let original = Rc::downgrade(&model.borrow().rows.0.as_ref().unwrap().storage);
        for revision in 1..=100 {
            model.borrow_mut().revision = revision;
            assert!(model.borrow_mut().rows.replace(row(revision)).unwrap());
            assert_eq!(refresh(cx), 0, "columns={columns} revision={revision}");
        }
        assert!(original.upgrade().is_none(), "replay retained old rows");
        cx.simulate_click(
            point(px(80.), px(if columns == 0 { 16. } else { 48. })),
            Default::default(),
        );
        cx.run_until_parked();
        assert_eq!(model.borrow().event.take(), Some((100, "item".into())));
        if columns == 0 {
            continue;
        }

        // A changed last displayed cell and a newly exposed column must
        // independently invalidate the body.
        let mut edited = row(100);
        edited.cells[columns - 1] = "Changed".into();
        model.borrow_mut().rows.replace(edited).unwrap();
        assert_eq!(refresh(cx), 1);
        model
            .borrow_mut()
            .headers
            .as_mut()
            .unwrap()
            .push("Extra".into());
        assert_eq!(refresh(cx), 1);
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        refresh(cx);
        cx.update(|w, _| {
            let tree = w.debug_a11y_tree_json().unwrap();
            assert!(tree.contains("Changed") && tree.contains("hidden-100"));
        });
    }
}

#[test]
fn new_data_can_replay_equal_rows_but_not_different_click_targets() {
    for table in [false, true] {
        let mut app = TestAppContext::single();
        app.update(init);
        let rows = |id: &str| Rows::new([Row::new("first", ["a"]), Row::new(id, ["b"])]);
        let model = Rc::new(RefCell::new(Model {
            height: 96.,
            rows: rows("second"),
            selected: String::new(),
            theme: Theme::light(),
            revision: 0,
            disabled: false,
            headers: table.then(|| vec!["Key".into()]),
            event: Rc::default(),
        }));
        let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(view, model.clone(), w, cx));
        cx.simulate_resize(size(px(400.), px(300.)));
        cx.run_until_parked();
        for (revision, id, renders) in [(1, "second", 0), (2, "changed", 1)] {
            model.borrow_mut().rows = rows(id);
            model.borrow_mut().revision = revision;
            RENDERS.set(0);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
            assert_eq!(RENDERS.get(), renders);
            cx.simulate_click(
                point(px(80.), px(if table { 80. } else { 48. })),
                Default::default(),
            );
            cx.run_until_parked();
            assert_eq!(model.borrow().event.take(), Some((revision, id.to_owned())));
        }
    }
}

#[test]
fn repeated_parent_updates_reuse_only_the_body_and_keep_events_current() {
    for (table, lines) in [(true, 3), (false, 3), (true, 1), (false, 1)] {
        let mut app = TestAppContext::single();
        app.update(init);
        let model = Rc::new(RefCell::new(Model {
            height: ROW_HEIGHT * lines as f32,
            rows: Rows::new(
                (0..10000).map(|i| Row::new(format!("r{i:04}"), [format!("Item {i}")])),
            ),
            selected: String::new(),
            theme: Theme::light(),
            revision: 0,
            disabled: false,
            headers: table.then(|| vec!["Key".into()]),
            event: Rc::default(),
        }));
        let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(view, model.clone(), w, cx));
        cx.simulate_resize(size(px(400.), px(300.)));
        cx.run_until_parked();
        let refresh = |cx: &mut VisualTestContext| {
            RENDERS.set(0);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
            RENDERS.get()
        };
        let pos = point(px(80.), px(if table { 48. } else { 16. }));
        let click = |cx: &mut VisualTestContext, id: &str| {
            cx.simulate_click(pos, Default::default());
            cx.run_until_parked();
            let m = model.borrow();
            assert_eq!(m.event.take(), Some((m.revision, id.to_owned())));
        };
        refresh(cx);
        for revision in 1..=10 {
            model.borrow_mut().revision = revision;
            assert_eq!(refresh(cx), 0);
        }
        click(cx, "r0000");
        cx.simulate_event(ScrollEvent {
            position: pos,
            delta: ScrollDelta::Pixels(point(px(0.), px(-32.))),
            ..Default::default()
        });
        cx.run_until_parked();
        click(cx, "r0001");
        let sorted = model.borrow().rows.sorted_by(|a, b| b.id.cmp(&a.id));
        model.borrow_mut().rows = sorted;
        assert_eq!(refresh(cx), 1);
        click(cx, "r9998");
        let edit = |id: &str, label: &str| {
            model
                .borrow_mut()
                .rows
                .replace(Row::new(id, [label]))
                .unwrap()
        };
        assert!(edit("r9998", "Edited"));
        assert_eq!(refresh(cx), 1);
        click(cx, "r9998");
        assert!(!edit("r9998", "Edited"));
        assert_eq!(refresh(cx), 0);
        model.borrow_mut().selected = "r0000".to_owned();
        assert_eq!(refresh(cx), 1);
        assert!(edit("r0000", "New label"));
        assert_eq!(refresh(cx), 1);
        model.borrow_mut().theme.accent = 0x342165;
        assert_eq!(refresh(cx), 1);
        cx.update(|w, _| {
            assert!(
                w.painted_quads()
                    .iter()
                    .any(|q| q.background == rgb(0x342165).into())
            )
        });
        refresh(cx);
        assert_eq!(refresh(cx), 0);
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        for _ in 0..3 {
            assert_eq!(refresh(cx), 1);
            cx.update(|w, _| {
                let tree = w.debug_a11y_tree_json().unwrap();
                assert!(tree.contains("Data 10"));
                assert!(tree.contains("New label"));
                if table {
                    assert!(tree.contains("Key"));
                    assert_eq!(tree.matches("\"Cell\"").count(), lines);
                }
            });
        }
    }
}
