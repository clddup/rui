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
fn edit_palette_in_drawer() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(super::Palette::render, w, cx));
    cx.simulate_resize(size(px(960.), px(610.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    click(cx, 710., 126.);
    assert!(has_button(cx, "应用"));
    for scale in [1., 1.25, 1.5, 2.] {
        cx.simulate_scale_factor_change(scale);
        cx.run_until_parked();
        assert!(has_button(cx, "修改 深湾"));
        cx.update(|w, _| {
            assert!(w.painted_quads().iter().any(|q| {
                let b = q.bounds;
                b.origin.x.0 == 600. * scale
                    && b.origin.y.0 == 0.
                    && b.size.width.0 == 360. * scale
                    && (b.size.height.0 - 610. * scale).abs() <= 1.
            }))
        });
    }
    // A draft dismissed by Escape must not change the exported palette.
    click(cx, 800., 220.);
    cx.simulate_keystrokes("end escape");
    cx.run_until_parked();
    assert!(!has_button(cx, "应用"));
    assert!(has_button(cx, "复制 #183952"));
    click(cx, 710., 126.);
    click(cx, 800., 180.);
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    click(cx, 905., 300.);
    assert!(!has_button(cx, "应用"));
    assert!(has_button(cx, "复制 #FF3952"));
    click(cx, 862., 40.);
    cx.update(|_, cx| {
        let css = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap();
        assert!(css.contains("--color-1: #FF3952;"));
    });
    click(cx, 907., 126.);
    assert!(has_button(cx, "复制 #203C35"));
    click(cx, 785., 126.);
    assert!(has_button(cx, "复制 #FF3952"));
    click(cx, 710., 126.);
    click(cx, 650., 300.);
    click(cx, 905., 300.);
    assert!(has_button(cx, "复制 #183952"));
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
