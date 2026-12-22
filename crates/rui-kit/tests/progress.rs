use gpui::{TestAppContext, px, rgb, size};
use rui::native::{Root, init};
use rui_kit::Progress;

#[test]
fn fill_width_tracks_the_clamped_percentage_including_invalid_values() {
    for (value, expected) in [(f32::NAN, 0.), (-2., 0.), (25., 0.25), (150., 1.)] {
        let mut app = TestAppContext::single();
        app.update(init);
        let props = Progress::Props {
            label: "Import".into(),
            value,
        };
        let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(Progress::render, props, w, cx));
        cx.simulate_resize(size(px(400.), px(100.)));
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let quads = window.painted_quads();
            let width = |color| {
                quads
                    .iter()
                    .find(|q| q.background == rgb(color).into())
                    .map_or(0., |q| q.bounds.size.width.0)
            };
            let track = width(rui_kit::Theme::light().edge);
            assert!(track > 0.);
            assert_eq!(
                width(rui_kit::Theme::light().accent),
                track * expected,
                "value {value}"
            );
        });
    }
}
