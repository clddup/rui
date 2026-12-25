use gpui::{ScrollDelta, ScrollEvent, TestAppContext, div, point, prelude::*, px, size};
use rui::native::{Root, init};
use rui_kit::{BitmapData, Theme, VirtualRows};
use std::{cell::RefCell, rc::Rc};

#[test]
fn virtual_components_mount_visible_rows_and_receive_the_nearest_theme() {
    let mut app = TestAppContext::single();
    app.update(init);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = app.add_window_view(|window, cx| {
        Root::mount_with(
            |scope, seen: Rc<RefCell<Vec<usize>>>| {
                let source = VirtualRows::Source::new(
                    10_000,
                    |_, (index, seen): (usize, Rc<RefCell<Vec<usize>>>)| {
                        assert_eq!(Theme::current().surface, 0x123456);
                        seen.borrow_mut().push(index);
                        div()
                            .w_full()
                            .h(px(32.))
                            .child(index.to_string())
                            .into_any_element()
                    },
                    move |i| (i.to_string(), (i, seen.clone())),
                );
                let props = VirtualRows::Props::builder().source(source).finish_props();
                let theme = Theme {
                    surface: 0x123456,
                    ..Theme::dark()
                };
                let list = rui::provide(theme, || VirtualRows::render(scope, props));
                div().w_full().h(px(96.)).child(list).into_any_element()
            },
            seen.clone(),
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(400.), px(600.)));
    cx.run_until_parked();
    let draw = |cx: &mut gpui::VisualTestContext| {
        seen.borrow_mut().clear();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let mut visible = seen.borrow().clone();
        visible.sort_unstable();
        visible.dedup();
        visible
    };
    let start = draw(cx);
    assert!(
        start.contains(&0) && start.contains(&2) && start.len() <= 5,
        "{start:?}"
    );
    cx.simulate_event(ScrollEvent {
        position: point(px(32.), px(34.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(-160_000.))),
        ..Default::default()
    });
    cx.run_until_parked();
    let end = draw(cx);
    assert!(
        end.contains(&5000) && end.contains(&5002) && end.len() <= 5,
        "{end:?}"
    );
}

#[test]
fn bitmap_requires_exact_packed_pixel_size() {
    assert!(BitmapData::from_bgra(0, 1, vec![]).is_none());
    assert!(BitmapData::from_bgra(u32::MAX, u32::MAX, vec![]).is_none());
    assert!(BitmapData::from_bgra(1, 1, vec![1, 2, 3]).is_none());
    assert!(BitmapData::from_bgra(1, 1, vec![1, 2, 3, 255]).is_some());
}

#[test]
fn same_key_uses_latest_row_contents_and_listener() {
    use std::cell::Cell;
    let mut app = TestAppContext::single();
    app.update(init);
    let revision = Rc::new(Cell::new(1usize));
    let picked = Rc::new(Cell::new(0usize));
    let (_, cx) = app.add_window_view(|window, cx| {
        Root::mount_with(
            |scope, (revision, picked): (Rc<Cell<usize>>, Rc<Cell<usize>>)| {
                let version = revision.get();
                let source = VirtualRows::Source::new(
                    1,
                    |_, (version, picked): (usize, Rc<Cell<usize>>)| {
                        div()
                            .id("choose")
                            .w_full()
                            .h(px(32.))
                            .child(version.to_string())
                            .on_click(move |_, _, _| picked.set(version))
                            .into_any_element()
                    },
                    move |_| ("stable".into(), (version, picked.clone())),
                );
                let list = VirtualRows::render(
                    scope,
                    VirtualRows::Props::builder().source(source).finish_props(),
                );
                div().w_full().h(px(96.)).child(list).into_any_element()
            },
            (revision.clone(), picked.clone()),
            window,
            cx,
        )
    });
    cx.simulate_resize(size(px(400.), px(600.)));
    for expected in [1, 2, 3] {
        revision.set(expected);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.simulate_click(point(px(18.), px(16.)), gpui::Modifiers::none());
        cx.run_until_parked();
        assert_eq!(picked.get(), expected);
    }
}
