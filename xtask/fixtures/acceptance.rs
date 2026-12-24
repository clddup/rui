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
fn tray_configuration_fails_before_launch_for_invalid_labels_or_unsupported_hosts() {
    use rui::{Application, Tray, Window};
    use std::io::ErrorKind;
    assert_eq!(Tray::supported(), cfg!(target_os = "macos"));
    let start = |tray| {
        Application::new()
            .tray(tray)
            .window(Window::new("consumer"), super::Palette::render)
            .try_run()
            .unwrap_err()
            .kind()
    };
    assert_eq!(start(Tray::new("  ")), ErrorKind::InvalidInput);
    assert_eq!(
        start(Tray::new("工具").labels("显示", "隐藏\n", "退出")),
        ErrorKind::InvalidInput
    );
    if !Tray::supported() {
        assert_eq!(start(Tray::new("工具")), ErrorKind::Unsupported);
    }
}

#[test]
fn migrated_native_consumer_uses_public_task_and_props_types() {
    use rui::{Callback, Task, elements::container};
    use rui_kit::{Row, Rows, Table};
    let _task = Task::<String>::run::<String, _>("read", async { String::new() }, |s, text| {
        *s = text;
    });
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount(
            |scope, (): ()| {
                let table = Table::Props {
                    disabled: false,
                    label: "Books".into(),
                    rows: Rows::new([Row::new("one", ["First"])]),
                    headers: vec!["Title".into()],
                    resizable: false,
                    sort: None,
                    on_sort: None,
                    value: String::new(),
                    on_change: Callback::new(|_| {}),
                    height: 120.,
                };
                let mut children = rui::Children::default();
                children.push(scope.child(1, Table::render, table));
                let props = container::Props {
                    children,
                    style: Default::default(),
                    on_click: None,
                    commands: None,
                    on_command: None,
                    on_drop_files: None,
                    drag_over_color: None,
                };
                scope.returned(0, container, props)
            },
            w,
            cx,
        )
    });
    cx.run_until_parked();
}

#[test]
fn palette_recomputes_render_locals_on_every_activation() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(super::Palette::render, w, cx));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    // Text runs aren't separate accessibility nodes. The button announces
    // the same two render locals that supply the visible text.
    assert_eq!(names(cx, "Button"), ["下一组：海盐落日，1 / 3"]);
    cx.simulate_keystrokes("tab");
    for expected in [
        "下一组：山野来信，2 / 3",
        "下一组：蓝调时刻，3 / 3",
        "下一组：海盐落日，1 / 3",
        "下一组：山野来信，2 / 3",
    ] {
        cx.simulate_keystrokes("enter");
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse("enter").unwrap(),
        });
        cx.run_until_parked();
        assert_eq!(names(cx, "Button"), [expected]);
    }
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
fn child_window_replies_without_retaining_the_launcher() {
    use gpui::VisualContext;
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(super::WindowDesk::render, w, cx));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    click(cx, 20., 20.);
    let parent = cx.window_handle();
    let child = app.windows().into_iter().find(|w| *w != parent).unwrap();
    let mut desk = VisualTestContext::from_window(parent, &app);
    let mut inbox = VisualTestContext::from_window(child, &app);
    inbox.update(|w, _| w.activate_window());
    inbox.simulate_accessibility_activation();
    inbox.run_until_parked();
    click(&mut inbox, 20., 16.);
    assert_eq!(app.update(|cx| cx.active_window()), Some(child));
    assert!(
        names(&mut desk, "Button")
            .iter()
            .any(|label| label == "已归档 1")
    );
    assert_eq!(desk.window_title().as_deref(), Some("已归档 1"));
    assert_eq!(inbox.window_title().as_deref(), Some("收件箱"));
    assert!(!inbox.simulate_close());
    desk.update(|w, _| w.remove_window());
    desk.run_until_parked();
    assert!(inbox.simulate_close(), "parent no longer owns the guard");
    click(&mut inbox, 20., 16.);
    assert_eq!(app.windows(), [child]);
    assert_eq!(names(&mut inbox, "Button"), ["再次归档", "归档计数 2"]);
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
