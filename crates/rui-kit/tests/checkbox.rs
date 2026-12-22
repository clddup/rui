use gpui::{
    KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, point, px,
    rgb,
};
use rui::{
    Callback,
    native::{Root, init},
};
use rui_kit::{Checkbox, Theme};
use std::{cell::RefCell, rc::Rc};

fn assert_state(cx: &mut VisualTestContext, expected: &str) {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let tree = window.debug_a11y_tree_json().unwrap();
        assert!(tree.contains(r#""role": "CheckBox""#));
        assert!(tree.contains(r#""label": "Select all""#));
        assert!(tree.contains(&format!(r#""toggled": "{expected}""#)));
        let scale = window.scale_factor();
        let dash = window.painted_quads().iter().any(|q| {
            q.background == rgb(Theme::light().on_accent).into()
                && q.bounds.size.width.0 == 10. * scale
                && q.bounds.size.height.0 == 2. * scale
        });
        assert_eq!(dash, expected == "Mixed");
    });
}

fn press(cx: &mut VisualTestContext, key: &'static str) {
    let keystroke = Keystroke::parse(key).unwrap();
    cx.simulate_event(KeyDownEvent {
        keystroke: keystroke.clone(),
        is_held: false,
        prefer_character_input: false,
    });
    cx.simulate_event(KeyUpEvent { keystroke });
    cx.run_until_parked();
}

#[test]
fn activation_requests_a_value_without_changing_the_controlled_state() {
    for (checked, mixed, expected, next) in [
        (false, false, "False", true),
        (true, false, "True", false),
        (false, true, "Mixed", true),
        (true, true, "Mixed", true),
    ] {
        let mut app = TestAppContext::single();
        app.update(init);
        let changes = Rc::new(RefCell::new(Vec::new()));
        let output = changes.clone();
        let builder = Checkbox::Props::builder()
            .label("Select all".into())
            .checked(checked)
            .on_change(Callback::new(move |value| output.borrow_mut().push(value)));
        let props = if mixed {
            builder.indeterminate(true).finish_props()
        } else {
            builder.finish_props()
        };
        let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(Checkbox::render, props, w, cx));
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        assert_state(cx, expected);
        cx.simulate_click(point(px(42.), px(16.)), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(*changes.borrow(), [next]);
        assert_state(cx, expected);
        press(cx, "space");
        assert_eq!(*changes.borrow(), [next, next]);
        press(cx, "enter");
        assert_eq!(*changes.borrow(), [next, next, next]);
        assert_state(cx, expected);
    }
}

#[test]
fn disabled_mixed_checkbox_remains_visible_and_inert() {
    let mut app = TestAppContext::single();
    app.update(init);
    let props = Checkbox::Props::builder()
        .label("Select all".into())
        .checked(false)
        .indeterminate(true)
        .disabled(true)
        .on_change(Callback::new(|_| panic!("disabled checkbox activated")))
        .finish_props();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(Checkbox::render, props, w, cx));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    assert_state(cx, "Mixed");
    cx.simulate_click(point(px(8.), px(16.)), Modifiers::none());
    cx.update(|w, cx| w.focus_next(cx));
    press(cx, "space");
    press(cx, "enter");
    assert_state(cx, "Mixed");
}
