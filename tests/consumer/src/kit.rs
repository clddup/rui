use super::Preferences;
use gpui::{KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, point, px};
use rui::native::{Root, init};
use std::{cell::RefCell, rc::Rc};

fn preferences(duplicate: bool, run: impl FnOnce(&mut VisualTestContext, &RefCell<Vec<String>>)) {
    let mut app = TestAppContext::single();
    app.update(init);
    let log = Rc::new(RefCell::new(Vec::new()));
    let props = Preferences::Props {
        log: log.clone(),
        duplicate,
    };
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(Preferences::render, props, w, cx));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    run(cx, &log);
}

fn click(cx: &mut VisualTestContext, y: f32) {
    cx.simulate_click(point(px(12.), px(y)), Modifiers::none());
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_keystrokes(key);
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).unwrap(),
    });
    cx.run_until_parked();
}

#[test]
fn controlled_updates_can_be_accepted_or_rejected_by_the_parent() {
    preferences(false, |cx, log| {
        // Inline checkbox (17.5), switch (20), three radios and tabs (4 × 32).
        for y in [9., 28., 9., 28., 174., 174.] {
            click(cx, y);
        }
        assert_eq!(
            *log.borrow(),
            [
                "sync:true",
                "compact:true",
                "sync:false",
                "compact:false",
                "reject:true",
                "reject:true"
            ]
        );
    });
}

#[test]
fn disabled_controls_do_not_activate_the_parent_or_their_own_handlers() {
    preferences(false, |cx, log| {
        // Aim inside each disabled control, then the parent-only area below.
        for y in [192., 211., 237., 269.] {
            click(cx, y);
            assert!(log.borrow().is_empty(), "disabled control at y={y}");
        }
        click(cx, 302.);
        assert_eq!(*log.borrow(), ["parent"]);
    });
}

#[test]
fn radio_selection_follows_focus_but_tabs_require_activation() {
    preferences(false, |cx, log| {
        for key in ["tab", "space", "tab", "enter", "tab", "down"] {
            press(cx, key);
        }
        assert_eq!(*log.borrow(), ["sync:true", "compact:true", "format:c/:"]);
        // Selection reversed both lists. Focus must still belong to the same ID.
        press(cx, "down");
        assert_eq!(log.borrow().last().unwrap(), "format:a");
        press(cx, "tab");
        press(cx, "right");
        assert_eq!(log.borrow().len(), 4);
        press(cx, "enter");
        assert_eq!(log.borrow().last().unwrap(), "tab:c/:");
        press(cx, "space");
        assert_eq!(log.borrow().len(), 5);
        press(cx, "right");
        press(cx, "space");
        assert_eq!(log.borrow().last().unwrap(), "tab:a");
        press(cx, "tab");
        press(cx, "space");
        assert_eq!(log.borrow().last().unwrap(), "reject:true");
    });
}

#[test]
fn reverse_traversal_skips_disabled_groups_and_tracks_a_dynamic_checkbox() {
    preferences(false, |cx, log| {
        for key in [
            "tab",
            "tab",
            "space",
            "shift-tab",
            "shift-tab",
            "right",
            "enter",
        ] {
            press(cx, key);
        }
        assert_eq!(*log.borrow(), ["compact:true", "tab:c/:"]);
        // The read-only checkbox becomes enabled when sync is enabled.
        for key in ["tab", "space", "shift-tab", "space"] {
            press(cx, key);
        }
        assert_eq!(
            *log.borrow(),
            ["compact:true", "tab:c/:", "sync:true", "reject:true"]
        );
    });
}

#[test]
fn changing_context_preserves_caret_and_does_not_restyle_siblings() {
    use super::ThemeField;
    let mut app = TestAppContext::single();
    app.update(init);
    let values = Rc::new(RefCell::new(Vec::new()));
    let output = values.clone();
    let props = ThemeField::Props {
        report: rui::Callback::new(move |v| output.borrow_mut().push(v)),
    };
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(ThemeField::render, props, w, cx));
    cx.simulate_click(point(px(90.), px(34.)), Modifiers::none());
    for key in ["a", "b", "left", "x"] {
        cx.simulate_keystrokes(key);
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }
    cx.run_until_parked();
    assert_eq!(*values.borrow(), ["a", "ab", "axb"]);
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        for theme in [rui_kit::Theme::light(), rui_kit::Theme::dark()] {
            assert!(
                window
                    .painted_quads()
                    .iter()
                    .any(|quad| quad.background == gpui::rgb(theme.panel).into()
                        && quad.bounds.size.width.0 / window.scale_factor() == 300.)
            );
        }
    });
    cx.simulate_keystrokes("y");
    assert_eq!(values.borrow().last().unwrap(), "axyb");
}

fn accessible_names(cx: &mut VisualTestContext, role: &str) -> Vec<String> {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let json = window
            .debug_a11y_tree_json()
            .expect("active accessibility tree");
        let tree: serde_json::Value = serde_json::from_str(&json).unwrap();
        let mut names: Vec<_> = tree["nodes"]
            .as_object()
            .unwrap()
            .values()
            .map(|node| &node["aria"])
            .filter(|aria| aria["role"] == role)
            .map(|aria| {
                aria["label"]
                    .as_str()
                    .expect("missing accessible name")
                    .to_owned()
            })
            .collect();
        names.sort();
        names
    })
}

#[test]
fn button_names_update_even_when_the_action_becomes_disabled() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(super::Semantics::render, w, cx));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    assert_eq!(accessible_names(cx, "Button"), ["保存", "添加项目"]);
    assert_eq!(accessible_names(cx, "TextInput"), ["标题"]);
    click(cx, 18.);
    assert_eq!(accessible_names(cx, "Button"), ["已保存", "添加项目"]);
    assert_eq!(accessible_names(cx, "TextInput"), ["输入标题"]);
}

#[test]
fn editing_modes_and_busy_buttons_update_in_place() {
    use super::ControlModes;
    use gpui::rgb;
    use rui::Callback;
    let mut app = TestAppContext::single();
    app.update(init);
    let log = Rc::new(RefCell::new(Vec::new()));
    let record = |event| {
        let log = log.clone();
        Callback::new(move |()| log.borrow_mut().push(event))
    };
    let props = ControlModes::Props {
        submit: record("enter"),
        action: record("save"),
        edit: Callback::new(|_| panic!("locked editor emitted an edit")),
    };
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(ControlModes::render, props, w, cx));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let inspect = |cx: &mut VisualTestContext, enabled: bool, editable: bool, focusable: bool| {
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            let tree: serde_json::Value =
                serde_json::from_str(&w.debug_a11y_tree_json().unwrap()).unwrap();
            let action = |name: &str, action: &str| {
                let aria = tree["nodes"]
                    .as_object()
                    .unwrap()
                    .values()
                    .map(|n| &n["aria"])
                    .find(|a| a["label"] == name)
                    .unwrap_or_else(|| panic!("missing {name}"));
                aria["on_action"]
                    .as_array()
                    .is_some_and(|actions| actions.iter().any(|a| a == action))
            };
            assert_eq!(action("Editor", "SetValue"), editable);
            assert_eq!(action("Editor", "Focus"), focusable);
            assert_eq!(action("Save draft", "Click"), enabled);
            let quads = w.painted_quads();
            let button = quads
                .iter()
                .find(|q| {
                    q.bounds.origin.y.0 == 32. * w.scale_factor()
                        && q.bounds.size.height.0 == 32. * w.scale_factor()
                })
                .expect("button geometry");
            if enabled {
                assert_eq!(
                    button.border_color,
                    rgb(rui_kit::Theme::light().danger).into()
                );
            } else {
                assert_eq!(
                    button.border_color,
                    rgb(rui_kit::Theme::light().edge).into()
                );
                assert_eq!(button.border_widths.top.0, w.scale_factor());
            }
            button.bounds
        })
    };
    let border = |cx: &mut VisualTestContext, color| {
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            let quads = w.painted_quads();
            let field = quads
                .iter()
                .find(|q| q.background == rgb(0xeffaff).into())
                .expect("field surface");
            assert!(
                quads.iter().any(|q| q.bounds == field.bounds
                    && q.border_color == rgb(color).into()
                    && q.border_widths.top.0 == w.scale_factor()),
                "border {color:x}"
            );
        })
    };
    cx.simulate_mouse_move(point(px(290.), px(120.)), None, Modifiers::none());
    let bounds = inspect(cx, true, true, true);
    border(cx, 0x228844);
    press(cx, "tab");
    border(cx, 0x883366);
    press(cx, "enter");
    press(cx, "tab");
    press(cx, "space");
    assert_eq!(*log.borrow(), ["enter", "save"]);
    // Saving entered loading without moving focus. Repeated activation must
    // not dispatch a second save, even before tabbing away.
    assert_eq!(inspect(cx, false, false, true), bounds);
    press(cx, "enter");
    press(cx, "space");
    assert_eq!(*log.borrow(), ["enter", "save"]);
    for focusable in [true, false] {
        if !focusable {
            click(cx, 80.);
        }
        assert_eq!(inspect(cx, false, false, focusable), bounds);
        click(cx, 16.);
        press(cx, "x");
        if focusable {
            press(cx, "enter");
        }
        assert_eq!(inspect(cx, false, false, focusable), bounds);
        click(cx, 48.);
        if focusable {
            press(cx, "space");
        }
        assert_eq!(*log.borrow(), ["enter", "save"]);
    }
    click(cx, 80.);
    assert_eq!(inspect(cx, true, true, true), bounds);
    click(cx, 16.);
    press(cx, "enter");
    assert_eq!(*log.borrow(), ["enter", "save"], "removed onSubmit fired");
}

#[test]
fn duplicate_options_do_not_mount_an_ambiguous_group() {
    preferences(true, |cx, log| {
        for key in ["tab", "tab", "tab", "right", "enter"] {
            press(cx, key);
        }
        assert_eq!(*log.borrow(), ["tab:c/:"]);
    });
}
