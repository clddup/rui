// Run on the main thread. Use the same generated component and scripts as the app.
#[cfg(target_os = "macos")]
#[path = "../src/bridge.rs"]
mod bridge;
#[cfg(target_os = "macos")]
#[path = "../src/cart.rs"]
mod cart;
#[cfg(target_os = "macos")]
mod app {
    include!(concat!(env!("OUT_DIR"), "/app.rs"));
}
#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use gpui::{
        AppContext, HeadlessAppContext, InputEvent, MouseButton, MouseDownEvent, MouseUpEvent,
        point, px, size,
    };
    use std::sync::Arc;
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    cx.update(rui::native::init);
    let w = cx.open_window(size(px(380.), px(216.)), |window, cx| {
        cx.new(|cx| rui::native::Root::mount(app::render, window, cx))
    })?;
    let w = w.into();
    cx.run_until_parked();
    std::fs::create_dir_all("target")?;
    for (name, click) in [
        ("before", None),
        ("after", Some((336., 76.))),
        ("gift", Some((336., 118.))),
        ("reset", Some((336., 178.))),
    ] {
        if let Some((x, y)) = click {
            let position = point(px(x), px(y));
            let button = MouseButton::Left;
            cx.update_window(w, |_, w, cx| {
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
        }
        cx.update_window(w, |_, w, cx| w.draw(cx).clear(cx))?;
        cx.capture_screenshot(w)?
            .save(format!("target/{name}.png"))?;
    }
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("This preview uses macOS Metal");
}
