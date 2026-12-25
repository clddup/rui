//! cargo run -p rui-core-probe --features metal-probe --example media
use gpui::{AppContext, HeadlessAppContext, px, size};
use rui::native::Root;
use std::sync::Arc;

fn main() {
    let platform = gpui_platform::current_platform(true);
    let mut app = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(rui::assets!().unwrap()),
        gpui_platform::current_headless_renderer,
    );
    app.update(rui::native::init);
    let window = app
        .open_window(size(px(320.), px(40.)), |w, cx| {
            cx.new(|cx| Root::mount(rui_core_probe::Media::render, w, cx))
        })
        .unwrap()
        .into();
    for scale in [1., 2.] {
        app.simulate_window_scale_factor_change(window, scale);
        app.run_until_parked();
        app.update_window(window, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        let frame = app.capture_screenshot(window).unwrap();
        let k = scale as u32;
        assert_eq!(frame.dimensions(), (320 * k, 40 * k));
        let red = [255, 0, 0, 255];
        let green = [0, 255, 0, 255];
        let blue = [0, 0, 255, 255];
        let white = [255; 4];
        // 2:1 source: red / green / blue with the central half green.
        for (x, y, expected) in [
            (5, 5, white),
            (5, 20, red),
            (20, 20, green),
            (35, 20, blue),
            (42, 2, white),
            (55, 5, green),
            (75, 20, green),
            (85, 5, red),
            (115, 20, blue),
            (140, 20, red),
            (180, 20, blue),
            // None: top-left, full size clipped at the right edge.
            (205, 5, red),
            (235, 20, green),
            (205, 36, white),
            // Scale-down: centered, no upscaling or bleed from the left.
            (244, 20, white),
            (252, 20, red),
            (280, 20, green),
            (307, 20, blue),
            (316, 20, white),
        ] {
            let pixel = frame.get_pixel(x * k, y * k).0;
            assert!(
                pixel.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 3),
                "scale={k} ({x},{y}) expected={expected:?}, actual={pixel:?}"
            );
        }
        println!("Media {k}x: five fits, circular crop, inherited and explicit icon color OK");
    }
    external(&mut app);
}

fn external(app: &mut HeadlessAppContext) {
    use gpui::{InputEvent, MouseButton, MouseDownEvent, MouseUpEvent, point};
    use rui_core_probe::ExternalImage;
    use std::fs;

    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("profile.json");
    let path = dir.path().join("头像.png");
    fs::write(&config, r#"{"avatar":"头像.png"}"#).unwrap();
    let props = ExternalImage::Props::open(config.clone());
    let avatar = props.avatar.clone();
    let window = app
        .open_window(size(px(360.), px(200.)), |w, cx| {
            cx.new(|cx| Root::mount_with(ExternalImage::render, props, w, cx))
        })
        .unwrap()
        .into();
    let check = |app: &mut HeadlessAppContext, expected| {
        app.run_until_parked();
        app.update_window(window, |_, w, cx| w.draw(cx).clear(cx))
            .unwrap();
        assert_eq!(
            app.capture_screenshot(window).unwrap().get_pixel(40, 40).0,
            expected
        );
    };
    let reload = |app: &mut HeadlessAppContext| {
        app.update_window(window, |_, w, cx| {
            let position = point(px(20.), px(96.));
            let button = MouseButton::Left;
            w.dispatch_event(
                MouseDownEvent {
                    position,
                    button,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            w.dispatch_event(
                MouseUpEvent {
                    position,
                    button,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        })
        .unwrap();
    };
    // Missing at startup: bundled fallback. Reload from the same filename,
    // including a failed replacement, then point the config elsewhere.
    check(app, [0, 255, 0, 255]);
    for color in [[255, 0, 0, 255], [0, 0, 255, 255]] {
        image::RgbaImage::from_pixel(8, 8, image::Rgba(color))
            .save(&path)
            .unwrap();
        reload(app);
        check(app, color);
    }
    let last = avatar.snapshot();
    fs::write(&path, b"broken").unwrap();
    reload(app);
    check(app, [0, 0, 255, 255]);
    assert_eq!(avatar.snapshot(), last);
    fs::write(
        dir.path().join("other.png"),
        include_bytes!("../src/assets/bands.png"),
    )
    .unwrap();
    fs::write(config, r#"{"avatar":"other.png"}"#).unwrap();
    reload(app);
    check(app, [0, 255, 0, 255]);
    assert_ne!(avatar.snapshot(), last);
    println!("External avatar: fallback, same-path reload, error retention, config switch OK");
}
