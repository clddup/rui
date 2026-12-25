//! Simulated GPUI input to the paint callback for the new revision.
//! No allocator instrumentation, OS event delivery, GPU or presentation.
use gpui::{Modifiers, TestAppContext, canvas, div, point, prelude::*, px, size};
use rui::{
    Store,
    native::{Root, Scope, View},
};
use rui_core_probe::{
    ButtonTarget, ClickTarget,
    cache::{self, Input},
};
use std::{cell::Cell, rc::Rc, time::Instant};

struct Model {
    mode: String,
    rows: Rc<Input>,
    value: Store<u32>,
    painted: Cell<(u32, Instant)>,
    builds: Cell<usize>,
}

fn host(scope: &mut Scope, model: Rc<Model>) -> View {
    let value = model.value.select(|v| *v);
    model.rows.value.set(value);
    let store = model.value.clone();
    let trigger = if matches!(model.mode.as_str(), "button" | "switch") {
        scope.child(
            1,
            ButtonTarget::render,
            ButtonTarget::Props {
                on_click: rui::Callback::new(move |()| store.set(value + 1)),
            },
        )
    } else if model.mode == "template" {
        scope.child(
            1,
            ClickTarget::render,
            ClickTarget::Props {
                on_click: rui::Callback::new(move |()| store.set(value + 1)),
            },
        )
    } else {
        div()
            .id("advance")
            .w_full()
            .h(px(24.))
            .on_click(move |_, _, _| store.set(value + 1))
            .into_any_element()
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(trigger)
        .child(cache::render(scope, model.rows.clone()))
        .child(
            canvas(
                |_, _, _| (),
                move |_, (), _, _| {
                    // A mouse-down may repaint the old revision before the
                    // click handler publishes. Check each paint separately.
                    let built = cache::take_builds();
                    model.builds.update(|n| n + built.count);
                    if model.painted.get().0 != value {
                        assert_eq!(built.value, value);
                        model.painted.set((value, Instant::now()));
                    }
                },
            )
            .size(px(1.)),
        )
        .into_any_element()
}

fn main() {
    let mode = std::env::args()
        .nth(1)
        .expect("template | click | button | switch | publish");
    assert!(matches!(
        mode.as_str(),
        "template" | "click" | "button" | "switch" | "publish"
    ));
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let model = Rc::new(Model {
        mode: mode.clone(),
        rows: Rc::new(Input {
            count: 64,
            depth: 3,
            ..Default::default()
        }),
        value: Store::new(0),
        painted: Cell::new((0, Instant::now())),
        builds: Cell::new(0),
    });
    let (_root, cx) = app.add_window_view(|w, cx| Root::mount_with(host, model.clone(), w, cx));
    cx.simulate_resize(size(px(400.), px(1400.)));
    cx.run_until_parked();
    let mut samples = Vec::with_capacity(300);
    #[cfg(feature = "binding-probe")]
    let mut last_focus = None;
    for i in 1..=330 {
        if i == 31 {
            model.builds.set(0);
            model.rows.roots.set(0);
            #[cfg(feature = "binding-probe")]
            rui::__private::take_boundary_paints();
        }
        let start = Instant::now();
        if mode != "publish" {
            let x = if mode == "switch" && i % 2 == 0 {
                110.
            } else {
                10.
            };
            cx.simulate_click(point(px(x), px(10.)), Modifiers::none());
        } else {
            model.value.set(i);
        }
        cx.run_until_parked();
        let (value, end) = model.painted.get();
        assert_eq!(value, i);
        #[cfg(feature = "binding-probe")]
        if matches!(mode.as_str(), "button" | "switch") {
            let focus = cx.update(|w, cx| w.focused(cx)).expect("focused button");
            if let Some(previous) = last_focus.replace(focus.clone()) {
                assert_eq!(previous == focus, mode == "button", "focus at click {i}");
            }
        }
        if i > 30 {
            samples.push(end.duration_since(start).as_micros());
        }
    }
    samples.sort_unstable();
    #[cfg(feature = "binding-probe")]
    println!("instrumented: do not use timings for comparison");
    println!(
        "mode={mode} p50_us={} p95_us={} roots={} children={}",
        samples[149],
        samples[284],
        model.rows.roots.get(),
        model.builds.get()
    );
    #[cfg(feature = "binding-probe")]
    println!("paints={:?}", rui::__private::take_boundary_paints());
    app.quit();
}
