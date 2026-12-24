//! Opt-in, real desktop benchmark. Run both with and without --broad.
//! Do not cover the windows. Builds are per phase; GPUI statistics are
//! cumulative per window. A pass checks visibility and final values, not FPS.
use gpui::{Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use rui::{Store, native::Root};
use rui_consumer_tests::Readout;
use rui_kit::{TreeNode, TreeNodes};
use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

#[path = "support/metrics.rs"]
mod metrics;
use metrics::{footprint, report};

fn publish(data: Store<[u32; 3]>, seconds: u32) {
    let begin = Instant::now();
    for i in 1..=seconds * 250 {
        data.set([i, i / 250, i]);
        let deadline = Duration::from_millis(u64::from(i) * 4);
        std::thread::sleep(deadline.saturating_sub(begin.elapsed()));
    }
}

fn main() {
    let broad = std::env::args().any(|arg| arg == "--broad");
    let seconds = std::env::var("RUI_SAMPLE_SECONDS").map_or(15, |s| {
        s.parse::<u32>().expect("seconds must be an integer")
    });
    assert!((1..=3600).contains(&seconds));
    let rows =
        TreeNodes::new((0..100_000).map(|i| TreeNode::new(i.to_string(), format!("数据条目 {i}"))));
    let passed = Rc::new(Cell::new(false));
    let result = passed.clone();
    gpui_platform::application().run(move |cx| {
        rui::native::init(cx);
        let store = Store::default();
        let props = [false, true].map(|slow| Readout::Props {
            slow,
            broad,
            rows: rows.clone(),
            left: store.clone(),
            ..Default::default()
        });
        let mut windows = Vec::new();
        let hidden = Rc::new(Cell::new(false));
        for p in props.clone() {
            let mut bounds = Bounds::centered(None, size(px(344.), px(320.)), cx);
            bounds.origin.x += px(if p.slow { 182. } else { -182. });
            let options = WindowOptions {
                show: true,
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            };
            let flag = hidden.clone();
            windows.push(cx.open_window(options, move |w, cx| {
                let slow = p.slow;
                w.set_window_title(if slow {
                    "Rui · 低频"
                } else {
                    "Rui · 高频"
                });
                w.observe_window_visibility(move |state, _, _| {
                    if !state.is_visible() {
                        flag.set(true);
                    }
                    println!("slow={slow} visibility={state:?}");
                })
                .detach();
                cx.new(|cx| Root::mount_with(Readout::render, p, w, cx))
            }));
        }
        cx.spawn(async move |cx| {
            let mut handles = Vec::new();
            for window in windows {
                let Ok(handle) = window.await else {
                    cx.update(|cx| cx.quit());
                    return;
                };
                handles.push(handle);
            }
            cx.update(|cx| cx.activate(true));
            let executor = cx.background_executor().clone();
            let wait = |ms| executor.timer(Duration::from_millis(ms));
            let builds = || props.each_ref().map(|p| p.builds.take());
            let last = || props.each_ref().map(|p| p.last.get());
            wait(2200).await;
            println!("broad={broad} initial={:?} MB={:?}", builds(), footprint());
            hidden.set(false);
            let mut ok = true;
            for phase in ["unrelated", "burst", "stream", "idle"] {
                let start = Instant::now();
                match phase {
                    "unrelated" => {
                        for i in 1..=100 {
                            store.set([0, 0, i]);
                            wait(10).await;
                        }
                        wait(200).await;
                    }
                    "burst" => {
                        for i in 1..=10000 {
                            store.set([i, 0, 0]);
                        }
                        wait(300).await;
                        ok &= last() == [10000, 0];
                    }
                    "stream" => {
                        let data = store.clone();
                        let worker = std::thread::spawn(move || publish(data, seconds));
                        while !worker.is_finished() {
                            wait(1000).await;
                            println!(
                                "t={:.1} MB={:?} last={:?}",
                                start.elapsed().as_secs_f32(),
                                footprint(),
                                last()
                            );
                        }
                        ok &= worker.join().is_ok();
                        wait(500).await;
                        ok &= last() == [seconds * 250, seconds];
                    }
                    _ => wait(3200).await,
                }
                println!(
                    "phase={phase} builds={:?} last={:?} MB={:?}",
                    builds(),
                    last(),
                    footprint()
                );
                for (index, handle) in handles.iter().enumerate() {
                    ok &= handle
                        .update(cx, |_, w, _| report(index, w))
                        .unwrap_or(false);
                }
                ok &= !hidden.get();
                if !ok {
                    break;
                }
            }
            println!("passed={ok}");
            result.set(ok);
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
    if !passed.get() {
        std::process::exit(1)
    }
}
