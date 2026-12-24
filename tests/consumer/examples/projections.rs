//! Paired visible-window driver. Measures generated callback submissions,
//! not physical clicks. Unrelated OS invalidations are counted, not vetoed.
#[path = "support/metrics.rs"]
mod metrics;
use gpui::{Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use rui::{__private::take_projection_notifications, native::Root};
use rui_consumer_tests::{
    Projection, ProjectionPlain,
    projection::{Action, callback, sample},
};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

fn main() {
    let plain = std::env::args().any(|s| s == "--plain");
    let done = Rc::new(Cell::new(false));
    let result = done.clone();
    gpui_platform::application().run(move |cx| run(cx, plain, result));
    assert!(done.get());
}

fn run(cx: &mut gpui::App, plain: bool, result: Rc<Cell<bool>>) {
    use Action::*;
    rui::native::init(cx);
    let mut bounds = Bounds::centered(None, size(px(340.), px(450.)), cx);
    if let Some(display) = cx.primary_display() {
        bounds.origin = display.visible_bounds().origin;
    }
    let opts = WindowOptions {
        show: true,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    };
    let hidden = Rc::new(Cell::new(false));
    let flag = hidden.clone();
    // Keep explicit injection for parity with the original paired benchmark.
    let source = rui::Store::new(0);
    let pending = cx.open_window(opts, move |w, cx| {
        w.set_window_title(if plain {
            "Rui · ordinary"
        } else {
            "Rui · projection"
        });
        w.observe_window_visibility(move |v, _, _| {
            if !v.is_visible() {
                flag.set(true)
            }
        })
        .detach();
        cx.new(|cx| {
            if plain {
                Root::mount_with(
                    ProjectionPlain::render,
                    ProjectionPlain::Props { source },
                    w,
                    cx,
                )
            } else {
                Root::mount_with(Projection::render, Projection::Props { source }, w, cx)
            }
        })
    });
    cx.spawn(async move |cx| {
        let w = pending.await.unwrap();
        cx.update(|cx| cx.activate(true));
        let e = cx.background_executor().clone();
        let wait = |ms| e.timer(Duration::from_millis(ms));
        let valid = |cx: &mut gpui::AsyncApp| {
            w.update(cx, |_, w, _| w.is_visible() && !w.is_a11y_active())
                .unwrap_or(false)
        };
        wait(900).await;
        hidden.set(false);
        let initial = sample();
        let mut ok = valid(cx) && initial.displayed == (0, 0) && initial.items > 0;
        take_projection_notifications();
        println!("plain={plain} ready={ok} MB={:?}", metrics::footprint());
        let mut all = Vec::new();
        let phases = [
            (Noise, 12usize, 0),
            (Tick, 12, 12),
            (Switch, 1, 0),
            (Left, 8, 0),
            (Right, 8, 8),
            (Retarget, 1, 1),
            (Invoke, 1, 0),
            (Load, 1, 1),
            (Load, 1, 0),
            (Edit, 1, 1),
            (Sort, 1, 1),
        ];
        for (op, n, notices) in phases {
            if !ok {
                break;
            }
            let mut times = Vec::new();
            for _ in 0..n {
                let cb = callback();
                let start = Instant::now();
                cx.update(|cx| cb.emit(op, cx));
                times.push(start.elapsed().as_nanos());
                wait(65).await;
            }
            wait(120).await;
            let v = sample();
            let sent = take_projection_notifications();
            ok &= valid(cx) && !hidden.get() && (plain || sent == notices);
            ok &= match op {
                Noise => v.displayed == (0, 0),
                Tick | Switch | Left => v.displayed == (12, 0),
                Right | Retarget => v.displayed == (12, 8),
                Invoke => v.target == 37,
                Load => v.displayed == (12, 100) && v.applied == 2 - notices,
                Edit | Sort => v.first == "changed" && v.selected == "0",
                _ => unreachable!(),
            };
            all.extend_from_slice(&times);
            times.sort_unstable();
            println!(
                "{op:?} n={n} computes={} projections={} notices={sent} builds={} rows={} \
slot={} p95_ns={} MB={:?} ok={ok}",
                v.calculations,
                v.projections,
                v.builds,
                v.items,
                v.slots,
                times[(95 * n).div_ceil(100) - 1],
                metrics::footprint()
            );
        }
        all.sort_unstable();
        if !all.is_empty() {
            println!(
                "calls={} submit_p95_ns={}",
                all.len(),
                all[(95 * all.len()).div_ceil(100) - 1]
            );
        }
        ok &= w
            .update(cx, |_, w, _| metrics::report(0, w))
            .unwrap_or(false);
        for _ in 0..5 {
            wait(700).await;
            println!("idle_MB={:?}", metrics::footprint());
        }
        ok &= valid(cx) && !hidden.get();
        println!("passed={ok}");
        result.set(ok);
        cx.update(|cx| cx.quit());
    })
    .detach();
}
