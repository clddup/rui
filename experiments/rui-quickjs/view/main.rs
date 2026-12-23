mod cart {
    include!(concat!(env!("OUT_DIR"), "/view.rs"));
}
mod pricing;
mod proxy;
#[path = "../src/widgets.rs"]
mod ui;
use proxy::{Machine, Mode};
use rui::native::{
    Root,
    gpui::{App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size},
};
use std::time::Duration;

fn step(model: &std::rc::Rc<ui::Model>, index: usize, cx: &mut App) {
    match index {
        0 => model.callback(2).emit((), cx),
        1 | 4 => model.callback(0).emit((), cx),
        2 | 5 => model.callback(1).emit((), cx),
        3 => model.update(cx, |m| m.publish(|s| s.revision += 1)),
        _ => unreachable!(),
    }
}

fn main() {
    let mode = if std::env::args().any(|s| s == "--opaque") {
        Mode::Opaque
    } else {
        Mode::Tracked
    };
    let verify = std::env::args().any(|s| s == "--verify");
    if std::env::args().any(|s| s == "--bench") {
        bench();
        return;
    }
    gpui_platform::application().run(move |cx| {
        rui::native::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let model = ui::Model::new(mode, cx);
        let props = cart::Props(model.clone());
        let bounds = Bounds::centered(None, size(px(388.), px(352.)), cx);
        let pending = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                show: true,
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title(if mode == Mode::Opaque {
                    "Rui · 普通 Rust 方法"
                } else {
                    "Rui · 追踪 Rust 读取"
                });
                cx.new(|cx| Root::mount_with(cart::render, props, window, cx))
            },
        );
        cx.spawn(async move |cx| {
            let window = pending.await.unwrap();
            cx.update(|cx| cx.activate(true));
            if !verify {
                return;
            }
            for (i, expected) in ["50", "50", "81", "81", "81", "52", "54"]
                .iter()
                .enumerate()
            {
                let mut seen = false;
                for _ in 0..60 {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    if window.update(cx, |_, w, _| w.is_visible()).unwrap()
                        && cx.update(|cx| {
                            let m = model.machine.borrow();
                            model
                                .labels
                                .iter()
                                .zip(&m.values)
                                .all(|(label, v)| label.read(cx).painted.as_ref() == Some(v))
                        })
                    {
                        seen = true;
                        break;
                    }
                }
                assert!(seen, "not visible or stale labels at step {i}");
                {
                    let m = model.machine.borrow();
                    assert_eq!(m.values[4], *expected);
                    assert_eq!(m.values[5], *expected);
                    let deps = if (2..5).contains(&i) { 12 } else { 11 };
                    assert_eq!(m.deps[4], deps);
                    assert_eq!(m.deps[5], if mode == Mode::Opaque { 31 } else { deps });
                    println!(
                        "visible {i} amount={expected} masks={:?} runs={:?}",
                        &m.deps[4..6],
                        &m.reads[4..6]
                    );
                }
                cx.background_executor()
                    .timer(Duration::from_millis(780))
                    .await;
                if i < 6 {
                    cx.update(|cx| step(&model, i, cx));
                }
            }
            let m = model.machine.borrow();
            assert_eq!(m.reads[4], 4);
            assert_eq!(m.reads[5], if mode == Mode::Opaque { 7 } else { 4 });
            println!("PASS {mode:?}");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

fn bench() {
    use std::{hint::black_box, time::Instant};
    println!("trial,mode,ns_per_push,js_runs,rust_runs");
    for trial in 0..15 {
        let mut modes = [Mode::Opaque, Mode::Tracked];
        if trial % 2 == 1 {
            modes.reverse()
        }
        for mode in modes {
            let mut m = Machine::new(mode);
            let start = Instant::now();
            for i in 1..=12000 {
                black_box(m.publish(|s| match i % 4 {
                    0 => s.flat = !s.flat,
                    1 => s.price += 1,
                    2 => s.fixed += 1,
                    _ => s.revision += 1,
                }));
            }
            let dt = start.elapsed().as_nanos() as f64 / 12000.;
            assert_eq!(m.values[4], m.values[5]);
            if trial >= 3 {
                println!(
                    "{},{mode:?},{dt:.2},{},{}",
                    trial - 3,
                    m.reads[4] - 1,
                    m.reads[5] - 1
                );
            }
        }
    }
}
