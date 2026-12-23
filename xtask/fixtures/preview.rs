//! Executed only in a disposable standalone fixture by `cargo rui dev --live`.
use gpui::{Modifiers, TestAppContext, point, px, rgb};
use rui::native::{Root, init};
use std::{
    fs,
    time::{Duration, Instant},
};

rui::components!();

fn main() {
    let template = std::env::var_os("RUI_TEST_TEMPLATE").unwrap();
    assert_eq!(
        std::fs::canonicalize(&template).unwrap(),
        std::fs::canonicalize("src/Live.rui").unwrap()
    );
    let before = include_str!("Live.rui");
    assert_eq!(fs::read_to_string(&template).unwrap(), before);
    let mut app = TestAppContext::single();
    app.update(init);
    let executor = app.executor();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(Live::render, w, cx));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let outside = point(px(16.), px(80.));
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    cx.run_until_parked();
    // Raw GPUI text runs are not independent AX nodes. Measure the background
    // of a shrink-to-content text element rather than its parent's AX label.
    let text_width = |cx: &mut gpui::VisualTestContext| {
        cx.update(|w, _| {
            w.painted_quads()
                .iter()
                .find(|q| q.background == rgb(0xab471c).into())
                .unwrap()
                .bounds
                .size
                .width
                .0
        })
    };
    let initial_width = text_width(cx);
    assert!(initial_width > 0.);
    let color = |cx: &mut gpui::VisualTestContext, value| {
        cx.update(|w, cx| {
            // A simulated pointer move can precede the next platform frame.
            w.draw(cx).clear(cx);
            w.painted_quads()
                .iter()
                .any(|q| q.background == rgb(value).into())
        })
    };
    assert!(color(cx, 0x098765));
    let inside = point(px(16.), px(12.));
    cx.simulate_mouse_move(inside, None, Modifiers::none());
    cx.run_until_parked();
    assert!(color(cx, 0x12adef));
    cx.simulate_click(inside, Modifiers::none());
    cx.simulate_mouse_move(outside, None, Modifiers::none());
    cx.run_until_parked();
    fs::write(
        &template,
        before
            .replace("098765", "4285ff")
            .replace("12adef", "45ff98")
            .replace("前", "刷新后的标题"),
    )
    .unwrap();
    let start = Instant::now();
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(12),
            "live repaint timed out"
        );
        executor.advance_clock(Duration::from_millis(180));
        cx.run_until_parked();
        if cx.update(|w, _| {
            w.painted_quads()
                .iter()
                .any(|q| q.background == rgb(0x4285ff).into())
        }) {
            break;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
    cx.update(|w, _| {
        let tree = w.debug_a11y_tree_json().unwrap();
        assert!(tree.contains("Count 1"), "state lost: {tree}");
    });
    assert!(text_width(cx) > 3. * initial_width);
    cx.simulate_mouse_move(inside, None, Modifiers::none());
    cx.run_until_parked();
    assert!(color(cx, 0x45ff98));
}
