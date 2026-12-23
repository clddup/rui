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
        (Variant::Danger, false, 0xfcdada, 0xfac7c7),
        (Variant::Secondary, false, 0xe5e5e5, 0xd4d4d4),
        (Variant::Secondary, true, 0xe5e5e5, 0xe5e5e5),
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
fn disabled_buttons_preserve_variant_and_outline_on_both_palettes() {
    use rui_kit::Theme;
    let faded = |color, alpha| gpui::Rgba {
        a: alpha,
        ..rgb(color)
    };
    for palette in [Theme::light(), Theme::dark()] {
        for (variant, outline, loading) in [
            (Variant::Default, false, false),
            (Variant::Primary, false, false),
            (Variant::Danger, false, false),
            (Variant::Ghost, false, false),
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
                let scale = w.scale_factor();
                let mut frames = quads
                    .iter()
                    .filter(|q| q.bounds.size.height.0 == 32. * scale);
                if variant == Variant::Ghost {
                    assert!(
                        frames
                            .all(|q| q.background.is_transparent() && q.border_widths.top.0 == 0.)
                    );
                    return;
                }
                // GPUI paints fill and border in separate quads.
                let frame = if outline || variant == Variant::Default {
                    let color = if outline {
                        rgb(palette.edge)
                    } else {
                        faded(palette.input_border, 0.5)
                    };
                    let border = frames
                        .clone()
                        .find(|q| q.border_color == color.into())
                        .expect("visible disabled border");
                    let edges = &border.border_widths;
                    for width in [edges.left, edges.right, edges.top, edges.bottom] {
                        assert_eq!(width.0, scale);
                    }
                    if outline {
                        assert!(frames.all(|q| q.background.is_transparent()));
                    } else {
                        assert!(frames.any(|q| q.background == faded(palette.surface, 0.5).into()));
                    }
                    border
                } else {
                    let fill = if variant == Variant::Primary {
                        palette.accent
                    } else {
                        palette.danger_surface
                    };
                    assert!(frames.clone().all(|q| q.border_widths.top.0 == 0.));
                    frames
                        .find(|q| q.background == faded(fill, 0.15).into())
                        .expect("faded variant fill")
                };
                assert!(
                    quads.iter().any(|q| q.bounds == frame.bounds
                        && q.corner_radii.top_left.0 == palette.radius * scale),
                    "{variant:?} radius"
                );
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
