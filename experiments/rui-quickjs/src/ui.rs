use crate::cart;
use rui::native::{
    Root,
    gpui::{Bounds, WindowBounds, WindowOptions, px, size},
};
use std::time::Duration;
include!("widgets.rs");

pub fn open() {
    let verify = std::env::args().any(|s| s == "--verify");
    let mode = if std::env::args().any(|s| s == "--native") {
        Mode::Rust
    } else if std::env::args().any(|s| s == "--schedule") {
        Mode::Schedule
    } else {
        Mode::Proxy
    };
    gpui_platform::application().run(move |cx| {
        rui::native::init(cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let model = Model::new(mode, cx);
        let props = cart::Props(model.clone());
        let bounds = Bounds::centered(None, size(px(420.), px(308.)), cx);
        let pending = cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                show: true,
                ..Default::default()
            },
            move |window, cx| {
                window.set_window_title(match mode {
                    Mode::Proxy => "Rui · Rust + QuickJS",
                    Mode::Schedule => "Rui · QuickJS 调度",
                    Mode::Rust => "Rui · Rust",
                });
                cx.new(|cx| Root::mount_with(cart::render, props, window, cx))
            },
        );
        cx.spawn(async move |cx| {
            let window = pending.await.unwrap();
            cx.update(|cx| cx.activate(true));
            if verify {
                // Simulate one price feed on a worker thread. Never enter JS
                // there: pass only the price, not the component or its State.
                let price = std::thread::spawn(|| 28u32);
                let mut price = Some(price);
                let expected = [
                    ["2", "25", "50", "¥50", "0"],
                    ["3", "25", "75", "¥70", "0"],
                    ["3", "28", "84", "¥79", "1"],
                    ["2", "28", "56", "¥56", "1"],
                ];
                for (step, expected) in expected.iter().enumerate() {
                    let mut seen = false;
                    for _ in 0..60 {
                        cx.background_executor()
                            .timer(Duration::from_millis(100))
                            .await;
                        let visible = window
                            .update(cx, |_, window, _| window.is_visible())
                            .unwrap();
                        if visible
                            && cx.update(|cx| {
                                model.labels.iter().zip(expected).all(|(label, want)| {
                                    label.read(cx).painted.as_deref() == Some(*want)
                                })
                            })
                        {
                            seen = true;
                            break;
                        }
                    }
                    assert!(seen, "step {step}: window not visible or stale labels");
                    println!("visible step={step} rendered={expected:?}");
                    cx.background_executor()
                        .timer(Duration::from_millis(1250))
                        .await;
                    cx.update(|cx| match step {
                        0 => model.callback(1).emit((), cx),
                        1 => {
                            let next = price.take().unwrap().join().unwrap();
                            model.update(cx, |m| {
                                m.publish(|s| {
                                    s.price = next;
                                    s.revision += 1
                                })
                            });
                        }
                        2 => model.callback(0).emit((), cx),
                        _ => {
                            println!("PASS visible Rust State and native labels {mode:?}");
                            cx.quit()
                        }
                    });
                }
            }
        })
        .detach();
    })
}
