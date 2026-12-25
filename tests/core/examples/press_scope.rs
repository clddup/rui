//! Raw GPUI cache correctness probe. "press" keeps full focus invalidation,
//! while "local" also requires passive cache hits across focus transitions.
use gpui::{
    Context, Entity, FocusHandle, KeyUpEvent, Keystroke, Modifiers, MouseButton, Render,
    StyleRefinement, TestAppContext, Window, canvas, div, point, prelude::*, px, rgb,
};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
struct Counts {
    hits: Cell<usize>,
    idle: Cell<usize>,
    notified: Cell<usize>,
    render_focus: Cell<bool>,
    paint_focus: Cell<bool>,
}

enum Part {
    Button(FocusHandle),
    RenderReader(FocusHandle),
    PaintReader(FocusHandle),
    Passive,
    Nested(Entity<Row>),
}
struct Row(Part, Rc<Counts>);

fn frame() -> StyleRefinement {
    StyleRefinement::default()
        .w_full()
        .h(px(32.))
        .flex_shrink_0()
}

impl Render for Row {
    fn render(&mut self, w: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let stats = self.1.clone();
        let row = div().size_full();
        match &self.0 {
            Part::Button(handle) => row
                .id("button")
                .track_focus(handle)
                .bg(rgb(0x123456))
                .active(|s| s.bg(rgb(0x654321)))
                .on_click(move |_, _, _| stats.hits.update(|n| n + 1))
                .into_any_element(),
            Part::RenderReader(handle) => {
                stats.render_focus.set(handle.is_focused(w));
                row.into_any_element()
            }
            Part::PaintReader(handle) => {
                let handle = handle.clone();
                canvas(
                    |_, _, _| (),
                    move |_, _, w, _| {
                        stats.paint_focus.set(handle.is_focused(w));
                    },
                )
                .size_full()
                .into_any_element()
            }
            Part::Passive => {
                stats.idle.update(|n| n + 1);
                row.into_any_element()
            }
            Part::Nested(child) => row.child(child.clone().cached(frame())).into_any_element(),
        }
    }
}

struct Host(Vec<Entity<Row>>);

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(self.0.iter().map(|row| row.clone().cached(frame())))
    }
}

fn main() {
    let mode = std::env::args().nth(1).expect("stock | press | local");
    let expected = match mode.as_str() {
        "stock" => [4, 4, 4],
        "press" => [0, 1, 1],
        "local" => [0, 0, 0],
        _ => panic!("expected stock, press or local"),
    };
    let stats = Rc::new(Counts::default());
    let mut app = TestAppContext::single();
    let (root, cx) = app.add_window_view(|_, cx| {
        let a = cx.focus_handle();
        let b = cx.focus_handle();
        let reader = cx.new(|_| Row(Part::PaintReader(a.clone()), stats.clone()));
        Host(
            [
                Part::Button(a.clone()),
                Part::Button(b),
                Part::RenderReader(a),
                Part::Nested(reader),
                Part::Passive,
            ]
            .into_iter()
            .map(|part| {
                let row = cx.new(|_| Row(part, stats.clone()));
                let counters = stats.clone();
                cx.observe(&row, move |_, _, _| counters.notified.update(|n| n + 1))
                    .detach();
                row
            })
            .collect(),
        )
    });
    cx.run_until_parked();
    let pos = |y| point(px(12.), px(y));
    let mods = Modifiers::none();
    let check_focus = |expected| {
        assert_eq!(stats.render_focus.get(), expected, "render focus");
        assert_eq!(stats.paint_focus.get(), expected, "nested paint focus");
    };
    cx.simulate_click(pos(12.), mods);
    check_focus(true);
    stats.idle.set(0);
    let mut passive = 0;
    for ((y, first), count) in [(12., true), (44., false), (12., true)]
        .into_iter()
        .zip(expected)
    {
        let before = stats.hits.get();
        cx.simulate_mouse_down(pos(y), MouseButton::Left, mods);
        check_focus(first);
        cx.update(|w, _| {
            assert!(
                w.painted_quads()
                    .iter()
                    .any(|q| q.background == rgb(0x654321).into())
            )
        });
        cx.simulate_mouse_up(pos(120.), MouseButton::Left, mods);
        cx.update(|w, _| {
            assert!(
                !w.painted_quads()
                    .iter()
                    .any(|q| q.background == rgb(0x654321).into())
            )
        });
        assert_eq!(stats.hits.get(), before);
        cx.simulate_click(pos(y), mods);
        assert_eq!(stats.hits.get(), before + 1);
        let builds = stats.idle.take();
        assert_eq!(builds, count, "passive builds at y={y} in {mode}");
        passive += builds;
    }
    assert_eq!(stats.notified.get(), 0);
    cx.update(|w, _| w.refresh());
    cx.run_until_parked();
    assert!(stats.idle.take() > 0);
    cx.simulate_keystrokes("space");
    cx.simulate_click(pos(44.), mods);
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse("space").unwrap(),
    });
    assert_eq!(stats.hits.get(), 5);
    check_focus(false);
    cx.simulate_click(pos(12.), mods);
    check_focus(true);
    cx.update(|w, cx| w.blur(cx));
    cx.run_until_parked();
    check_focus(false);

    // Same entities in two windows: a press is window-local, not a model
    // notification. Each window must clear only its own pressed pixels.
    let first = cx.window_handle();
    let (_, other) = app.add_window_view(|_, cx| Host(root.read(cx).0.clone()));
    let second = other.window_handle();
    let first = &mut gpui::VisualTestContext::from_window(first, &app);
    let second = &mut gpui::VisualTestContext::from_window(second, &app);
    let pressed = |cx: &mut gpui::VisualTestContext| {
        cx.update(|w, _| {
            w.painted_quads()
                .iter()
                .any(|q| q.background == rgb(0x654321).into())
        })
    };
    let before = stats.hits.get();
    first.simulate_mouse_down(pos(12.), MouseButton::Left, mods);
    assert!(pressed(first) && !pressed(second));
    second.simulate_mouse_down(pos(44.), MouseButton::Left, mods);
    assert!(pressed(first) && pressed(second));
    first.simulate_mouse_up(pos(120.), MouseButton::Left, mods);
    assert!(!pressed(first) && pressed(second));
    second.simulate_mouse_up(pos(44.), MouseButton::Left, mods);
    assert!(!pressed(first) && !pressed(second));
    assert_eq!(stats.hits.get(), before + 1);
    assert_eq!(stats.notified.get(), 0);

    // Keep stock full invalidation while accessibility is active, even
    // without a focus transition.
    second.simulate_accessibility_activation();
    second.run_until_parked();
    second.update(|w, _| assert!(w.is_a11y_active()));
    stats.idle.set(0);
    second.simulate_click(pos(44.), mods);
    assert_eq!(stats.hits.get(), before + 2);
    assert!(stats.idle.get() >= 2);

    // Two paths to a single entity in ONE dispatch tree are ambiguous.
    // Replaying the wrong path would leave the first button stuck down.
    let shared = Rc::new(Counts::default());
    let (_, duplicate) = app.add_window_view(|_, cx| {
        let handle = cx.focus_handle();
        let button = cx.new(|_| Row(Part::Button(handle), shared.clone()));
        Host(vec![
            cx.new(|_| Row(Part::Nested(button.clone()), shared.clone())),
            cx.new(|_| Row(Part::Nested(button), shared.clone())),
            cx.new(|_| Row(Part::Passive, shared.clone())),
        ])
    });
    duplicate.run_until_parked();
    duplicate.simulate_click(pos(12.), mods);
    shared.idle.set(0);
    duplicate.simulate_mouse_down(pos(12.), MouseButton::Left, mods);
    assert!(pressed(duplicate));
    duplicate.simulate_mouse_up(pos(12.), MouseButton::Left, mods);
    assert!(!pressed(duplicate));
    assert_eq!(shared.hits.get(), 2);
    assert!(shared.idle.get() >= 2);
    println!("mode={mode} passive_builds={passive} focus_and_press=ok");
}
