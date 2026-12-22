use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px, rgb, size};
use rui::native::{Root, init};
use rui_kit::Theme;
fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_click(point(px(x), px(y)), Modifiers::none());
    cx.run_until_parked();
}
fn names(cx: &mut VisualTestContext, role: &str) -> Vec<String> {
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        let tree: serde_json::Value =
            serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap();
        let mut v: Vec<_> = tree["nodes"]
            .as_object()
            .unwrap()
            .values()
            .map(|n| &n["aria"])
            .filter(|a| a["role"] == role)
            .map(|a| a["label"].as_str().unwrap().to_owned())
            .collect();
        v.sort();
        v
    })
}
#[test]
fn external_library_theme_and_callbacks() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(super::Inbox::render, w, cx));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    for (n, theme) in [(0, Theme::light()), (1, Theme::dark()), (2, Theme::light())] {
        cx.simulate_mouse_move(point(px(340.), px(120.)), None, Modifiers::none());
        assert_eq!(
            names(cx, "Button"),
            vec![
                String::from(if n == 0 { "归档" } else { "再次归档" }),
                format!("归档计数 {n}")
            ]
        );
        cx.update(|w, _| {
            let quads = w.painted_quads();
            assert!(
                quads
                    .iter()
                    .any(|q| q.bounds.origin.y.0 == 0. && q.background == rgb(theme.accent).into())
            );
            assert!(
                quads
                    .iter()
                    .any(|q| q.bounds.origin.y.0 == 32. * w.scale_factor()
                        && q.border_color == rgb(theme.accent).into())
            );
        });
        if n < 2 {
            click(cx, 20., 16. + 32. * n as f32);
            click(cx, 20., 80.);
        }
    }
    click(cx, 20., 16.);
    assert_eq!(names(cx, "Button"), ["再次归档", "归档计数 3"]);
}
#[test]
fn open_focus_and_guard_a_secondary_window_from_template_events() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(super::WindowDesk::render, w, cx));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    assert_eq!(cx.update(|_, cx| cx.windows().len()), 1);
    for (y, status) in [
        (20., "已打开"),
        (20., "已聚焦"),
        (60., "再次点击以放弃草稿"),
    ] {
        click(cx, 20., y);
        assert_eq!(cx.update(|_, cx| cx.windows().len()), 2);
        assert!(names(cx, "Button").iter().any(|name| name == status));
    }
    click(cx, 20., 60.);
    assert_eq!(cx.update(|_, cx| cx.windows().len()), 1);
    assert_eq!(names(cx, "Button"), ["收件箱"]);
}

#[test]
fn generated_starter_checklist() {
    fn assert_checks(cx: &mut VisualTestContext, expected: &[(&str, &str)]) {
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            let tree: serde_json::Value =
                serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap();
            let mut checks: Vec<_> = tree["nodes"]
                .as_object()
                .unwrap()
                .values()
                .map(|n| &n["aria"])
                .filter(|a| a["role"] == "CheckBox")
                .map(|a| (a["label"].as_str().unwrap(), a["toggled"].as_str().unwrap()))
                .collect();
            checks.sort_unstable();
            assert_eq!(checks, expected);
        });
    }

    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(super::App::render, w, cx));
    cx.simulate_resize(size(px(520.), px(320.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    assert_checks(cx, &[]);
    click(cx, 100., 78.);
    cx.simulate_input("记录一");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_checks(cx, &[("全选", "False"), ("记录一", "False")]);
    click(cx, 30., 126.);
    assert_checks(cx, &[("全选", "True"), ("记录一", "True")]);

    click(cx, 100., 78.);
    cx.simulate_input("记录二");
    cx.run_until_parked();
    click(cx, 470., 78.);
    let mixed = [("全选", "Mixed"), ("记录一", "True"), ("记录二", "False")];
    assert_checks(cx, &mixed);
    click(cx, 30., 298.);
    assert_checks(
        cx,
        &[("全选", "True"), ("记录一", "True"), ("记录二", "True")],
    );
    click(cx, 30., 298.);
    assert_checks(
        cx,
        &[("全选", "False"), ("记录一", "False"), ("记录二", "False")],
    );

    click(cx, 30., 126.);
    assert_checks(cx, &mixed);
    click(cx, 470., 298.);
    assert_checks(cx, &[("全选", "False"), ("记录二", "False")]);
    click(cx, 30., 298.);
    click(cx, 470., 298.);
    assert_checks(cx, &[]);
}
