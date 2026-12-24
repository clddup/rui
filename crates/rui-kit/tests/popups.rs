use gpui::{
    FocusHandle, KeyUpEvent, Keystroke, TestAppContext, VisualTestContext, div, point, prelude::*,
    px, rgb, size,
};
use rui::{
    Callback, Children,
    native::{Root, Scope, View, init},
};
use rui_kit::{Popover, Theme, Tooltip};
use std::{cell::RefCell, rc::Rc, time::Duration};

#[path = "popups/commands.rs"]
mod commands;

type Model = Rc<RefCell<Example>>;
#[derive(Default)]
struct Example {
    changes: Vec<bool>,
    disabled: bool,
    removed: bool,
    dark: bool,
    presses: usize,
}

const SURFACE: u32 = 0x163245;
const INK: u32 = 0x4492ab;
fn slot(child: impl IntoElement) -> Children {
    let mut children = Children::default();
    children.push(child.into_any_element());
    children
}

fn example(scope: &mut Scope<'_>, model: Model) -> View {
    let data = model.borrow();
    let clicks = model.clone();
    let other = div()
        .id("other")
        .focusable()
        .tab_stop(true)
        .w(px(80.))
        .h(px(36.))
        .on_click(move |_, _, _| clicks.borrow_mut().presses += 1)
        .child("Other");
    let root = div()
        .size_full()
        .flex()
        .flex_col()
        .justify_between()
        .items_end();
    if data.removed {
        return root.into_any_element();
    }
    let theme = if data.dark {
        Theme::dark()
    } else {
        Theme {
            surface: SURFACE,
            ink: INK,
            ..Theme::light()
        }
    };
    rui::provide(theme, || {
        let hint = scope.child(
            0,
            Tooltip::render,
            Tooltip::Props {
                text: "Hint".into(),
                children: slot(other),
                delay_ms: 200,
                disabled: data.disabled,
            },
        );
        let changes = model.clone();
        let popup = scope.child(
            1,
            Popover::render,
            Popover::Props {
                label: "Details".into(),
                trigger: slot(div().w(px(80.)).child("Details")),
                children: slot(div().w(px(142.)).h(px(48.)).child("Body")),
                open: data.changes.last().copied().unwrap_or_default(),
                on_open_change: Callback::new(move |value| {
                    changes.borrow_mut().changes.push(value)
                }),
                disabled: data.disabled,
            },
        );
        root.child(hint).child(popup).into_any_element()
    })
}

fn mount(app: &mut TestAppContext) -> (Model, &mut VisualTestContext) {
    app.update(init);
    let model = Model::default();
    let input = model.clone();
    let (_, cx) = app.add_window_view(move |w, cx| Root::mount_with(example, input, w, cx));
    cx.simulate_resize(size(px(320.), px(240.)));
    cx.update(|w, _| w.activate_window());
    draw(cx);
    (model, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}
fn press(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_keystrokes(key);
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).unwrap(),
    });
    draw(cx);
}
fn focus(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|w, cx| w.focused(cx))
}
fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_click(point(px(x), px(y)), Default::default());
    draw(cx);
}
fn painted(cx: &mut VisualTestContext, color: u32) -> bool {
    cx.update(|w, _| {
        w.painted_quads()
            .iter()
            .any(|q| q.background == rgb(color).into())
    })
}
fn hover(cx: &mut VisualTestContext, x: f32) {
    cx.simulate_mouse_move(point(px(x), px(16.)), None, Default::default());
    draw(cx);
}
fn advance(cx: &mut VisualTestContext, ms: u64) {
    cx.dispatcher.advance_clock(Duration::from_millis(ms));
    draw(cx);
}

#[test]
fn tooltip_respects_delay_cancel_reentry_theme_and_removal() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    hover(cx, 280.);
    advance(cx, 199);
    assert!(!painted(cx, INK));
    hover(cx, 10.);
    advance(cx, 300);
    assert!(!painted(cx, INK));
    for _ in 0..2 {
        hover(cx, 280.);
        advance(cx, 201);
        assert!(painted(cx, INK));
        hover(cx, 10.);
        advance(cx, 500);
        assert!(!painted(cx, INK));
    }
    click(cx, 280., 16.);
    assert_eq!(model.borrow().presses, 1);
    hover(cx, 10.);
    model.borrow_mut().disabled = true;
    draw(cx);
    hover(cx, 280.);
    advance(cx, 300);
    assert!(!painted(cx, INK));
    hover(cx, 10.);
    model.borrow_mut().disabled = false;
    model.borrow_mut().dark = true;
    draw(cx);
    hover(cx, 280.);
    advance(cx, 201);
    assert!(painted(cx, Theme::dark().ink));
    model.borrow_mut().dark = false;
    draw(cx);
    assert!(painted(cx, INK));
    model.borrow_mut().removed = true;
    draw(cx);
    advance(cx, 500);
    assert!(!painted(cx, INK));
    assert!(!painted(cx, Theme::dark().ink));
}

#[test]
fn open_popover_tracks_fractional_scale_and_resize_without_refocusing() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    press(cx, "tab");
    press(cx, "tab");
    let trigger = focus(cx).unwrap();
    press(cx, "enter");
    let surface = focus(cx).unwrap();
    assert_ne!(surface, trigger);
    for (scale, width, height) in [
        (1., 320., 240.),
        (1.25, 320., 240.),
        (1.5, 256., 180.),
        (2., 400., 300.),
        (1., 320., 240.),
    ] {
        cx.simulate_scale_factor_change(scale);
        cx.simulate_resize(size(px(width), px(height)));
        cx.run_until_parked();
        cx.update(|w, _| {
            assert_eq!(w.scale_factor(), scale);
            let bounds = w
                .painted_quads()
                .into_iter()
                .find(|q| q.background == rgb(SURFACE).into())
                .expect("open popover")
                .bounds;
            assert!(bounds.origin.x.0 >= 0. && bounds.origin.y.0 >= 0.);
            assert!(bounds.right().0 <= width * scale + 1.);
            assert!(bounds.bottom().0 <= height * scale + 1.);
            // It still sits above the bottom-right trigger, not just anywhere on screen.
            assert!(bounds.right().0 >= (width - 80.) * scale);
            assert!(bounds.bottom().0 >= (height - 60.) * scale);
        });
        assert_eq!(focus(cx), Some(surface.clone()));
        assert_eq!(model.borrow().changes, [true]);
    }
    press(cx, "escape");
    assert_eq!(focus(cx), Some(trigger));
    assert_eq!(model.borrow().changes, [true, false]);
}

#[test]
fn disabling_an_open_popover_hides_content_without_changing_controlled_state() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    cx.simulate_accessibility_activation();
    click(cx, 280., 224.);
    assert!(painted(cx, SURFACE));
    model.borrow_mut().disabled = true;
    draw(cx);
    assert!(!painted(cx, SURFACE));
    assert!(!cx.update(|_, cx| gpui_base::GlobalState::is_in_deferred_context(cx)));
    click(cx, 280., 224.);
    assert_eq!(model.borrow().changes, [true]);
    model.borrow_mut().disabled = false;
    draw(cx);
    assert!(painted(cx, SURFACE));
    press(cx, "escape");
    assert_eq!(model.borrow().changes, [true, false]);
}

#[test]
fn keyboard_and_mouse_popovers_restore_focus_and_fit_the_bottom_corner() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    press(cx, "tab");
    let other = focus(cx).unwrap();
    press(cx, "tab");
    let trigger = focus(cx).unwrap();
    assert_ne!(other, trigger);
    for key in ["enter", "space"] {
        press(cx, key);
        assert!(painted(cx, SURFACE));
        assert_ne!(focus(cx).unwrap(), trigger);
        press(cx, "escape");
        assert!(!painted(cx, SURFACE));
        assert_eq!(focus(cx), Some(trigger.clone()));
    }
    click(cx, 280., 16.);
    assert_eq!(focus(cx), Some(other.clone()));
    click(cx, 280., 224.);
    cx.update(|w, _| {
        let bounds = w
            .painted_quads()
            .iter()
            .find(|q| q.background == rgb(SURFACE).into())
            .expect("open popover")
            .bounds;
        assert!(bounds.origin.x.0 >= 0. && bounds.origin.y.0 >= 0.);
        assert!(
            bounds.right().0 <= 320. * w.scale_factor()
                && bounds.bottom().0 <= 240. * w.scale_factor()
        );
    });
    press(cx, "escape");
    assert_eq!(focus(cx), Some(trigger));
    click(cx, 280., 224.);
    click(cx, 280., 16.);
    assert_eq!(focus(cx), Some(other));
    assert_eq!(
        model.borrow().changes,
        [true, false, true, false, true, false, true, false]
    );
    press(cx, "tab");
    let focused = focus(cx);
    model.borrow_mut().disabled = true;
    draw(cx);
    for key in ["enter", "space"] {
        press(cx, key);
        assert_eq!(focus(cx), focused);
        assert!(!cx.update(|_, cx| gpui_base::GlobalState::is_in_deferred_context(cx)));
    }
    click(cx, 280., 224.);
    assert_eq!(model.borrow().changes.len(), 8);
    assert!(!painted(cx, SURFACE));
    model.borrow_mut().disabled = false;
    model.borrow_mut().dark = true;
    draw(cx);
    click(cx, 280., 224.);
    assert!(painted(cx, Theme::dark().surface));
    assert!(cx.update(|_, cx| gpui_base::GlobalState::is_in_deferred_context(cx)));
    model.borrow_mut().removed = true;
    draw(cx);
    assert!(!painted(cx, Theme::dark().surface));
    assert!(!cx.update(|_, cx| gpui_base::GlobalState::is_in_deferred_context(cx)));
    assert!(focus(cx).is_none());
}
