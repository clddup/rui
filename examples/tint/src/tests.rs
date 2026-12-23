use gpui::{TestAppContext, VisualTestContext, point, px, size};
use rui::native::{Root, init};

fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_click(point(px(x), px(y)), Default::default());
    cx.run_until_parked();
}

fn has_button(cx: &mut VisualTestContext, label: &str) -> bool {
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        let tree: serde_json::Value =
            serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap();
        tree["nodes"]
            .as_object()
            .unwrap()
            .values()
            .any(|node| node["aria"]["role"] == "Button" && node["aria"]["label"] == label)
    })
}

#[test]
fn palette_locals_refresh_on_navigation_and_format_changes() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(super::Palette::render, w, cx));
    cx.simulate_resize(size(px(960.), px(610.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    for hex in ["183952", "203C35", "622745", "17224B", "533631", "372F50"] {
        assert!(has_button(cx, &format!("复制 #{hex}")), "{hex}");
        click(cx, 907., 126.);
    }
    assert!(has_button(cx, "复制 #183952"));
    // TestAppContext's clipboard is an in-memory item, not the desktop pasteboard.
    let copied = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|i| i.text()))
    };
    click(cx, 90., 240.);
    assert_eq!(copied(cx).as_deref(), Some("#183952"));
    click(cx, 754., 40.);
    assert!(has_button(cx, "复制 rgb(24, 57, 82)"));
    click(cx, 90., 240.);
    assert_eq!(copied(cx).as_deref(), Some("rgb(24, 57, 82)"));
    click(cx, 862., 40.);
    assert_eq!(
        copied(cx).unwrap(),
        ":root {\n  --color-1: rgb(24, 57, 82);\n  --color-2: rgb(34, 124, 128);\n  --color-3: rgb(147, 205, 190);\n  --color-4: rgb(255, 213, 143);\n  --color-5: rgb(244, 119, 94);\n}"
    );
    cx.simulate_resize(size(px(790.), px(500.)));
    cx.run_until_parked();
    click(cx, 737., 126.);
    assert!(has_button(cx, "复制 rgb(32, 60, 53)"));
}
