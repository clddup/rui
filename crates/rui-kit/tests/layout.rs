use gpui::{MouseButton, TestAppContext, VisualTestContext, div, point, prelude::*, px, rgb, size};
use rui::{
    Children,
    native::{Root, Scope, View, init},
};
use rui_kit::{Separator, SplitPane, Theme};

use rui::Callback;
use rui_kit::{Row, Rows, Table};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

type TableLog = Rc<RefCell<Vec<Table::Sort>>>;
fn table(scope: &mut Scope<'_>, (log, disabled): (TableLog, Rc<Cell<bool>>)) -> View {
    let rows = Rows::new((0..1000).map(|i| Row::new(i.to_string(), ["Row", "Folder", "File"])));
    scope.child(
        0,
        Table::render,
        Table::Props::builder()
            .rows(rows)
            .value("0".into())
            .headers(vec!["Name".into(), "Kind".into(), "Location".into()])
            .resizable(true)
            .disabled(disabled.get())
            .on_change(Callback::new(|_| panic!("unexpected row selection")))
            .on_sort(Callback::new(move |sort| log.borrow_mut().push(sort)))
            .finish_props(),
    )
}

#[test]
fn table_rules_follow_scale_and_available_width_without_covering_selection() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(table, (TableLog::default(), Rc::default()), w, cx)
    });
    cx.update(|w, _| w.activate_window());
    for (width, scale, border) in [
        (600., 2., true),
        (600., 1.5, false),
        (45., 2., false),
        (600., 1., true),
    ] {
        cx.simulate_resize(size(px(width), px(400.)));
        cx.simulate_scale_factor_change(scale);
        draw(cx);
        cx.update(|w, _| {
            let mut rules = Vec::new();
            for q in w.painted_quads() {
                if q.background != rgb(Theme::light().edge).into() {
                    continue;
                }
                let visible = q.bounds.intersect(&q.content_mask.bounds);
                let y = visible.origin.y.0 / scale;
                assert_ne!(y, 32., "selected first row must have no divider");
                if y == 64. {
                    // A GPUI solid border uses a masked full-cell quad.
                    assert_eq!(
                        q.bounds.size.width.0 > 2. * scale,
                        border,
                        "{width} at {scale}"
                    );
                    rules.push(visible.origin.x.0 + visible.size.width.0);
                }
            }
            rules.sort_by(f32::total_cmp);
            let column = width * scale / 3.;
            assert_eq!(rules, [column, 2. * column]);
        });
    }
    // At 1.75x an individual one-pixel column can occupy either
    // one or two device pixels. Compare with the actual header on both
    // the first draw and the deferred measurement correction.
    for scale in [1.75, 2.] {
        cx.simulate_scale_factor_change(scale);
        draw(cx);
        for width in [3., 600.] {
            cx.simulate_resize(size(px(width), px(400.)));
            for _ in 0..2 {
                cx.update(|w, cx| {
                    w.refresh();
                    w.draw(cx).clear(cx);
                    let lines = |y| {
                        let mut edges = w
                            .painted_quads()
                            .into_iter()
                            .filter(|q| q.background == rgb(Theme::light().edge).into())
                            .map(|q| q.bounds.intersect(&q.content_mask.bounds))
                            .filter(|line| line.origin.y.0 == y)
                            .map(|line| (line.origin.x.0, line.size.width.0))
                            .collect::<Vec<_>>();
                        edges.sort_by(|a, b| a.0.total_cmp(&b.0));
                        edges
                    };
                    let header = lines(0.);
                    assert_eq!(header.len(), 2);
                    assert_eq!(lines(64. * scale), header);
                });
                cx.run_until_parked();
            }
        }
    }
}

#[test]
fn resizing_columns_changes_only_the_adjacent_pair_without_sorting() {
    let mut app = TestAppContext::single();
    app.update(init);
    let log = TableLog::default();
    let events = log.clone();
    let disabled = Rc::new(Cell::new(false));
    let (_, cx) =
        app.add_window_view(|w, cx| Root::mount_with(table, (events, disabled.clone()), w, cx));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.simulate_resize(size(px(600.), px(400.)));
    draw(cx);
    let check = |cx: &mut VisualTestContext, a, b| {
        let tree = cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
        for width in [a, b] {
            assert!(
                tree.contains(&format!("\"{width} px\"")),
                "expected {width}"
            );
        }
        cx.update(|w, _| {
            let scale = w.scale_factor();
            for x in [a, a + b] {
                let lines = w
                    .painted_quads()
                    .into_iter()
                    .filter(|q| {
                        // GPUI paints a solid border as a masked rectangle.
                        let line = q.bounds.intersect(&q.content_mask.bounds);
                        line.size.width.0 == scale && line.origin.x.0 == (x - 1) as f32 * scale
                    })
                    .map(|q| q.bounds.origin.y.0)
                    .collect::<Vec<_>>();
                assert!(
                    lines.contains(&0.) && lines.iter().any(|y| *y > 32. * scale),
                    "missing header/body rule at {x}: {lines:?}"
                );
            }
        });
    };
    check(cx, 200, 200);
    drag(cx, (199., 12.), (272., 12.));
    check(cx, 272, 128);
    disabled.set(true);
    cx.update(|w, _| w.refresh());
    draw(cx);
    assert!(!cx.update(|w, _| w.debug_a11y_tree_json().unwrap().contains("Splitter")));
    drag(cx, (271., 12.), (180., 12.));
    disabled.set(false);
    cx.update(|w, _| w.refresh());
    draw(cx);
    check(cx, 272, 128);
    drag(cx, (399., 12.), (301., 12.));
    check(cx, 272, 64);
    assert!(log.borrow().is_empty());
    cx.simulate_click(point(px(450.), px(16.)), Default::default());
    draw(cx);
    assert_eq!(*log.borrow(), [Table::Sort::Ascending(2)]);
    cx.simulate_keystrokes("shift-tab right");
    draw(cx);
    check(cx, 272, 72);
    assert_eq!(log.borrow().len(), 1);
    cx.simulate_event(gpui::ScrollEvent {
        position: point(px(100.), px(120.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-1600.))),
        ..Default::default()
    });
    draw(cx);
    check(cx, 272, 72);
    cx.simulate_resize(size(px(45.), px(400.)));
    cx.run_until_parked();
    check(cx, 15, 15);
    cx.simulate_resize(size(px(600.), px(400.)));
    cx.run_until_parked();
    check(cx, 272, 72);
}

#[test]
fn fractional_minima_at_the_exact_window_limit_do_not_invert_bounds() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, ()| {
                scope.child(
                    0,
                    SplitPane::render,
                    SplitPane::Props::builder()
                        .label("detail".into())
                        .min_first(10.2)
                        .min_second(189.8)
                        .first(paint(0x112233))
                        .children(paint(0x223344))
                        .finish_props(),
                )
            },
            (),
            w,
            cx,
        )
    });
    cx.simulate_resize(size(px(200.), px(300.)));
    cx.run_until_parked();
}

fn paint(color: u32) -> Children {
    let mut children = Children::default();
    children.push(div().size_full().bg(rgb(color)).into_any_element());
    children
}
fn panes(scope: &mut Scope<'_>, vertical: bool) -> View {
    let mut split = |site, color| {
        scope.child(
            site,
            SplitPane::render,
            SplitPane::Props::builder()
                .label(format!("Section {site}"))
                .first(paint(color))
                .children(paint(0xabcdef))
                .initial(180.)
                .min_first(80.)
                .min_second(120.)
                .vertical(vertical)
                .finish_props(),
        )
    };
    let a = split(1, 0x112233);
    let b = split(2, 0x223344);
    let separator = scope.child(3, Separator::render, Separator::Props { vertical });
    let pane = |child| div().flex_1().min_h_0().min_w_0().child(child);
    div()
        .flex()
        .size_full()
        .when(!vertical, |root| root.flex_col())
        .child(pane(a))
        .child(separator)
        .child(pane(b))
        .into_any_element()
}
fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}
fn drag(cx: &mut VisualTestContext, from: (f32, f32), to: (f32, f32)) {
    let start = point(px(from.0), px(from.1));
    let end = point(px(to.0), px(to.1));
    cx.simulate_mouse_down(start, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Default::default());
    draw(cx);
    cx.simulate_mouse_up(end, MouseButton::Left, Default::default());
    draw(cx);
}
#[test]
fn splitters_isolate_drags_and_keep_preferences_across_window_constraints() {
    for vertical in [false, true] {
        let mut app = TestAppContext::single();
        app.update(init);
        let (_, cx) = app.add_window_view(move |w, cx| Root::mount_with(panes, vertical, w, cx));
        cx.update(|w, _| w.activate_window());
        let resize = |cx: &mut VisualTestContext, extent| {
            cx.simulate_resize(if vertical {
                size(px(301.), px(extent))
            } else {
                size(px(extent), px(301.))
            });
            cx.run_until_parked();
        };
        let dimensions = |cx: &mut VisualTestContext, first, second| {
            cx.update(|w, _| {
                for (color, expected) in [
                    (0x112233, first),
                    (0x223344, second),
                    (Theme::light().edge, 1.),
                ] {
                    assert!(
                        w.painted_quads().iter().any(|q| {
                            let extent = if vertical ^ (expected == 1.) {
                                q.bounds.size.height.0
                            } else {
                                q.bounds.size.width.0
                            };
                            q.background == rgb(color).into()
                                && extent == w.scale_factor() * expected
                        }),
                        "{vertical}: expected {color:x} {expected}"
                    );
                }
            })
        };
        let at = |v| if vertical { (60., v) } else { (v, 60.) };
        resize(cx, 480.);
        dimensions(cx, 180., 180.);
        cx.simulate_keystrokes(if vertical { "tab down" } else { "tab right" });
        draw(cx);
        dimensions(cx, 188., 180.);
        drag(cx, at(187.), at(260.));
        dimensions(cx, 260., 180.);
        resize(cx, 300.);
        dimensions(cx, 180., 180.);
        resize(cx, 100.);
        dimensions(cx, 40., 40.);
        resize(cx, 480.);
        dimensions(cx, 260., 180.);
        drag(cx, at(259.), at(14.));
        dimensions(cx, 80., 180.);
        drag(cx, at(79.), at(460.));
        dimensions(cx, 360., 180.);
    }
}
