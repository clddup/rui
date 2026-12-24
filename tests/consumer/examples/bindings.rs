//! Run once per mode with the window visible. Dispatches compiled callbacks,
//! not physical clicks; publishes counts, not a claim about displayed FPS.
#[path = "../probes/mod.rs"]
mod probe;

use gpui::{Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use probe::{Display, INITIAL, PHASES};
use rui::native::Root;
use std::{cell::Cell, rc::Rc, time::Duration};

fn main() {
    let plain = std::env::args().any(|s| s == "--plain");
    let passed = Rc::new(Cell::new(false));
    let result = passed.clone();
    gpui_platform::application().run(move |cx| {
        rui::native::init(cx);
        rui::__private::binding_probe::start();
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let hidden = Rc::new(Cell::new(false));
        let flag = hidden.clone();
        let mut bounds = Bounds::centered(None, size(px(260.), px(370.)), cx);
        if let Some(display) = cx.primary_display() {
            bounds.origin = display.visible_bounds().origin;
        }
        let options = WindowOptions {
            show: true,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        let pending = cx.open_window(options, move |w, cx| {
            w.set_window_title(if plain { "Rui · 普通" } else { "Rui · 自动绑定" });
            w.observe_window_visibility(move |visibility, _, _| {
                if !visibility.is_visible() {
                    flag.set(true);
                }
            })
            .detach();
            cx.new(|cx| {
                if plain {
                    Root::mount(probe::plain::render, w, cx)
                } else {
                    Root::mount(probe::automatic::render, w, cx)
                }
            })
        });
        cx.spawn(async move |cx| {
            let Ok(handle) = pending.await else {
                cx.update(|cx| cx.quit());
                return;
            };
            cx.update(|cx| cx.activate(true));
            let exec = cx.background_executor().clone();
            let wait = |ms| exec.timer(Duration::from_millis(ms));
            let inspect = |cx: &mut gpui::AsyncApp| {
                handle
                    .update(cx, |_, w, _| {
                        (
                            w.is_visible() && !w.is_a11y_active(),
                            w.frame_duration_snapshot().draw_duration_histogram.len(),
                        )
                    })
                    .unwrap_or_default()
            };
            wait(1000).await;
            let (mut ok, mut previous) = inspect(cx);
            hidden.set(false);
            let mut display = Display::default();
            display.sample(plain);
            ok &= display.matches(INITIAL);
            println!("plain={plain} ready={ok} values={:?}", display.values);
            for (phase, index, n, expected, leaf) in PHASES {
                if !ok {
                    break;
                }
                for _ in 0..n {
                    let cb = probe::action(index);
                    cx.update(|cx| cb.emit((), cx));
                    wait(50).await;
                }
                wait(160).await;
                let (valid, draws) = inspect(cx);
                let (builds, notified) = display.sample(plain);
                let target = if plain { None } else { leaf };
                let values_ok = display.matches(expected);
                let targets_ok = notified.iter().copied().eq(target.into_iter().cycle().take(n));
                ok &= valid && !hidden.get() && values_ok && targets_ok;
                if !ok {
                    eprintln!(
                        "invalid phase={phase} visible_without_a11y={valid} hidden_since_start={} values_ok={values_ok} targets_ok={targets_ok}",
                        hidden.get()
                    );
                }
                println!(
                    "phase={phase} events={n} builds={builds:?} notifications={} draws={} values={:?} ok={ok}",
                    notified.len(),
                    draws.saturating_sub(previous),
                    display.values
                );
                previous = draws;
            }
            println!("passed={ok}");
            rui::__private::binding_probe::stop();
            result.set(ok);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    if !passed.get() {
        std::process::exit(1);
    }
}
