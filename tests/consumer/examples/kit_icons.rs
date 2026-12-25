//! cargo run -p rui-consumer-tests --features metal-probe --example kit_icons
use gpui::{AppContext, HeadlessAppContext, px, size};
use rui::native::Root;
use std::sync::Arc;

fn main() {
    let platform = gpui_platform::current_platform(true);
    let mut app = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(rui::Assets::default()),
        gpui_platform::current_headless_renderer,
    );
    app.update(rui::native::init);
    let window = app
        .open_window(size(px(72.), px(24.)), |w, cx| {
            cx.new(|cx| Root::mount(rui_consumer_tests::KitIcons::render, w, cx))
        })
        .unwrap()
        .into();
    for scale in [1, 2] {
        app.simulate_window_scale_factor_change(window, scale as f32);
        app.run_until_parked();
        app.update_window(window, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        let frame = app.capture_screenshot(window).unwrap();
        let mut hits = [0; 3];
        for (x, _, p) in frame.enumerate_pixels() {
            let [r, g, b, _] = p.0;
            match x / (24 * scale) {
                0 if r > 220 && g < 80 && b < 80 => hits[0] += 1,
                1 if b > 220 && g < 80 && r < 80 => hits[1] += 1,
                2 if r < 120 && g < 120 && b < 120 => hits[2] += 1,
                _ => {}
            }
        }
        assert!(hits.iter().all(|&n| n > 8), "{scale}x {hits:?}");
        println!("{scale}x search/settings/check: {hits:?} pixels with empty app assets");
    }
}
