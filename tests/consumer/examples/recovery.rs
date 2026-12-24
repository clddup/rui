//! Desktop-only release probe. Drive GPUI events in this window only, then
//! hide and re-activate this process to test coalesced background writes.
#[path = "support/metrics.rs"]
mod metrics;
use gpui::{
    Bounds, InputEvent, MouseButton, MouseDownEvent, MouseUpEvent, ScrollDelta, ScrollEvent,
    WindowBounds, WindowOptions, point, prelude::*, px, size,
};
use rui::{
    Callback, Store,
    native::{Root, Scope, View},
};
use rui_consumer_tests::ListBench;
use rui_kit::{Row, Rows};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

#[cfg(target_os = "macos")]
fn cpu_seconds() -> Option<f64> {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage fills the process's own rusage on success.
    let usage = unsafe {
        if libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) != 0 {
            return None;
        }
        usage.assume_init()
    };
    let seconds = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1e6;
    Some(seconds(usage.ru_utime) + seconds(usage.ru_stime))
}

#[cfg(not(target_os = "macos"))]
fn cpu_seconds() -> Option<f64> {
    None
}

fn phase(
    name: &str,
    start: Instant,
    cpu: Option<f64>,
    memory: &mut [f64],
    active: usize,
    samples: usize,
) {
    let elapsed = start.elapsed().as_secs_f64();
    let percent = cpu
        .zip(cpu_seconds())
        .map(|(a, b)| (b - a) * 100. / elapsed);
    memory.sort_by(f64::total_cmp);
    let median = memory
        .get(memory.len() / 2)
        .map(|upper| (memory[(memory.len() - 1) / 2] + upper) / 2.);
    println!(
        "phase={name} seconds={elapsed:.3} cpu_percent={percent:?} active={active}/{samples} samples={} median_mb={:?}",
        memory.len(),
        median
    );
}

#[derive(Clone)]
struct Props {
    source: Store<usize>,
    rows: Rows,
    last: Rc<Cell<usize>>,
    selected: Rc<Cell<usize>>,
    builds: Rc<Cell<usize>>,
}
fn render(scope: &mut Scope, p: Props) -> View {
    let n = p.source.select(|v| *v);
    p.last.set(n);
    p.builds.update(|n| n + 1);
    let list = scope.child(
        1,
        ListBench::render,
        ListBench::Props {
            items: Rc::default(),
            snapshot: Some(p.rows),
            select: Callback::new(move |v: String| p.selected.set(v.parse().unwrap())),
        },
    );
    gpui::div()
        .flex()
        .flex_col()
        .size_full()
        .child(list)
        .child(format!("Latest: {n}"))
        .into_any_element()
}
fn main() {
    let passed = Rc::new(Cell::new(false));
    let result = passed.clone();
    gpui_platform::application().run(move |cx| {
        rui::native::init(cx);
        let mut bounds = Bounds::centered(None, size(px(400.), px(320.)), cx);
        if let Some(d) = cx.primary_display() {
            bounds.origin = d.visible_bounds().origin;
        }
        let p = Props {
            rows: Rows::new(
                (0..100_000).map(|i| Row::new(i.to_string(), [format!("Record {i:06}")])),
            ),
            source: Store::default(),
            last: Rc::default(),
            builds: Rc::default(),
            selected: Rc::new(Cell::new(usize::MAX)),
        };
        let input = p.clone();
        let pending = cx.open_window(
            WindowOptions {
                show: true,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |w, cx| {
                w.set_window_title("Rui · 100k scrolling and resume");
                cx.new(|cx| Root::mount_with(render, input, w, cx))
            },
        );
        cx.spawn(async move |cx| {
            let h = pending.await.unwrap();
            cx.update(|cx| cx.activate(true));
            h.update(cx, |_, w, _| w.activate_window()).unwrap();
            let ex = cx.background_executor().clone();
            let wait = |ms| ex.timer(Duration::from_millis(ms));
            let visible = |cx: &mut gpui::AsyncApp| {
                h.update(cx, |_, w, _| w.is_visible() && !w.is_a11y_active())
                    .unwrap_or(false)
            };
            wait(1300).await;
            let click = |cx: &mut gpui::AsyncApp| {
                h.update(cx, |_, w, cx| {
                    let position = point(px(80.), px(16.));
                    let button = MouseButton::Left;
                    w.dispatch_event(
                        MouseDownEvent {
                            position,
                            button,
                            modifiers: Default::default(),
                            click_count: 1,
                            first_mouse: false,
                        }
                        .to_platform_input(),
                        cx,
                    );
                    w.dispatch_event(
                        MouseUpEvent {
                            position,
                            button,
                            modifiers: Default::default(),
                            click_count: 1,
                        }
                        .to_platform_input(),
                        cx,
                    );
                })
                .unwrap();
            };
            if !visible(cx) {
                println!("skip hidden");
                cx.update(|cx| cx.quit());
                return;
            }
            h.update(cx, |_, w, _| println!("scale={}", w.scale_factor()))
                .unwrap();
            click(cx);
            wait(150).await;
            let start = p.selected.get();
            let mut ok = start == 0;
            let hist = |cx: &mut gpui::AsyncApp| {
                h.update(cx, |_, w, _| {
                    w.frame_duration_snapshot().draw_duration_histogram
                })
                .unwrap()
            };
            let before = hist(cx);
            let active = |cx: &mut gpui::AsyncApp| {
                h.update(cx, |_, w, _| w.is_window_active())
                    .unwrap_or(false) as usize
            };
            let mut memory = Vec::with_capacity(40);
            let mut foreground = 0;
            let clock = Instant::now();
            let cpu = cpu_seconds();
            for step in 0..320 {
                if !visible(cx) {
                    println!("passed=false interrupted_at_step={step}");
                    cx.update(|cx| cx.quit());
                    return;
                }
                foreground += active(cx);
                if step % 8 == 7 {
                    memory.extend(metrics::footprint());
                }
                h.update(cx, |_, w, cx| {
                    w.dispatch_event(
                        ScrollEvent {
                            position: point(px(80.), px(64.)),
                            delta: ScrollDelta::Pixels(point(px(0.), px(-32.))),
                            ..Default::default()
                        }
                        .to_platform_input(),
                        cx,
                    );
                })
                .unwrap();
                wait(18).await;
            }
            phase("scroll", clock, cpu, &mut memory, foreground, 320);
            wait(150).await;
            let mut after = hist(cx);
            after.subtract(&before).unwrap();
            // Measure idle independently before clicking, hiding or waking the app.
            for _ in 0..20 {
                wait(100).await;
                ok &= visible(cx);
            }
            let idle = hist(cx);
            let clock = Instant::now();
            let cpu = cpu_seconds();
            memory.clear();
            foreground = 0;
            for _ in 0..20 {
                wait(100).await;
                ok &= visible(cx);
                foreground += active(cx);
                memory.extend(metrics::footprint());
            }
            phase("idle", clock, cpu, &mut memory, foreground, 20);
            let mut end = hist(cx);
            end.subtract(&idle).unwrap();
            println!("idle_draws={}", end.len());
            h.update(cx, |_, w, _| metrics::report(0, w)).unwrap();
            click(cx);
            wait(150).await;
            println!(
                "initial={start} after={} draws={} p50_us={} p95_us={}",
                p.selected.get(),
                after.len(),
                after.value_at_quantile(0.5) / 1000,
                after.value_at_quantile(0.95) / 1000
            );
            ok &= p.selected.get() == 320 && after.len() >= 300;
            cx.update(|cx| cx.hide());
            wait(600).await;
            ok &= !visible(cx);
            let builds = p.builds.get();
            let source = p.source.clone();
            std::thread::spawn(move || {
                for k in 1..=10_000 {
                    source.set(k)
                }
            })
            .join()
            .unwrap();
            wait(400).await;
            println!(
                "hidden={} builds={} value={}",
                !visible(cx),
                p.builds.get() - builds,
                p.last.get()
            );
            ok &= p.builds.get() == builds && p.last.get() == 0;
            cx.update(|cx| cx.activate(true));
            h.update(cx, |_, w, _| w.activate_window()).unwrap();
            wait(1200).await;
            ok &= visible(cx) && p.last.get() == 10_000;
            println!(
                "restored={} value={} passed={ok}",
                visible(cx),
                p.last.get()
            );
            result.set(ok);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    assert!(passed.get());
}
