//! A visible native window with scripted GPUI input, not OS input or a latency test.
use gpui::{
    App, Bounds, MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput, WindowBounds,
    WindowOptions, point, prelude::*, px, size,
};
use rui::native::Root;
use rui_core_probe::{ClickScreen, cache::take_builds};
use std::{cell::Cell, rc::Rc, time::Duration};

fn main() {
    let pass = Rc::new(Cell::new(false));
    let result = pass.clone();
    gpui_platform::application().run(move |cx| run(cx, result));
    assert!(pass.get());
}

fn run(cx: &mut App, result: Rc<Cell<bool>>) {
    rui::native::init(cx);
    let stats = ClickScreen::Props::default();
    let props = stats.clone();
    let bounds = Bounds::centered(None, size(px(320.), px(320.)), cx);
    let pending = cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |w, cx| {
            w.set_window_title("Rui · click replay");
            cx.new(|cx| Root::mount_with(ClickScreen::render, props, w, cx))
        },
    );
    cx.spawn(async move |cx| {
        let handle = pending.await.unwrap();
        let executor = cx.background_executor().clone();
        let wait = |ms| executor.timer(Duration::from_millis(ms));
        cx.update(|cx| cx.activate(true));
        handle.update(cx, |_, w, _| w.activate_window()).unwrap();
        for _ in 0..50 {
            wait(100).await;
            if stats.renders.get() > 0
                && handle
                    .update(cx, |_, w, _| w.is_visible() && w.is_window_active())
                    .unwrap_or(false)
            {
                break;
            }
        }
        handle.update(cx, |_, w, cx| w.focus_next(cx)).unwrap();
        wait(200).await;
        let focus = handle.update(cx, |_, w, cx| w.focused(cx)).unwrap();
        let valid = |cx: &mut gpui::AsyncApp| {
            handle
                .update(cx, |_, w, _| {
                    w.is_visible()
                        && w.is_window_active()
                        && !w.is_a11y_active()
                        && focus.as_ref().is_some_and(|f| f.is_focused(w))
                })
                .unwrap_or(false)
        };
        // Step 0 releases outside; 7 changes all heights; 8 and 9 unmount and remount.
        let mut ok = valid(cx);
        for step in 0..=10 {
            if !ok {
                break;
            }
            let before = stats.renders.get();
            take_builds();
            for down in [true, false] {
                let position = point(px(10.), px(if !down && step == 0 { 90. } else { 12. }));
                let event = if down {
                    PlatformInput::MouseDown(MouseDownEvent {
                        position,
                        button: MouseButton::Left,
                        click_count: 1,
                        ..Default::default()
                    })
                } else {
                    PlatformInput::MouseUp(MouseUpEvent {
                        position,
                        button: MouseButton::Left,
                        click_count: 1,
                        ..Default::default()
                    })
                };
                handle
                    .update(cx, |_, w, cx| {
                        w.dispatch_event(event, cx);
                    })
                    .unwrap();
                // Bound the wait for a slow frame. Negative checks (press and
                // cancelled release) need a quiet interval, not a new frame.
                for _ in 0..25 {
                    wait(80).await;
                    if down || stats.value.get() == step || !valid(cx) {
                        break;
                    }
                }
                ok &= valid(cx);
                if down {
                    ok &= stats.renders.get() == before;
                }
            }
            let builds = take_builds();
            let renders = stats.renders.get() - before;
            let expected = match step {
                0 | 8 => 0,
                7 | 9 => 8,
                _ => 1,
            };
            ok &= stats.value.get() == step
                && renders == usize::from(step != 0)
                && builds.count == expected
                && builds.value == if expected == 0 { 0 } else { step }
                && (expected == 0 || builds.height == if step < 7 { 20 } else { 24 });
            println!("step={step} renders={renders} builds={builds:?} ok={ok}");
        }
        println!("visible_active_focused_and_counts={ok}");
        result.set(ok);
        cx.update(|cx| cx.quit());
    })
    .detach();
}
