#[path = "../src/bridge.rs"]
mod bridge;
#[path = "../src/cart.rs"]
mod cart;
mod script {
    include!(concat!(env!("OUT_DIR"), "/app.rs"));
}
mod native {
    include!(concat!(env!("OUT_DIR"), "/native.rs"));
}

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use gpui::{
        AppContext, HeadlessAppContext, InputEvent, MouseButton, MouseDownEvent, MouseUpEvent,
        point, px, size,
    };
    use std::{sync::Arc, time::Instant};
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    cx.update(rui::native::init);
    let bounds = size(px(380.), px(216.));
    let rust = cx
        .open_window(bounds, |w, cx| {
            cx.new(|cx| rui::native::Root::mount(native::render, w, cx))
        })?
        .into();
    let js = cx
        .open_window(bounds, |w, cx| {
            cx.new(|cx| rui::native::Root::mount(script::render, w, cx))
        })?
        .into();
    // A second simultaneous TSX root shares the JS engine but not its cart.
    let sibling = cx
        .open_window(bounds, |w, cx| {
            cx.new(|cx| rui::native::Root::mount(script::render, w, cx))
        })?
        .into();
    cx.run_until_parked();
    let cases = [("native", rust), ("script", js)];
    let steps = [("add", 76.), ("gift", 118.), ("reset", 178.)];
    let mut results = Vec::new();
    let dir = std::path::Path::new("target/shared");
    std::fs::create_dir_all(dir)?;
    let mut snapshots = Vec::new();
    for round in 0..=22 {
        for (name, win) in if round % 2 == 0 {
            cases
        } else {
            [cases[1], cases[0]]
        } {
            if round == 0 {
                cx.update_window(win, |_, w, cx| w.draw(cx).clear(cx))?;
                snapshots.push(cx.capture_screenshot(win)?);
            }
            for _ in 0..if round == 0 { 1 } else { 25 } {
                for (step, y) in steps {
                    let position = point(px(336.), px(y));
                    let button = MouseButton::Left;
                    let start = Instant::now();
                    cx.update_window(win, |_, w, cx| {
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
                    })?;
                    cx.run_until_parked();
                    cx.update_window(win, |_, w, cx| w.draw(cx).clear(cx))?;
                    let elapsed = start.elapsed();
                    if round > 2 {
                        results.push(format!("{round},{name},{step},{}", elapsed.as_nanos()));
                    }
                    if round == 0 {
                        snapshots.push(cx.capture_screenshot(win)?);
                        if name == "script" {
                            cx.update_window(sibling, |_, w, cx| w.draw(cx).clear(cx))?;
                            assert!(
                                cx.capture_screenshot(sibling)? == snapshots[0],
                                "sibling changed at {step}"
                            );
                        }
                    }
                }
            }
            if round > 0 {
                let actual = cx.capture_screenshot(win)?;
                assert!(actual == snapshots[0], "reset mismatch, {round} {name}");
            }
        }
        if round == 0 {
            for (k, step) in ["start", "add", "gift", "reset"].into_iter().enumerate() {
                for (i, (name, _)) in cases.iter().enumerate() {
                    snapshots[k + 4 * i].save(dir.join(format!("{name}-{step}.png")))?;
                }
                assert!(snapshots[k] == snapshots[k + 4], "pixel mismatch at {step}");
            }
            assert!(
                snapshots[0] == snapshots[3]
                    && snapshots[0] != snapshots[1]
                    && snapshots[1] != snapshots[2]
            );
        }
    }
    std::fs::write(dir.join("frames.csv"), results.join("\n"))?;
    println!("Matched frames; {} timed clicks", results.len());
    Ok(())
}
#[cfg(not(target_os = "macos"))]
fn main() {
    panic!("requires Metal");
}
