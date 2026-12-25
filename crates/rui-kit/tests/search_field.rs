use gpui::{EntityInputHandler, Focusable, Modifiers, TestAppContext, point, px, size};
use gpui_base::input::InputState;
use rui::{
    Callback,
    native::{Root, init},
};
use rui_kit::SearchField;
use std::{cell::RefCell, rc::Rc};

#[test]
fn preedit_survives_dpi_changes_and_clear_is_a_controlled_request() {
    let mut app = TestAppContext::single();
    app.update(init);
    let editor = Rc::new(RefCell::new(None));
    let observer = editor.clone();
    let _watch = app.update(|cx| {
        cx.observe_new::<InputState>(move |_, _, cx| {
            *observer.borrow_mut() = Some(cx.entity());
        })
    });
    let edits = Rc::new(RefCell::new(Vec::new()));
    let log = edits.clone();
    let props = SearchField::Props::builder()
        .label("查询".into())
        .value("中".into())
        .on_input(Callback::new(move |value| log.borrow_mut().push(value)))
        .finish_props();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(SearchField::render, props, w, cx));
    cx.simulate_resize(size(px(240.), px(80.)));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    let input = editor.borrow_mut().take().unwrap();
    cx.update(|w, cx| {
        input.read(cx).focus_handle(cx).focus(w, cx);
        input.update(cx, |state, cx| {
            state.replace_and_mark_text_in_range(Some(1..1), "wen", Some(0..3), w, cx);
        });
    });
    let clear = point(px(226.), px(16.));
    for scale in [1.25, 1.5, 2., 1.] {
        cx.simulate_scale_factor_change(scale);
        cx.run_until_parked();
        cx.simulate_click(clear, Modifiers::none());
        cx.run_until_parked();
        cx.update(|w, cx| {
            assert!(input.read(cx).focus_handle(cx).is_focused(w));
            input.update(cx, |state, cx| {
                assert_eq!(state.marked_text_range(w, cx), Some(1..4));
                assert_eq!(state.selected_text_range(false, w, cx).unwrap().range, 1..4);
            });
        });
        assert!(edits.borrow().is_empty());
    }
    cx.update(|w, cx| input.update(cx, |s, cx| s.replace_text_in_range(None, "文", w, cx)));
    cx.run_until_parked();
    assert_eq!(*edits.borrow(), ["中文"]);
    cx.simulate_mouse_down(clear, gpui::MouseButton::Left, Modifiers::none());
    cx.simulate_scale_factor_change(1.5);
    cx.run_until_parked();
    cx.simulate_mouse_up(clear, gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        *edits.borrow(),
        ["中文"],
        "cross-screen release cleared the query"
    );
    cx.simulate_click(clear, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(*edits.borrow(), ["中文", ""]);
    cx.update(|w, cx| {
        let state = input.read(cx);
        assert_eq!(state.value().as_ref(), "中", "owner declined both changes");
        assert!(state.focus_handle(cx).is_focused(w));
    });
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    cx.update(|w, cx| assert!(!input.read(cx).focus_handle(cx).is_focused(w)));
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    cx.run_until_parked();
    assert_eq!(*edits.borrow(), ["中文", "", ""]);
    cx.update(|w, cx| assert!(input.read(cx).focus_handle(cx).is_focused(w)));
}

#[test]
fn locked_search_has_no_clear_action() {
    for disabled in [false, true] {
        let mut app = TestAppContext::single();
        app.update(init);
        let props = SearchField::Props::builder()
            .label("查询".into())
            .value("固定".into())
            .readonly(!disabled)
            .disabled(disabled)
            .on_input(Callback::new(|_| panic!("locked search emitted input")))
            .finish_props();
        let (_, cx) =
            app.add_window_view(|w, cx| Root::mount_with(SearchField::render, props, w, cx));
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        cx.simulate_keystrokes("tab escape");
        cx.run_until_parked();
        cx.update(|w, _| {
            let tree = w.debug_a11y_tree_json().unwrap();
            assert!(tree.contains("查询") && !tree.contains("清空搜索"));
        });
    }
}
