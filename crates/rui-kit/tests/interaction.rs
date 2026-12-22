use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px, rgb};
use rui::{
    Callback,
    native::{Root, init},
};
use rui_kit::{Button, ButtonSize, TextField, Variant};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn assert_button_color(cx: &mut VisualTestContext, pointer_y: f32, color: u32) {
    cx.simulate_mouse_move(point(px(20.), px(pointer_y)), None, Modifiers::none());
    cx.update(|window, cx| {
        // The test window may still hold the previous frame after a mouse move.
        window.draw(cx).clear(cx);
        let quads = window.painted_quads();
        assert!(
            quads
                .iter()
                .any(|quad| quad.background == rgb(color).into())
        );
    });
}

#[test]
fn button_variants_hover_and_dispatch_only_when_enabled() {
    for (variant, disabled, normal, hovered) in [
        (Variant::Primary, false, 0x171717, 0x262626),
        (Variant::Quiet, false, 0xf5f5f5, 0xe5e5e5),
        (Variant::Danger, false, 0xdc2626, 0xb91c1c),
        (Variant::Danger, true, 0xe8e8e8, 0xe8e8e8),
    ] {
        let mut app = TestAppContext::single();
        app.update(init);
        let clicks = Rc::new(Cell::new(0));
        let count = clicks.clone();
        let props = Button::Props {
            label: "Action".into(),
            variant,
            size: ButtonSize::Medium,
            disabled,
            outline: false,
            loading: false,
            on_click: Callback::new(move |()| count.set(count.get() + 1)),
        };
        let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(Button::render, props, w, cx));
        assert_button_color(cx, 60., normal);
        assert_button_color(cx, 18., hovered);
        cx.simulate_click(point(px(20.), px(18.)), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(clicks.get(), i32::from(!disabled));
    }
}

#[test]
fn disabled_controls_keep_a_visible_frame_on_both_panel_palettes() {
    use rui_kit::Theme;
    for palette in [Theme::light(), Theme::dark()] {
        assert_ne!(palette.panel, palette.disabled_surface);
        assert_ne!(palette.panel, palette.edge);
        assert_ne!(palette.edge, palette.disabled_surface);
        for (variant, outline, loading) in [
            (Variant::Primary, false, false),
            (Variant::Danger, true, false),
            (Variant::Primary, true, true),
        ] {
            let mut app = TestAppContext::single();
            app.update(init);
            let props = Button::Props::builder()
                .label("Action".into())
                .variant(variant)
                .disabled(true)
                .outline(outline)
                .loading(loading)
                .on_click(Callback::new(|_| panic!("disabled action")))
                .finish_props();
            let (_, cx) = app.add_window_view(|w, cx| {
                Root::mount_with(
                    |scope, (palette, props)| {
                        rui::provide(palette, || Button::render(scope, props))
                    },
                    (palette, props),
                    w,
                    cx,
                )
            });
            cx.simulate_click(point(px(20.), px(16.)), Modifiers::none());
            cx.run_until_parked();
            cx.update(|w, cx| {
                w.draw(cx).clear(cx);
                let quads = w.painted_quads();
                let frame = quads
                    .iter()
                    .find(|q| q.border_color == rgb(palette.edge).into())
                    .expect("visible disabled border");
                let edges = &frame.border_widths;
                for width in [edges.left, edges.right, edges.top, edges.bottom] {
                    assert_eq!(width.0, w.scale_factor());
                }
                assert_eq!(
                    frame.corner_radii.top_left.0,
                    palette.radius * w.scale_factor()
                );
                let filled = quads.iter().any(|q| {
                    q.bounds == frame.bounds && q.background == rgb(palette.disabled_surface).into()
                });
                assert_eq!(filled, !outline);
            });
        }
    }
}

#[test]
fn text_field_forwards_edited_value_to_root_props() {
    let mut app = TestAppContext::single();
    app.update(init);
    let edits = Rc::new(RefCell::new(Vec::new()));
    let output = edits.clone();
    let props = TextField::Props::builder()
        .value("a".into())
        .placeholder("Search".into())
        .on_input(Callback::new(move |value| output.borrow_mut().push(value)))
        .finish_props();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(TextField::render, props, w, cx));
    cx.simulate_click(point(px(100.), px(18.)), Modifiers::none());
    cx.simulate_keystrokes("b");
    cx.run_until_parked();
    assert_eq!(*edits.borrow(), ["ab"]);
}
