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
    let button = match std::env::args().nth(1).as_deref() {
        None => false,
        Some("local-button") => true,
        _ => panic!("expected no arguments or local-button (experimental GPUI)"),
    };
    rui::native::init(cx);
    let stats = ClickScreen::Props::default();
    let props = stats.clone();
    let mut bounds = Bounds::centered(None, size(px(320.), px(320.)), cx);
    if let Some(display) = cx.primary_display() {
        bounds.origin = display.visible_bounds().origin;
    }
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
        let readiness = |cx: &mut gpui::AsyncApp| {
            handle
                .update(cx, |_, w, _| {
                    if !w.is_visible() {
                        Err("hidden")
                    } else if !w.is_window_active() {
                        Err("inactive")
                    } else if w.is_a11y_active() {
                        Err("accessibility")
                    } else if !focus.as_ref().is_some_and(|f| f.is_focused(w)) {
                        Err("focus-changed")
                    } else {
                        Ok(())
                    }
                })
                .unwrap_or(Err("closed"))
        };
        // Do not charge late startup/activation paints to the first release.
        let mut quiet = 0;
        for _ in 0..30 {
            let before = stats.renders.get();
            wait(100).await;
            if readiness(cx).is_ok() && stats.renders.get() == before {
                quiet += 1;
                if quiet == 3 {
                    break;
                }
            } else {
                quiet = 0;
            }
        }
        // Step 0 releases outside; 7 changes all heights; 8 and 9 unmount and remount.
        let mut ok = quiet == 3;
        if !ok {
            eprintln!("startup did not settle: {:?}", readiness(cx));
        }
        for step in 0u32..=10 {
            if !ok {
                break;
            }
            take_builds();
            let mut pressed = 0;
            for down in [true, false] {
                let before = stats.renders.get();
                let y = if !down && step == 0 {
                    90.
                } else if button {
                    44.
                } else {
                    12.
                };
                let position = point(px(10.), px(y));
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
                // Buttons draw press and release feedback even on cancellation.
                let frames = usize::from(button || (!down && step != 0));
                let mut ready = readiness(cx);
                for _ in 0..25 {
                    if ready.is_err() {
                        break;
                    }
                    wait(80).await;
                    ready = readiness(cx);
                    if stats.renders.get() >= before + frames {
                        break;
                    }
                }
                let rendered = stats.renders.get() - before;
                if ready.is_err() || rendered != frames {
                    eprintln!("step={step} down={down} ready={ready:?} expected={frames} rendered={rendered}");
                    ok = false;
                    break;
                }
                if down {
                    pressed = take_builds().count;
                    ok &= stats.value.get() == step.saturating_sub(1);
                    // The previous frame's bypassed rows may need a new cache.
                    ok &= pressed
                        <= if !button {
                            0
                        } else if matches!(step, 8 | 10) {
                            8
                        } else {
                            1
                        };
                }
            }
            let builds = take_builds();
            let expected = match step {
                0 | 8 => 0,
                7 | 9 => 8,
                _ => 1,
            };
            ok &= stats.value.get() == step
                && builds.count == expected
                && builds.value == if expected == 0 { 0 } else { step }
                && (expected == 0 || builds.height == if step < 7 { 20 } else { 24 });
            println!("step={step} button={button} pressed={pressed} builds={builds:?} ok={ok}");
        }
        println!("visible_active_focused_and_counts={ok}");
        // NSApplication may exit from quit() without returning through main.
        if !ok {
            std::process::exit(1);
        }
        result.set(ok);
        cx.update(|cx| cx.quit());
    })
    .detach();
}
