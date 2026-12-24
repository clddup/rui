use super::*;
use crate::Projection;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use rui::native::{Root, init};

fn send(cx: &mut VisualTestContext, op: Action) -> Trace {
    let cb = callback();
    sample();
    cx.update(|_, cx| cb.emit(op, cx));
    cx.run_until_parked();
    sample()
}

fn click(cx: &mut VisualTestContext) -> Trace {
    sample();
    cx.simulate_click(point(px(15.), px(70.)), Modifiers::none());
    cx.run_until_parked();
    sample()
}

#[test]
fn projected_actions_refresh_captures_and_keep_effects() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(Projection::render, w, cx));
    cx.run_until_parked();
    assert_eq!(sample().displayed, (0, 0));
    for op in [Action::Noise, Action::Switch, Action::Left] {
        let stats = send(cx, op);
        assert_eq!(
            (stats.projections, stats.calculations, stats.builds),
            (1, 0, 0),
            "{op:?}"
        );
    }
    assert_eq!(send(cx, Action::Tick).displayed, (1, 0));
    let stats = send(cx, Action::Right);
    assert_eq!(stats.displayed, (1, 1));
    assert_eq!(stats.calculations, 1);
    assert!(send(cx, Action::Retarget).builds > 0);
    assert_eq!(send(cx, Action::Invoke).target, 37);
    assert_eq!(send(cx, Action::Load).displayed, (1, 100));
    let stats = send(cx, Action::Load);
    assert_eq!((stats.applied, stats.builds), (2, 0));
    assert_eq!(send(cx, Action::Edit).first, "changed");
    assert_eq!(send(cx, Action::Edit).builds, 0);
    let stats = send(cx, Action::Sort);
    assert!(stats.builds > 0);
    assert_eq!(
        (stats.first.as_str(), stats.selected.as_str()),
        ("changed", "0")
    );
}

#[test]
fn retained_child_receives_local_and_store_updates_and_forgets_unmounted_state() {
    let mut app = TestAppContext::single();
    app.update(init);
    let p = Projection::Props::default();
    let source = p.source.clone();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(Projection::render, p, w, cx));
    cx.run_until_parked();
    assert_eq!(sample().child, (0, 0, 0));
    for _ in 0..5 {
        let stats = send(cx, Action::Left);
        assert!(stats.builds > 0);
        assert_eq!(stats.items, 0, "{stats:?}");
    }
    assert_eq!(click(cx).child, (1, 0, 0));
    source.set(25);
    cx.run_until_parked();
    assert_eq!(sample().child, (1, 25, 0));
    assert_eq!(send(cx, Action::Tick).items, 6);
    assert_eq!(send(cx, Action::Theme).child, (0, 25, 42));
    assert_eq!(send(cx, Action::Theme).child, (0, 25, 0));
    assert_eq!(click(cx).child, (1, 25, 0));
    send(cx, Action::Toggle);
    source.set(38);
    cx.run_until_parked();
    assert_eq!(sample().builds, 0);
    assert_eq!(send(cx, Action::Toggle).child, (0, 38, 0));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    assert!(send(cx, Action::Left).items > 0);
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(
            window
                .debug_a11y_tree_json()
                .unwrap()
                .contains("local 0 · source 38 · context 0")
        );
    });
}

#[test]
fn cancelled_and_superseded_jobs_cannot_publish_and_old_targets_are_weak() {
    let mut app = TestAppContext::single();
    app.update(init);
    let _anchor = app.open_window(gpui::size(px(300.), px(400.)), |_, _| gpui::Empty);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(Projection::render, w, cx));
    cx.run_until_parked();
    let take_job = || crate::PENDING.with_borrow_mut(|v| v.pop().unwrap());
    send(cx, Action::Switch);
    send(cx, Action::Wait);
    let cancelled = take_job();
    send(cx, Action::Cancel);
    let _ = cancelled.send(600);
    cx.run_until_parked();
    assert_eq!(sample().applied, 0);
    send(cx, Action::Wait);
    let old = take_job();
    send(cx, Action::Wait);
    let new = take_job();
    let _ = old.send(601);
    new.send(602).unwrap();
    cx.run_until_parked();
    let trace = sample();
    assert_eq!((trace.applied, trace.displayed), (1, (0, 602)));
    let stale = callback();
    send(cx, Action::Wait);
    let pending = take_job();
    cx.update(|w, _| w.remove_window());
    cx.run_until_parked();
    let _ = pending.send(603);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(Projection::render, w, cx));
    cx.run_until_parked();
    sample();
    cx.update(|_, cx| stale.emit(Action::Tick, cx));
    cx.run_until_parked();
    let trace = sample();
    assert_eq!(
        (trace.displayed, trace.projections, trace.applied),
        ((0, 0), 0, 1)
    );
}

#[test]
fn retained_height_repositions_siblings_without_remounting_or_stale_hits() {
    use crate::ProjectionRows;
    use gpui::{div, prelude::*};
    use rui::native::{Scope, View};
    use std::{cell::Cell, num::NonZeroU16, rc::Rc};

    #[derive(Clone)]
    struct Layout {
        height: Rc<Cell<NonZeroU16>>,
        source: rui::Store<usize>,
        hits: Rc<Cell<usize>>,
    }
    fn host(scope: &mut Scope, layout: Layout) -> View {
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(scope.child(
                1,
                ProjectionRows::render,
                ProjectionRows::Props {
                    source: layout.source,
                    count: 3,
                    height: layout.height.get(),
                },
            ))
            .child(
                div()
                    .id("below")
                    .w_full()
                    .h(px(32.))
                    .on_click(move |_, _, _| layout.hits.update(|v| v + 1)),
            )
            .into_any_element()
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let layout = Layout {
        height: Rc::new(Cell::new(NonZeroU16::new(100).unwrap())),
        source: rui::Store::new(7),
        hits: Rc::default(),
    };
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(host, layout.clone(), w, cx));
    cx.simulate_resize(gpui::size(px(400.), px(360.)));
    cx.run_until_parked();
    let hit = |cx: &mut VisualTestContext, y| {
        cx.simulate_click(point(px(12.), px(y)), Modifiers::none());
        cx.run_until_parked();
    };
    hit(cx, 12.);
    assert_eq!(sample().child, (1, 7, 0));
    hit(cx, 112.);
    assert_eq!(layout.hits.get(), 1);
    let refresh = |cx: &mut VisualTestContext| {
        sample();
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        sample()
    };
    for (old, new) in [(100u16, 180), (180, 100)] {
        layout.height.set(NonZeroU16::new(new).unwrap());
        assert_eq!(refresh(cx).items, 3);
        refresh(cx);
        assert_eq!(refresh(cx).items, 0);
        let hits = layout.hits.get();
        hit(cx, f32::from(old) + 12.);
        assert_eq!(layout.hits.get(), hits);
        hit(cx, f32::from(new) + 12.);
        assert_eq!(layout.hits.get(), hits + 1);
        layout.source.set(new as usize);
        cx.run_until_parked();
        assert_eq!(sample().child, (1, new as usize, 0));
    }
}

#[test]
fn comparable_theme_change_keeps_local_state_and_keyboard_focus_at_the_same_site() {
    use crate::ProjectionRows;
    use rui::native::{Scope, View};
    use std::{cell::Cell, rc::Rc};
    type Inputs = (Rc<Cell<usize>>, rui::Store<usize>);
    fn host(scope: &mut Scope, (theme, source): Inputs) -> View {
        rui::provide_eq(theme.get(), || {
            scope.child(
                1,
                ProjectionRows::render,
                ProjectionRows::Props {
                    source,
                    count: 3,
                    height: std::num::NonZeroU16::new(160).unwrap(),
                },
            )
        })
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let theme = Rc::new(Cell::new(2));
    let (root, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(host, (theme.clone(), rui::Store::new(7)), w, cx)
    });
    cx.run_until_parked();
    cx.simulate_click(point(px(12.), px(12.)), Modifiers::none());
    cx.run_until_parked();
    assert_eq!(sample().child, (1, 7, 2));
    cx.update(|w, cx| w.focus_next(cx));
    cx.run_until_parked();
    let focus = cx.update(|w, cx| w.focused(cx).expect("button focus"));
    for t in [2, 3, 3, 2] {
        theme.set(t);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        assert_eq!(sample().child, (1, 7, t));
        cx.update(|w, cx| assert!(focus.is_focused(w) && w.focused(cx).is_some()));
    }
}
