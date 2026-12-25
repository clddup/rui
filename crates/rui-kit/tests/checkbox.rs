use gpui::{
    KeyDownEvent, KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, div, point,
    prelude::*, px, rgb,
};
use rui::{
    Callback,
    native::{Root, Scope, View, init},
};
use rui_kit::{Checkbox, Icon, Icon::Props, Theme};
use std::{cell::RefCell, rc::Rc};

// Draw both reference icons in the same atlas, below the interactive row.
// Compare the actual sprite, not a text glyph, layout box or accessibility flag.
fn fixture(scope: &mut Scope<'_>, props: Checkbox::Props) -> View {
    div()
        .relative()
        .size_full()
        .child(Checkbox::render(scope, props))
        .child(div().absolute().top(px(48.)).left_0().child(Icon::render(
            scope,
            Props!(Props {
                name: "rui:minus".into(),
                size: 14.
            }),
        )))
        .child(div().absolute().top(px(72.)).left_0().child(Icon::render(
            scope,
            Props!(Props {
                name: "rui:check".into(),
                size: 14.
            }),
        )))
        .into_any_element()
}

fn mark(window: &gpui::Window, mixed: bool) -> Option<gpui::Hsla> {
    let s = window.scale_factor();
    let sprites = &window.rendered_scene().monochrome_sprites;
    let reference = |y: f32| {
        sprites
            .iter()
            .find(|p| p.bounds.origin.y.0 == y * s && p.bounds.origin.x.0 == 0.)
            .expect("missing reference icon")
            .tile
    };
    let (minus, check) = (reference(48.), reference(72.));
    assert_ne!(minus, check);
    let mark = sprites
        .iter()
        .find(|p| p.bounds.origin.x.0 < 16. * s && p.bounds.origin.y.0 < 24. * s)?;
    assert_eq!(mark.tile, if mixed { minus } else { check });
    Some(mark.color)
}

fn assert_state(cx: &mut VisualTestContext, expected: &str) {
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let tree = window.debug_a11y_tree_json().unwrap();
        assert!(tree.contains(r#""role": "CheckBox""#));
        assert!(tree.contains(r#""label": "Select all""#));
        assert!(tree.contains(&format!(r#""toggled": "{expected}""#)));
        assert_eq!(
            mark(window, expected == "Mixed"),
            (expected != "False").then(|| rgb(Theme::light().on_accent).into())
        );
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
        let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(fixture, props, w, cx));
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
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(fixture, props, w, cx));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    assert_state(cx, "Mixed");
    cx.simulate_click(point(px(8.), px(16.)), Modifiers::none());
    cx.update(|w, cx| w.focus_next(cx));
    press(cx, "space");
    press(cx, "enter");
    assert_state(cx, "Mixed");
}

mod motion {
    use gpui::{TestAppContext, VisualTestContext};
    use rui::{
        Callback,
        native::{Root, Scope, View, init},
    };
    use rui_kit::Checkbox;
    use std::{cell::Cell, rc::Rc, time::Duration};

    #[derive(Clone, Default)]
    struct Model {
        mixed: Rc<Cell<bool>>,
        disabled: Rc<Cell<bool>>,
    }
    fn render(scope: &mut Scope<'_>, model: Model) -> View {
        super::fixture(
            scope,
            Checkbox::Props::builder()
                .checked(false)
                .indeterminate(model.mixed.get())
                .disabled(model.disabled.get())
                .label("Selection".into())
                .on_change(Callback::new(|_| panic!("animation dispatched an event")))
                .finish_props(),
        )
    }
    fn alpha(cx: &mut VisualTestContext, ms: u64) -> f32 {
        cx.dispatcher.advance_clock(Duration::from_millis(ms));
        cx.update(|w, cx| {
            w.simulate_next_frame(cx);
            w.draw(cx).clear(cx);
            super::mark(w, true).map_or(0., |color| color.a)
        })
    }
    #[test]
    fn mixed_mark_survives_exit_and_retargets_on_reversal() {
        let mut app = TestAppContext::single();
        app.update(init);
        let model = Model::default();
        let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(render, model.clone(), w, cx));
        assert_eq!(alpha(cx, 0), 0.);
        model.mixed.set(true);
        assert_eq!(alpha(cx, 0), 0.);
        assert!((0.1..0.95).contains(&alpha(cx, 48)));
        assert_eq!(alpha(cx, 512), 1.);
        model.mixed.set(false);
        assert_eq!(alpha(cx, 0), 1.);
        let mid = alpha(cx, 48);
        assert!((0.1..0.95).contains(&mid));
        model.mixed.set(true);
        assert_eq!(alpha(cx, 0), mid);
        model.disabled.set(true);
        assert_eq!(alpha(cx, 0), 1.);
        model.disabled.set(false);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        model.mixed.set(false);
        assert_eq!(alpha(cx, 0), 0.);
    }
}
