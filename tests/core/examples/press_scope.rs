//! Raw GPUI cache correctness probe. "local" also requires passive cache hits.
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
    let local = match std::env::args().nth(1).as_deref() {
        Some("stock") => false,
        Some("local") => true,
        _ => panic!("expected stock or local"),
    };
    let stats = Rc::new(Counts::default());
    let mut app = TestAppContext::single();
    let (_root, cx) = app.add_window_view(|_, cx| {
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
    for (y, first) in [(12., true), (44., false), (12., true)] {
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
    }
    let passive = stats.idle.take();
    assert_eq!(passive == 0, local);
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
    println!("local={local} passive_builds={passive} focus_and_press=ok");
}
