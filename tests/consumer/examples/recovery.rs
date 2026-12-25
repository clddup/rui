//! Release probe. Use --rows-only for a fresh process without GPUI startup.
//! Use --cycles or --empty-cycles for repeated open/minimize/close.
//! --lifecycle separates focused/inactive scrolling, finite motion and minimization.
//! --scroll-stress drives a focused list at 8 ms intervals alongside a retained sibling.
//! --scroll-trace adds per-draw GPUI phase and root timings to that workload.
//! With metal-probe on macOS, --offscreen <text|metal> <empty|label|rows> [cycles]
//! runs a separate lifetime check, not a substitute for native window tests.
//! --grid-pixels checks a clipped wide DataGrid against direct layout on Metal.
//! With a fresh directory, also capture fractional-height frames for version comparisons.
//! --list-pixels <new directory> records VirtualList RGBA for cross-build comparison.
//! Set RUI_SAMPLE_METAL=1 with metal-probe for single-device resource counters
//! on --offscreen metal or --[empty-]cycles (adds an active interval to cycles).
//! Otherwise drive events in this window only, then hide and re-activate
//! this process to test coalesced background writes.
#[cfg(all(target_os = "macos", feature = "metal-probe"))]
#[path = "support/churn.rs"]
mod churn;
#[cfg(all(target_os = "macos", feature = "metal-probe"))]
#[path = "support/grid_pixels.rs"]
mod grid_pixels;
#[path = "support/lifecycle.rs"]
mod lifecycle;
#[cfg(all(target_os = "macos", feature = "metal-probe"))]
#[path = "support/list_pixels.rs"]
mod list_pixels;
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
) -> bool {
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
    !cfg!(target_os = "macos") || percent.is_some_and(|p| p.is_finite() && p >= 0.)
}

const ROWS: usize = 100_000;

fn snapshot(prefix: &str) -> Rows {
    let before = metrics::footprint();
    let clock = Instant::now();
    let rows = Rows::new((0..ROWS).map(|i| {
        let id = if prefix.is_empty() {
            i.to_string()
        } else {
            format!("{prefix}{i}")
        };
        Row::new(id, [format!("Record {i:06}")])
    }));
    let micros = clock.elapsed().as_micros();
    let after = metrics::footprint();
    let delta = before.zip(after).map(|(a, b)| b - a);
    println!(
        "rows={ROWS} build_us={micros} before_mb={before:?} after_mb={after:?} delta_mb={delta:?}"
    );
    rows
}

fn rows_only(prefix: &str) {
    let rows = snapshot(prefix);
    // Prepare the query strings *after* footprint sampling, outside the timer.
    let keys: Vec<_> = (0..ROWS)
        .map(|n| format!("{prefix}{}", n * 7919 % ROWS))
        .collect();
    let mut times = Vec::new();
    for pass in 0..=11 {
        let clock = Instant::now();
        let mut hits = 0;
        for key in &keys {
            hits += usize::from(std::hint::black_box(rows.get(key)).is_some());
        }
        let micros = clock.elapsed().as_micros();
        assert_eq!(hits, ROWS);
        if pass > 0 {
            times.push(micros);
        }
    }
    times.sort_unstable();
    println!("hits={ROWS} lookup_median_us={}", times[5]);
}

#[derive(Clone)]
struct Props {
    source: Store<usize>,
    rows: Rows,
    last: Rc<Cell<usize>>,
    selected: Rc<Cell<usize>>,
    builds: Rc<Cell<usize>>,
    sibling: Option<Rc<Cell<(usize, usize)>>>,
    trace: Option<Rc<lifecycle::Trace>>,
}

fn status(_: &mut Scope, (n, seen): (usize, Rc<Cell<(usize, usize)>>)) -> View {
    seen.update(|(count, _)| (count + 1, n));
    gpui::div().child(format!("Latest: {n}")).into_any_element()
}

fn render(scope: &mut Scope, p: Props) -> View {
    let begin = p.trace.as_ref().map(|_| Instant::now());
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
    let node = gpui::div()
        .flex()
        .flex_col()
        .size_full()
        .child(list)
        .map(|node| match p.sibling {
            Some(seen) => node.child(scope.retained_component(24., status, (n, seen))),
            None => node.child(format!("Latest: {n}")),
        })
        .into_any_element();
    if let (Some(trace), Some(begin)) = (p.trace, begin) {
        trace.root(begin, Instant::now());
    }
    node
}
fn empty(_: &mut Scope, p: Props) -> View {
    p.last.set(p.source.select(|v| *v));
    p.builds.update(|n| n + 1);
    gpui::div().size_full().into_any_element()
}

fn props(with_rows: bool) -> Props {
    Props {
        rows: if with_rows {
            snapshot("")
        } else {
            Rows::default()
        },
        source: Store::default(),
        last: Rc::default(),
        builds: Rc::default(),
        selected: Rc::new(Cell::new(usize::MAX)),
        sibling: None,
        trace: None,
    }
}

fn options(cx: &gpui::App) -> WindowOptions {
    let mut bounds = Bounds::centered(None, size(px(400.), px(320.)), cx);
    if let Some(d) = cx.primary_display() {
        bounds.origin = d.visible_bounds().origin;
    }
    WindowOptions {
        show: true,
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..Default::default()
    }
}

// Keep other experiments free of device discovery. In particular, do
// not call this for the text-only offscreen control.
fn metal_meter() -> Option<impl Fn(usize, &str)> {
    let enabled = std::env::var_os("RUI_SAMPLE_METAL").is_some_and(|v| v == "1");
    #[cfg(all(target_os = "macos", feature = "metal-probe"))]
    {
        use objc2_metal::{MTLCopyAllDevices, MTLDevice};
        enabled.then(|| {
            let single = || {
                let devices = MTLCopyAllDevices();
                assert_eq!(devices.len(), 1, "a single Metal device is required");
                devices.objectAtIndex(0)
            };
            let device = single();
            move |cycle: usize, stage: &str| {
                if stage != "active" {
                    let current = single();
                    assert_eq!(device.registryID(), current.registryID(), "GPU changed");
                    assert!(std::ptr::eq(&*device, &*current), "Metal device replaced");
                }
                let bytes = device.currentAllocatedSize();
                let mb = metrics::footprint().unwrap();
                println!(
                    "gpu_cycle={cycle} stage={stage} device_bytes={bytes} footprint_mb={mb:.4}"
                );
            }
        })
    }
    #[cfg(not(all(target_os = "macos", feature = "metal-probe")))]
    {
        assert!(!enabled, "RUI_SAMPLE_METAL requires macOS and metal-probe");
        None::<fn(usize, &str)>
    }
}

async fn cycles(cx: &mut gpui::AsyncApp, with_rows: bool) -> bool {
    let ex = cx.background_executor().clone();
    let wait = |ms| ex.timer(Duration::from_millis(ms));
    let meter = metal_meter();
    for cycle in 1..=5 {
        if let Some(sample) = &meter {
            sample(cycle, "before");
        }
        let p = props(with_rows);
        let view = if with_rows { render } else { empty };
        let owner = Rc::downgrade(&p.last);
        let builds = p.builds.clone();
        let source = p.source.clone();
        let opts = cx.update(|cx| options(cx));
        let h = cx
            .open_window(opts, move |w, cx| {
                w.set_window_title("Rui · minimize and close");
                cx.new(|cx| Root::mount_with(view, p, w, cx))
            })
            .await
            .unwrap();
        h.update(cx, |_, w, _| w.activate_window()).unwrap();
        wait(1200).await;
        let visible =
            |cx: &mut gpui::AsyncApp| h.update(cx, |_, w, _| w.is_visible()).unwrap_or(false);
        if !visible(cx) || builds.get() == 0 || lifecycle::draws(cx, h.into()).unwrap() == 0 {
            println!("cycle={cycle} invalid=not-present");
            return false;
        }
        if let Some(sample) = &meter {
            sample(cycle, "open");
            let start = builds.get();
            let start_draws = lifecycle::draws(cx, h.into()).unwrap();
            for step in 1..=60 {
                if !visible(cx) {
                    println!("cycle={cycle} invalid=not-visible step={step}");
                    return false;
                }
                if with_rows {
                    h.update(cx, |_, w, cx| scroll(w, cx)).unwrap();
                } else {
                    source.set(step);
                }
                wait(18).await;
                if step % 10 == 0 {
                    sample(cycle, "active");
                }
            }
            let updates = builds.get() - start;
            let draws = lifecycle::draws(cx, h.into()).unwrap() - start_draws;
            println!("cycle={cycle} active_builds={updates} active_draws={draws}");
            if updates < 54 || draws < 54 {
                return false;
            }
            wait(2200).await;
            if !visible(cx) {
                return false;
            }
            sample(cycle, "idle");
        }
        h.update(cx, |_, w, _| w.minimize_window()).unwrap();
        wait(2300).await;
        #[cfg(target_os = "macos")]
        if let Err(reason) = lifecycle::verify_minimized(cx, h.into()) {
            println!("cycle={cycle} invalid={reason}");
            return false;
        }
        let draws = |cx: &mut gpui::AsyncApp| {
            h.update(cx, |_, w, _| {
                w.frame_duration_snapshot().draw_duration_histogram.len()
            })
            .unwrap()
        };
        let before = (draws(cx), builds.get());
        let mut hidden = !visible(cx);
        for n in 1..=10_000 {
            source.set(n);
        }
        drop(source);
        let clock = Instant::now();
        let cpu = cpu_seconds();
        let mut memory = Vec::new();
        let mut active = 0;
        for _ in 0..10 {
            wait(100).await;
            hidden &= !visible(cx);
            active += h
                .update(cx, |_, w, _| usize::from(w.is_window_active()))
                .unwrap();
            memory.extend(metrics::footprint());
        }
        phase("minimized", clock, cpu, &mut memory, active, 10);
        if let Some(sample) = &meter {
            sample(cycle, "hidden");
        }
        let quiet = before == (draws(cx), builds.get());
        h.update(cx, |_, w, _| w.remove_window()).unwrap();
        wait(2200).await;
        let released = owner.upgrade().is_none() && cx.update(|cx| cx.windows().is_empty());
        if let Some(sample) = &meter {
            sample(cycle, "closed");
        }
        println!(
            "cycle={cycle} hidden={hidden} quiet={quiet} released={released} closed_mb={:?}",
            metrics::footprint()
        );
        if !(hidden && quiet && released) {
            return false;
        }
    }
    true
}

// NSApplication can terminate the process from quit() without returning
// through main. A rejected batch must not look like a successful run.
fn finish(cx: &mut gpui::AsyncApp, passed: bool) {
    if !passed {
        std::process::exit(1);
    }
    cx.update(|cx| cx.quit());
}

fn scroll(w: &mut gpui::Window, cx: &mut gpui::App) {
    w.dispatch_event(
        ScrollEvent {
            position: point(px(80.), px(64.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-32.))),
            ..Default::default()
        }
        .to_platform_input(),
        cx,
    );
}

fn main() {
    let mode = std::env::args().nth(1);
    let lifecycle = mode.as_deref() == Some("--lifecycle");
    let trace = mode.as_deref() == Some("--scroll-trace");
    let stress = trace || mode.as_deref() == Some("--scroll-stress");
    match mode.as_deref() {
        Some("--rows-only") => return rows_only(""),
        Some("--long-ids") => return rows_only("workspace/project/collection/records/"),
        #[cfg(all(target_os = "macos", feature = "metal-probe"))]
        Some("--offscreen") => return churn::run(),
        #[cfg(all(target_os = "macos", feature = "metal-probe"))]
        Some("--grid-pixels") => return grid_pixels::run(),
        #[cfg(all(target_os = "macos", feature = "metal-probe"))]
        Some("--list-pixels") => return list_pixels::run(),
        Some(mode @ ("--cycles" | "--empty-cycles")) => {
            let with_rows = mode == "--cycles";
            gpui_platform::application()
                .with_quit_mode(gpui::QuitMode::Explicit)
                .run(move |cx| {
                    rui::native::init(cx);
                    cx.activate(true);
                    cx.spawn(async move |cx| {
                        let ok = cycles(cx, with_rows).await;
                        println!("cycles_passed={ok}");
                        finish(cx, ok);
                    })
                    .detach();
                });
            return;
        }
        None | Some("--lifecycle" | "--scroll-stress" | "--scroll-trace") => {}
        Some(other) => panic!("unknown argument: {other}"),
    }
    let passed = Rc::new(Cell::new(false));
    let result = passed.clone();
    let app = gpui_platform::application();
    let app = if lifecycle || stress {
        app.with_quit_mode(gpui::QuitMode::Explicit)
    } else {
        app
    };
    app.run(move |cx| {
        rui::native::init(cx);
        let opts = options(cx);
        let mut p = props(true);
        p.sibling = stress.then(Rc::default);
        if trace {
            gpui::profiler::set_trace_enabled(true);
            p.trace = Some(Rc::default());
        }
        let input = p.clone();
        let pending = cx.open_window(opts, move |w, cx| {
            w.set_window_title("Rui · 100k scrolling and resume");
            cx.new(|cx| Root::mount_with(render, input, w, cx))
        });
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
            wait(2300).await;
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
                println!("passed=false unavailable=hidden-or-accessibility");
                return finish(cx, false);
            }
            h.update(cx, |_, w, _| {
                println!(
                    "scale={} initial_mb={:?}",
                    w.scale_factor(),
                    metrics::footprint()
                )
            })
            .unwrap();
            click(cx);
            wait(150).await;
            let start = p.selected.get();
            let mut ok = start == 0;
            if lifecycle || stress {
                let (mode, run) = if stress {
                    ("stress", lifecycle::stress(cx, h.into(), p, click).await)
                } else {
                    ("lifecycle", lifecycle::run(cx, h.into(), p, click).await)
                };
                if let Err(reason) = &run {
                    eprintln!("invalid={reason}");
                }
                ok &= run.is_ok();
                println!("initial={start} {mode}_passed={ok}");
                result.set(ok);
                return finish(cx, ok);
            }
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
                    return finish(cx, false);
                }
                foreground += active(cx);
                if step % 8 == 7 {
                    memory.extend(metrics::footprint());
                }
                h.update(cx, |_, w, cx| scroll(w, cx)).unwrap();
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
            wait(2300).await;
            ok &= !visible(cx);
            println!("hidden_mb={:?}", metrics::footprint());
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
            finish(cx, ok);
        })
        .detach();
    });
    assert!(passed.get());
}
