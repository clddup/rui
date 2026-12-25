//! Use two non-overlapping native windows so that loss of key status is
//! independent of occlusion. All input is dispatched to our own list.
use super::{Props, cpu_seconds, metrics, phase, scroll};
use gpui::{
    AnyWindowHandle, AppContext, AsyncApp, Bounds, Pixels, WindowBounds, WindowOptions, px, size,
};
use rui::native::Root;
use rui_consumer_tests::Motion;
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

type Check<T = ()> = Result<T, &'static str>;
const STEPS: usize = 120;

fn check(condition: bool, why: &'static str) -> Check {
    condition.then_some(()).ok_or(why)
}

#[track_caller]
fn visible(cx: &mut AsyncApp, h: AnyWindowHandle, active: bool) -> Check<Bounds<Pixels>> {
    let result = h
        .update(cx, |_, w, cx| {
            check(
                !w.is_a11y_active() && !cx.reduce_motion(),
                "accessibility-or-reduced-motion",
            )?;
            check(w.is_visible(), "occluded")?;
            check(w.is_window_active() == active, "unexpected-focus")?;
            Ok(w.bounds())
        })
        .map_err(|_| "window-closed")?;
    if matches!(result, Err("unexpected-focus")) {
        eprintln!(
            "focus_check={} window={} expected_active={active}",
            std::panic::Location::caller(),
            h.window_id().as_u64()
        );
        #[cfg(target_os = "macos")]
        cx.update(|cx| {
            // Read platform state outside the window update, only on failure.
            let state = cx.debug_state();
            for window in state["windows"].as_array().into_iter().flatten() {
                let platform = &window["platform"];
                eprintln!(
                    "window={} key={} active_space={} minimized={}",
                    window["id"],
                    platform["is_key_window"],
                    platform["is_on_active_space"],
                    platform["is_miniaturized"]
                );
            }
        });
    }
    result
}

#[track_caller]
fn paired(cx: &mut AsyncApp, inactive: AnyWindowHandle, active: AnyWindowHandle) -> Check {
    let a = visible(cx, inactive, false)?;
    let b = visible(cx, active, true)?;
    check(!a.intersects(&b), "overlap")
}

pub(super) fn draws(cx: &mut AsyncApp, h: AnyWindowHandle) -> Check<u64> {
    h.update(cx, |_, w, _| {
        w.frame_duration_snapshot().draw_duration_histogram.len()
    })
    .map_err(|_| "missing-window")
}

// Diagnostic only. Hidden also covers occlusion and a sleeping display.
#[cfg(target_os = "macos")]
pub(super) fn verify_minimized(cx: &mut AsyncApp, list: AnyWindowHandle) -> Check {
    let minimized = cx.update(|cx| {
        let state = cx.debug_state();
        state["windows"].as_array()?.iter()
            .find(|w| w["id"].as_u64() == Some(list.window_id().as_u64()))?
            ["platform"]["is_miniaturized"].as_bool()
    });
    check(minimized == Some(true), "unconfirmed-minimize")
}

#[derive(Clone, Copy, PartialEq)]
struct Geometry(Bounds<Pixels>, f32, Option<u64>);

fn geometry(cx: &mut AsyncApp, list: AnyWindowHandle) -> Check<Geometry> {
    list.update(cx, |_, w, cx| {
        Geometry(
            w.bounds(),
            w.scale_factor(),
            w.display(cx).map(|d| d.id().into()),
        )
    })
    .map_err(|_| "list-closed")
}

async fn scrolling(
    cx: &mut AsyncApp,
    list: AnyWindowHandle,
    motion: AnyWindowHandle,
    initial: Geometry,
    focused: bool,
    p: &Props,
) -> Check {
    let ex = cx.background_executor().clone();
    let validate = |cx: &mut AsyncApp| {
        check(geometry(cx, list)? == initial, "geometry-changed")?;
        if focused {
            paired(cx, motion, list)
        } else {
            paired(cx, list, motion)
        }
    };
    validate(cx)?;
    let motion_draws = draws(cx, motion)?;
    let name = if !focused {
        "inactive-scroll"
    } else {
        "focused-scroll"
    };
    let hist = |cx: &mut AsyncApp| {
        list.update(cx, |_, w, _| {
            w.frame_duration_snapshot().draw_duration_histogram
        })
        .map_err(|_| "list-closed")
    };
    let before = hist(cx)?;
    let builds = p.builds.get();
    let mut memory = Vec::new();
    let start = Instant::now();
    let cpu = cpu_seconds();
    for i in 0..STEPS {
        validate(cx)?;
        list.update(cx, |_, w, cx| scroll(w, cx))
            .map_err(|_| "list-closed")?;
        // Keep dispatch below the observed inactive window cadence; this
        // compares draw cost, not maximum sustainable event throughput.
        ex.timer(Duration::from_millis(40)).await;
        if i % 6 == 5 {
            memory.extend(metrics::footprint());
        }
    }
    validate(cx)?;
    check(
        !cfg!(target_os = "macos") || memory.len() == STEPS / 6,
        "missing-memory",
    )?;
    let measured = phase(
        name,
        start,
        cpu,
        &mut memory,
        if focused { STEPS } else { 0 },
        STEPS,
    );
    check(measured, "missing-cpu")?;
    ex.timer(Duration::from_millis(120)).await;
    validate(cx)?;
    let mut after = hist(cx)?;
    check(draws(cx, motion)? == motion_draws, "unrelated-redraw")?;
    after.subtract(&before).map_err(|_| "draw-histogram")?;
    println!(
        "stage={name} builds={} draws={} p50_us={} p95_us={}",
        p.builds.get() - builds,
        after.len(),
        after.value_at_quantile(0.5) / 1000,
        after.value_at_quantile(0.95) / 1000
    );
    check(after.len() >= (STEPS * 9 / 10) as u64, "too-few-draws")
}

#[derive(Default)]
pub(super) struct Trace(std::cell::RefCell<Vec<(Instant, Instant)>>);

impl Trace {
    pub(super) fn root(&self, start: Instant, end: Instant) {
        self.0.borrow_mut().push((start, end));
    }

    fn begin(&self) -> gpui::profiler::FrameTimingCollector {
        let mut roots = self.0.borrow_mut();
        roots.clear();
        roots.reserve(STEPS);
        gpui::profiler::FrameTimingCollector::new()
    }

    fn finish(
        &self,
        mut collector: gpui::profiler::FrameTimingCollector,
        list: AnyWindowHandle,
        burst: usize,
        count: u64,
    ) -> Check {
        // Join by containment rather than assuming each event drives one
        // frame. Reject missing records instead of silently shifting samples.
        let roots = self.0.borrow();
        let mut spans = roots.iter().peekable();
        let mut drawn = 0;
        for event in collector.collect_unseen() {
            let gpui::profiler::FrameEvent::Draw(frame) = event else {
                continue;
            };
            if frame.window_id != list.window_id() {
                continue;
            }
            let mut root = Duration::ZERO;
            while let Some(&&(start, end)) = spans.peek() {
                if start >= frame.draw_end {
                    break;
                }
                check(
                    frame.draw_start <= start && end <= frame.draw_end,
                    "unmatched-root",
                )?;
                root += end - start;
                spans.next();
            }
            let phases = frame.phases;
            let draw = frame.draw_duration();
            let rest = draw
                .checked_sub(phases.request_layout + phases.prepaint + phases.paint)
                .ok_or("invalid-phases")?;
            drawn += 1;
            println!(
                "trace={burst} frame={drawn} draw_ns={} root_ns={} request_ns={} prepaint_ns={} paint_ns={} rest_ns={}",
                draw.as_nanos(),
                root.as_nanos(),
                phases.request_layout.as_nanos(),
                phases.prepaint.as_nanos(),
                phases.paint.as_nanos(),
                rest.as_nanos()
            );
        }
        check(spans.next().is_none() && drawn == count, "incomplete-trace")
    }
}

// The display may coalesce several events into one draw. Gate on the actual
// hit target after every burst, not on one frame per scroll event.
pub(super) async fn stress(
    cx: &mut AsyncApp,
    list: AnyWindowHandle,
    p: Props,
    click: impl Fn(&mut AsyncApp),
) -> Check {
    let ex = cx.background_executor().clone();
    let initial = geometry(cx, list)?;
    let validate = |cx: &mut AsyncApp| {
        visible(cx, list, true)?;
        check(geometry(cx, list)? == initial, "geometry-changed")
    };
    let hist = |cx: &mut AsyncApp| {
        list.update(cx, |_, w, _| {
            w.frame_duration_snapshot().draw_duration_histogram
        })
        .map_err(|_| "list-closed")
    };
    let sibling = p.sibling.as_ref().ok_or("missing-sibling")?;
    check(sibling.get().0 > 0, "missing-initial-render")?;
    for burst in 1..=4 {
        validate(cx)?;
        let before = hist(cx)?;
        let builds = p.builds.get();
        let rendered = sibling.get().0;
        let trace = p.trace.as_ref().map(|trace| (trace, trace.begin()));
        let mut memory = Vec::new();
        let start = Instant::now();
        let cpu = cpu_seconds();
        for i in 0..STEPS {
            validate(cx)?;
            list.update(cx, |_, w, cx| scroll(w, cx))
                .map_err(|_| "list-closed")?;
            ex.timer(Duration::from_millis(8)).await;
            if i % 12 == 11 {
                memory.extend(metrics::footprint());
            }
        }
        check(
            phase("stress", start, cpu, &mut memory, STEPS, STEPS),
            "missing-cpu",
        )?;
        check(
            !cfg!(target_os = "macos") || memory.len() == STEPS / 12,
            "missing-memory",
        )?;
        ex.timer(Duration::from_millis(120)).await;
        validate(cx)?;
        let mut after = hist(cx)?;
        after.subtract(&before).map_err(|_| "draw-histogram")?;
        let roots = p.builds.get() - builds;
        let siblings = sibling.get().0 - rendered;
        println!(
            "burst={burst} events={STEPS} roots={roots} siblings={siblings} draws={} p50_us={} p95_us={}",
            after.len(),
            after.value_at_quantile(0.5) / 1000,
            after.value_at_quantile(0.95) / 1000
        );
        check(roots > 0 && !after.is_empty(), "no-draw")?;
        // A changed prop bypasses replay once. The next frame can populate
        // the cache, but the rest of the burst should reuse that sibling.
        check(siblings <= 1, "repeated-sibling-render")?;
        if let Some((trace, collector)) = trace {
            trace.finish(collector, list, burst, after.len())?;
        }
        p.selected.set(usize::MAX);
        click(cx);
        ex.timer(Duration::from_millis(150)).await;
        validate(cx)?;
        check(p.selected.get() == burst * STEPS, "wrong-click")?;
        p.source.set(burst);
        ex.timer(Duration::from_millis(150)).await;
        validate(cx)?;
        check(sibling.get().1 == burst, "stale-sibling")?;
        println!("clicked={} latest={burst}", p.selected.get());
    }
    Ok(())
}

fn tile_x(cx: &mut AsyncApp, motion: AnyWindowHandle) -> Check<f32> {
    motion
        .update(cx, |_, w, _| {
            let scale = w.scale_factor();
            w.painted_quads().into_iter().find_map(|q| {
                let bounds = q.bounds;
                (bounds.origin.y.0 == 0.
                    && bounds.size.width.0 == 20. * scale
                    && q.background == gpui::rgb(0xff0000).into())
                .then_some(bounds.origin.x.0 / scale)
            })
        })
        .map_err(|_| "motion-closed")?
        .ok_or("missing-tile")
}

pub(super) async fn run(
    cx: &mut AsyncApp,
    list: AnyWindowHandle,
    p: Props,
    click: impl Fn(&mut AsyncApp),
) -> Check {
    let ex = cx.background_executor().clone();
    let wait = |ms| ex.timer(Duration::from_millis(ms));
    let initial = geometry(cx, list)?;
    let mut bounds = visible(cx, list, true)?;
    bounds.origin.x = bounds.right() + px(40.);
    bounds.size = size(px(320.), px(280.));
    let state = Motion::Props::default();
    let inputs = state.clone();
    let motion: AnyWindowHandle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                show: true,
                ..Default::default()
            },
            move |w, cx| {
                w.set_window_title("Rui · finite motion");
                cx.new(|cx| Root::mount_with(Motion::render, inputs, w, cx))
            },
        )
        .await
        .map_err(|_| "motion-open")?
        .into();
    motion
        .update(cx, |_, w, _| w.activate_window())
        .map_err(|_| "motion-closed")?;
    wait(750).await;
    paired(cx, list, motion)?;
    check(tile_x(cx, motion)? == 0., "motion-initial")?;
    let frames = state.frames.get();
    let initial_draws = draws(cx, motion)?;
    let start = Instant::now();
    let cpu = cpu_seconds();
    let mut memory = Vec::new();
    state.target.set(100);
    motion
        .update(cx, |_, w, _| w.refresh())
        .map_err(|_| "motion-closed")?;
    let mut intermediate = false;
    for _ in 0..30 {
        wait(15).await;
        paired(cx, list, motion)?;
        let x = tile_x(cx, motion)?;
        intermediate |= x > 0. && x < 100.;
        memory.extend(metrics::footprint());
    }
    check(
        phase("motion-and-tail", start, cpu, &mut memory, 30, 30),
        "missing-cpu",
    )?;
    check(
        !cfg!(target_os = "macos") || memory.len() == 30,
        "missing-memory",
    )?;
    check(
        intermediate && tile_x(cx, motion)? == 100.,
        "incomplete-animation",
    )?;
    println!(
        "animation_builds={} draws={} final_x=100",
        state.frames.get() - frames,
        draws(cx, motion)? - initial_draws
    );
    wait(1800).await;
    let baseline = (
        draws(cx, motion)?,
        state.frames.get(),
        draws(cx, list)?,
        p.builds.get(),
    );
    memory.clear();
    let start = Instant::now();
    let cpu = cpu_seconds();
    for _ in 0..15 {
        wait(100).await;
        paired(cx, list, motion)?;
        memory.extend(metrics::footprint());
    }
    check(
        phase("settled-pair", start, cpu, &mut memory, 15, 15),
        "missing-cpu",
    )?;
    check(
        !cfg!(target_os = "macos") || memory.len() == 15,
        "missing-memory",
    )?;
    check(
        baseline
            == (
                draws(cx, motion)?,
                state.frames.get(),
                draws(cx, list)?,
                p.builds.get(),
            ),
        "not-idle",
    )?;
    list.update(cx, |_, w, _| w.activate_window())
        .map_err(|_| "list-closed")?;
    wait(500).await;
    scrolling(cx, list, motion, initial, true, &p).await?;
    click(cx);
    wait(200).await;
    check(p.selected.get() == STEPS, "focused-selection")?;
    motion
        .update(cx, |_, w, _| w.activate_window())
        .map_err(|_| "motion-closed")?;
    wait(500).await;
    scrolling(cx, list, motion, initial, false, &p).await?;
    let owner = Rc::downgrade(&state.frames);
    drop(state);
    motion
        .update(cx, |_, w, _| w.remove_window())
        .map_err(|_| "motion-closed")?;
    list.update(cx, |_, w, _| w.activate_window())
        .map_err(|_| "list-closed")?;
    wait(500).await;
    visible(cx, list, true)?;
    check(owner.upgrade().is_none(), "motion-retained")?;
    click(cx);
    wait(150).await;
    check(p.selected.get() == STEPS * 2, "inactive-selection")?;
    list.update(cx, |_, w, _| w.minimize_window())
        .map_err(|_| "list-closed")?;
    wait(2300).await;
    let minimized = |cx: &mut AsyncApp| {
        let hidden = list
            .update(cx, |_, w, _| {
                !w.is_visible() && !w.is_window_active() && !w.is_a11y_active()
            })
            .map_err(|_| "list-closed")?;
        check(hidden, "not-minimized")
    };
    minimized(cx)?;
    #[cfg(target_os = "macos")]
    verify_minimized(cx, list)?;
    let before = (draws(cx, list)?, p.builds.get());
    let source = p.source.clone();
    let start = Instant::now();
    ex.spawn(async move {
        for n in 1..=100_000 {
            source.set(n);
        }
    })
    .await;
    println!(
        "hidden_updates=100000 publish_us={}",
        start.elapsed().as_micros()
    );
    minimized(cx)?;
    let start = Instant::now();
    let cpu = cpu_seconds();
    memory.clear();
    for _ in 0..10 {
        wait(100).await;
        minimized(cx)?;
        memory.extend(metrics::footprint());
    }
    check(
        phase("minimized", start, cpu, &mut memory, 0, 10),
        "missing-cpu",
    )?;
    check(
        !cfg!(target_os = "macos") || memory.len() == 10,
        "missing-memory",
    )?;
    #[cfg(target_os = "macos")]
    verify_minimized(cx, list)?;
    check(
        before == (draws(cx, list)?, p.builds.get()) && p.last.get() == 0,
        "hidden-render",
    )?;
    // Minimizing the last window can also deactivate the application.
    // Model an explicit return to the app, as at startup. On macOS the
    // window-only request just calls makeKeyAndOrderFront.
    #[cfg(target_os = "macos")]
    cx.update(|cx| cx.activate(true));
    list.update(cx, |_, w, _| w.activate_window())
        .map_err(|_| "list-closed")?;
    wait(1400).await;
    visible(cx, list, true)?;
    check(
        p.last.get() == 100_000 && draws(cx, list)? > before.0,
        "stale-on-restore",
    )?;
    p.selected.set(usize::MAX);
    click(cx);
    wait(150).await;
    println!(
        "restored={} selected={} motion_released=true",
        p.last.get(),
        p.selected.get()
    );
    check(p.selected.get() == STEPS * 2, "restored-selection")
}
