//! Window host and test instrumentation only. All UI is generated from .rui.
use gpui::{Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use rui::{
    __private::{take_boundary_paints, take_projection_notifications},
    Callback,
    native::Root,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

include!(concat!(env!("OUT_DIR"), "/windows.rs"));

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Noise,
    Tick,
    Switch,
    Left,
    Right,
    Retarget,
    Invoke,
    Load(usize),
    Edit,
}

#[derive(Default, Clone, Debug)]
struct Trace {
    controls: usize,
    lists: usize,
    rows: usize,
    visible: (usize, usize),
    version: usize,
    invocations: Vec<usize>,
    results: Vec<usize>,
}
thread_local! {
    static LOG:RefCell<Trace>=RefCell::default();
    static EVENT:RefCell<Option<Callback<Action>>>=const{RefCell::new(None)};
}
fn observe(tick: usize, amount: usize, event: Callback<Action>) {
    LOG.with_borrow_mut(|t| {
        t.controls += 1;
        t.visible = (tick, amount);
    });
    EVENT.with_borrow_mut(|e| *e = Some(event));
}
fn record_target(n: usize) {
    LOG.with_borrow_mut(|t| t.invocations.push(n));
}
fn record_result(n: usize) {
    LOG.with_borrow_mut(|t| t.results.push(n));
}
fn record_rows(n: usize) {
    LOG.with_borrow_mut(|t| {
        t.lists += 1;
        t.version = n;
    });
}
fn row(i: usize) -> String {
    LOG.with_borrow_mut(|t| t.rows += 1);
    format!("Row {:02}", i + 1)
}
fn callback() -> Callback<Action> {
    EVENT.with_borrow(|e| e.clone().expect("Controls mounted"))
}
fn sample() -> Trace {
    LOG.with_borrow_mut(|t| {
        let before = t.clone();
        t.controls = 0;
        t.lists = 0;
        t.rows = 0;
        before
    })
}

#[cfg(windows)]
fn resources() -> Option<(f64, f64)> {
    use windows_sys::Win32::{
        Foundation::FILETIME,
        System::{
            ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX2},
            Threading::{GetCurrentProcess, GetProcessTimes},
        },
    };
    let mut mem = PROCESS_MEMORY_COUNTERS_EX2::default();
    let len = size_of_val(&mem) as u32;
    mem.cb = len;
    let [mut a, mut b, mut k, mut u] = [FILETIME::default(); 4];
    // SAFETY: current-process pseudo handle, writable repr(C) buffers, verified size.
    unsafe {
        let p = GetCurrentProcess();
        if K32GetProcessMemoryInfo(p, (&raw mut mem).cast(), len) == 0
            || mem.cb < len
            || GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u) == 0
        {
            return None;
        }
    }
    let ticks = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    Some((
        mem.PrivateWorkingSetSize as f64 / 1048576.,
        (ticks(k) + ticks(u)) as f64 / 10000.,
    ))
}
#[cfg(not(windows))]
fn resources() -> Option<(f64, f64)> {
    None
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or("both".into());
    let done = Rc::new(Cell::new(false));
    let result = done.clone();
    gpui_platform::application().run(move |cx| run(cx, mode, result));
    assert!(done.get(), "visible window check failed");
}

fn run(cx: &mut gpui::App, mode: String, result: Rc<Cell<bool>>) {
    use Action::*;
    rui::native::init(cx);
    let bounds = Bounds::centered(None, size(px(370.), px(454.)), cx);
    let hidden = Rc::new(Cell::new(false));
    let flag = hidden.clone();
    let title = mode.clone();
    let pending = cx.open_window(
        WindowOptions {
            show: true,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |w, cx| {
            w.set_window_title(&format!("Rui · {title}"));
            w.observe_window_visibility(move |v, _, _| {
                if !v.is_visible() {
                    flag.set(true)
                }
            })
            .detach();
            cx.new(|cx| match title.as_str() {
                "plain" => Root::mount(plain::Dashboard::render, w, cx),
                "select" => Root::mount(select::Dashboard::render, w, cx),
                "keep" => Root::mount(keep::Dashboard::render, w, cx),
                "both" => Root::mount(both::Dashboard::render, w, cx),
                _ => panic!("expected plain, select, keep or both"),
            })
        },
    );
    cx.spawn(async move |cx| {
        let handle = pending.await.unwrap();
        cx.update(|cx| cx.activate(true));
        let exec = cx.background_executor().clone();
        let wait = |ms| exec.timer(Duration::from_millis(ms));
        let snapshot = |cx: &mut gpui::AsyncApp| {
            handle
                .update(cx, |_, w, _| {
                    w.frame_duration_snapshot().draw_duration_histogram
                })
                .expect("live window")
        };
        let frame = |cx: &mut gpui::AsyncApp| {
            handle
                .update(cx, |_, w, _| {
                    let hist = w.frame_duration_snapshot().draw_duration_histogram;
                    (
                        w.is_visible() && !w.is_a11y_active(),
                        hist.len(),
                        hist.value_at_quantile(0.95) / 1000,
                    )
                })
                .unwrap_or_default()
        };
        wait(900).await;
        hidden.set(false);
        let initial = sample();
        let (valid, draws, _) = frame(cx);
        let startup = snapshot(cx);
        let mut ok = valid && initial.visible == (0, 0) && initial.rows >= 16;
        println!("mode={mode} initial={initial:?} valid={valid} draws={draws}");
        take_projection_notifications();
        take_boundary_paints();
        let selected = matches!(mode.as_str(), "select" | "both");
        let start = resources();
        let wall = Instant::now();
        let mut old = None;
        let mut total = Trace::default();
        let initial_draws = draws;
        let mut previous = draws;
        let mut times = vec![];
        for (op, n, notices, amount) in [
            (Noise, 12, 0, 0),
            (Tick, 12, 12, 0),
            (Switch, 1, 0, 0),
            (Left, 8, 0, 0),
            (Right, 8, 8, 8),
            (Retarget, 1, 1, 8),
            (Invoke, 1, 0, 8),
            (Load(88), 1, 1, 88),
            (Load(88), 1, 0, 88),
            (Edit, 1, 1, 88),
        ] {
            if !ok {
                break;
            }
            if matches!(op, Retarget) {
                old = Some(callback())
            }
            for _ in 0..n {
                let current = callback();
                let begin = Instant::now();
                cx.update(|cx| {
                    if matches!(op, Invoke) {
                        old.take().unwrap().emit(Invoke, cx);
                    }
                    if matches!(op, Load(_)) {
                        current.emit(Load(33), cx);
                    }
                    current.emit(op, cx);
                });
                times.push(begin.elapsed().as_nanos());
                wait(45).await;
            }
            wait(100).await;
            let trace = sample();
            let (valid, draws, _) = frame(cx);
            let sent = take_projection_notifications();
            let [replays, rebuilds, bypass] = take_boundary_paints();
            ok &= valid
                && !hidden.get()
                && trace.visible == (if matches!(op, Noise) { 0 } else { 12 }, amount)
                && trace.rows == 16 * trace.lists
                && (!selected || sent == notices);
            match op {
                Invoke => ok &= trace.invocations == [0, 37],
                Load(_) => ok &= trace.results == vec![88; 2 - notices],
                Edit => ok &= trace.version == 1 && trace.lists > 0,
                _ => {}
            }
            total.lists += trace.lists;
            total.controls += trace.controls;
            total.rows += trace.rows;
            println!(
                "phase={op:?} n={n} notices={sent} draws={} replays={replays} rebuilds={rebuilds} bypass={bypass} ok={ok} {trace:?}",
                draws.saturating_sub(previous)
            );
            previous = draws;
        }
        let elapsed = wall.elapsed().as_millis();
        let (valid, draws, p95) = frame(cx);
        let mut active = snapshot(cx);
        active.subtract(&startup).unwrap();
        ok &= active.len() == draws.saturating_sub(initial_draws);
        let active_p95 = active.value_at_quantile(0.95) / 1000;
        let cpu_ms = resources()
            .zip(start)
            .map_or(-1., |(end, start)| end.1 - start.1);
        times.sort();
        let submit = times
            .get((times.len() * 95).div_ceil(100).saturating_sub(1))
            .copied()
            .unwrap_or_default();
        wait(900).await;
        let private = resources().map_or(-1., |r| r.0);
        ok &= valid && !hidden.get() && frame(cx).0 && times.len() == 46;
        // Same visible changes in every mode. Isolate a pure counter workload
        // from startup, idle frames and phases that can skip drawing entirely.
        let before = snapshot(cx);
        sample();
        for _ in 0..100 {
            let current = callback();
            cx.update(|cx| current.emit(Tick, cx));
            wait(22).await;
        }
        wait(120).await;
        let mut steady = snapshot(cx);
        steady.subtract(&before).unwrap();
        let trace = sample();
        ok &= trace.visible == (112, 88)
            && trace.version == 1
            && frame(cx).0
            && !hidden.get()
            && !steady.is_empty();
        let steady_draws = steady.len();
        let steady_p95 = steady.value_at_quantile(0.95) / 1000;
        let steady_lists = trace.lists;
        println!(
            "summary mode={mode} passed={ok} controls={} lists={} rows={} draws={} total_draw_p95_us={p95} submit_p95_ns={submit} cpu_ms={cpu_ms:.2} wall_ms={elapsed} private_mib={private:.2} active_p95_us={active_p95} steady_draws={steady_draws} steady_lists={steady_lists} steady_p95_us={steady_p95}",
            total.controls,
            total.lists,
            total.rows,
            draws.saturating_sub(initial_draws)
        );
        result.set(ok);
        cx.update(|cx| cx.quit());
    }).detach();
}
