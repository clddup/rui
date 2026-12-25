use crate::{ClickRows, ClickTarget, cache};
use gpui::{Modifiers, MouseButton, TestAppContext, div, point, prelude::*, px};
use rui::{
    Callback, Store,
    native::{Root, Scope, View, callback},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Default)]
struct Rows {
    ids: Cell<&'static [u8]>,
    renders: Cell<usize>,
    stop: Cell<bool>,
    hits: RefCell<Vec<usize>>,
}

fn rows(scope: &mut Scope, model: Rc<Rows>) -> View {
    let revision = model.renders.get() + 1;
    model.renders.set(revision);
    let parent = model.clone();
    scope.child(
        0,
        ClickRows::render,
        ClickRows::Props {
            ids: model.ids.get(),
            parent: Callback::new(move |()| parent.hits.borrow_mut().push(0)),
            child: callback(move |(), cx| {
                model.hits.borrow_mut().push(revision);
                if model.stop.get() {
                    cx.stop_propagation();
                }
            }),
        },
    )
}

#[test]
fn plain_click_respects_hit_testing_and_propagation_without_redrawing() {
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let model = Rc::new(Rows::default());
    model.ids.set(&[1, 2]);
    let (_root, cx) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
    cx.run_until_parked();
    let initial = model.renders.get();
    let inside = point(px(10.), px(10.));
    let outside = point(px(10.), px(80.));
    let mods = Modifiers::none();
    cx.simulate_mouse_down(inside, MouseButton::Right, mods);
    cx.simulate_mouse_up(inside, MouseButton::Right, mods);
    cx.simulate_mouse_down(inside, MouseButton::Left, mods);
    assert!(model.hits.take().is_empty());
    cx.simulate_mouse_move(outside, MouseButton::Left, mods);
    cx.simulate_mouse_up(outside, MouseButton::Left, mods);
    cx.simulate_mouse_up(inside, MouseButton::Left, mods);
    assert!(model.hits.take().is_empty());
    cx.simulate_mouse_down(inside, MouseButton::Left, mods);
    cx.simulate_event(gpui::MouseMoveEvent {
        position: inside,
        pressed_button: None,
        ..Default::default()
    });
    cx.simulate_mouse_up(inside, MouseButton::Left, mods);
    assert!(model.hits.take().is_empty());
    model.stop.set(true);
    cx.simulate_click(inside, mods);
    cx.simulate_mouse_up(inside, MouseButton::Left, mods);
    assert_eq!(model.hits.take(), [initial]);
    model.stop.set(false);
    cx.simulate_click(inside, mods);
    assert_eq!(model.hits.take(), [initial, 0]);
    cx.run_until_parked();
    assert_eq!(model.renders.get(), initial);
}

#[test]
fn dpi_transition_drops_old_pointer_pair_but_not_the_next_click() {
    for ax in [false, true] {
        let mut app = TestAppContext::single();
        app.update(rui::native::init);
        let model = Rc::new(Rows::default());
        model.ids.set(&[1]);
        let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
        if ax {
            cx.simulate_accessibility_activation();
        }
        cx.run_until_parked();
        let pos = point(px(10.), px(10.));
        let mods = Modifiers::none();
        for scale in [1.25, 1.5, 2., 1.] {
            cx.simulate_mouse_down(pos, MouseButton::Left, mods);
            cx.simulate_scale_factor_change(scale);
            cx.run_until_parked();
            cx.simulate_mouse_up(pos, MouseButton::Left, mods);
            assert!(
                model.hits.take().is_empty(),
                "stale press at {scale}x, AX={ax}"
            );
            cx.simulate_click(pos, mods);
            assert_eq!(model.hits.take().len(), 2);
        }
    }
}

#[test]
fn press_follows_the_mounted_key_and_uses_the_current_callback() {
    for native in [false, true] {
        let mut app = TestAppContext::single();
        app.update(rui::native::init);
        let model = Rc::new(Rows::default());
        model.ids.set(&[1, 2]);
        let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
        if native {
            cx.simulate_accessibility_activation();
        }
        cx.run_until_parked();
        let pos = point(px(10.), px(10.));
        let mods = Modifiers::none();
        let first = model.renders.get();
        cx.simulate_mouse_down(pos, MouseButton::Left, mods);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        let rebound = model.renders.get();
        if native {
            assert!(rebound > first);
        } else {
            assert_eq!(rebound, first + 1);
        }
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        assert_eq!(model.hits.take(), [rebound, 0]);
        cx.simulate_mouse_down(pos, MouseButton::Left, mods);
        model.ids.set(&[2, 1]);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        assert_eq!(model.hits.take(), [0]); // same parent, different child
        cx.simulate_mouse_down(pos, MouseButton::Left, mods);
        for ids in [&[][..], &[2, 1]] {
            model.ids.set(ids);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
        }
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        assert_eq!(model.hits.take(), [0]); // remount must not inherit the press
    }
}

#[test]
fn switching_to_or_from_native_interactivity_cancels_the_press() {
    use rui::elements::container;
    fn host(scope: &mut Scope, (native, clicks): (Rc<Cell<bool>>, Rc<Cell<usize>>)) -> View {
        let mut style = rui::Styles::default().dynamic("size-full", &[]);
        if native.get() {
            style = style.native(|div| div.cursor_pointer());
        }
        container(
            scope,
            container::Props {
                style,
                children: Default::default(),
                on_click: Some(Callback::new(move |()| clicks.update(|n| n + 1))),
                commands: None,
                on_command: None,
                on_drop_files: None,
                drag_over_color: None,
            },
        )
    }
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let native = Rc::new(Cell::new(false));
    let clicks = Rc::new(Cell::new(0));
    let (root, cx) = app
        .add_window_view(|w, cx| Root::mount_with(host, (native.clone(), clicks.clone()), w, cx));
    cx.run_until_parked();
    let pos = point(px(10.), px(10.));
    let mods = Modifiers::none();
    for next in [true, false] {
        cx.simulate_mouse_down(pos, MouseButton::Left, mods);
        native.set(next);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        assert_eq!(clicks.get(), 0);
        cx.simulate_click(pos, mods);
        assert_eq!(clicks.take(), 1);
    }
}

fn store_host(scope: &mut Scope, (input, store): (Rc<cache::Input>, Store<u32>)) -> View {
    let value = store.select(|v| *v);
    input.value.set(value);
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(scope.child(
            1,
            ClickTarget::render,
            ClickTarget::Props {
                on_click: Callback::new(move |()| store.set(value + 1)),
            },
        ))
        .child(cache::render(scope, input))
        .into_any_element()
}

#[test]
fn template_click_rebuilds_only_the_changed_retained_row() {
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let input = Rc::new(cache::Input {
        count: 4,
        depth: 3,
        ..Default::default()
    });
    let (_root, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(store_host, (input.clone(), Store::new(0)), w, cx)
    });
    cx.run_until_parked();
    for expected in 1..=4 {
        let roots = input.roots.get();
        cache::take_builds();
        cx.simulate_click(point(px(10.), px(10.)), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(input.roots.get(), roots + 1);
        let built = cache::take_builds();
        assert_eq!((built.count, built.value), (1, expected));
    }
}

#[test]
fn mixed_release_never_activates_on_the_wrong_button() {
    for native in [false, true] {
        let mut app = TestAppContext::single();
        app.update(rui::native::init);
        let model = Rc::new(Rows::default());
        model.ids.set(&[1, 2]);
        let (_root, cx) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
        if native {
            cx.simulate_accessibility_activation();
        }
        cx.run_until_parked();
        let pos = point(px(10.), px(10.));
        let mods = Modifiers::none();
        cx.simulate_mouse_down(pos, MouseButton::Left, mods);
        cx.simulate_mouse_down(pos, MouseButton::Right, mods);
        cx.simulate_mouse_up(pos, MouseButton::Right, mods);
        assert!(
            model.hits.borrow().is_empty(),
            "right release emitted {:?}",
            model.hits.borrow()
        );
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        // The GPUI native path can already have consumed its pending down.
        model.hits.take();
        cx.simulate_click(pos, mods);
        assert_eq!(model.hits.borrow().len(), 2);
        model.stop.set(true);
        model.hits.take();
        cx.simulate_click(pos, mods);
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        assert_eq!(model.hits.borrow().len(), 1);
    }
}

#[test]
fn mixed_slots_evaluate_once_in_source_order() {
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let props = crate::ProbeOrder::Props::default();
    let log = props.log.clone();
    let (_, cx) =
        app.add_window_view(|w, cx| Root::mount_with(crate::ProbeOrder::render, props, w, cx));
    cx.run_until_parked();
    assert!(!log.borrow().is_empty());
    assert!(log.borrow().chunks(3).all(|run| run == [1, 2, 3]));
}

#[test]
fn hidden_presses_do_not_resume_after_restore() {
    for native in [false, true] {
        for (hide, hide_self) in [(false, false), (true, false), (true, true)] {
            let mut app = TestAppContext::single();
            app.update(rui::native::init);
            let clicks = Rc::new(Cell::new(0));
            let count = clicks.clone();
            let hidden = Rc::new(Cell::new(false));
            let props = crate::AuditPress::Props {
                hidden: hidden.clone(),
                hide_self,
                on_click: Callback::new(move |()| count.set(count.get() + 1)),
            };
            let (root, cx) = app
                .add_window_view(|w, cx| Root::mount_with(crate::AuditPress::render, props, w, cx));
            if native {
                cx.simulate_accessibility_activation();
            }
            cx.run_until_parked();
            let inside = point(px(10.), px(10.));
            let outside = point(px(10.), px(80.));
            let mods = Modifiers::none();
            cx.simulate_mouse_down(inside, MouseButton::Left, mods);
            hidden.set(hide);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
            cx.simulate_mouse_up(outside, MouseButton::Left, mods);
            hidden.set(false);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
            cx.simulate_mouse_down(outside, MouseButton::Left, mods);
            cx.simulate_mouse_up(inside, MouseButton::Left, mods);
            assert_eq!(
                clicks.get(),
                0,
                "hide={hide}, self={hide_self}, native={native}"
            );
            // No intervening release: this also checks paint continuity, not
            // just consumption by the window capture listener.
            cx.simulate_mouse_down(inside, MouseButton::Left, mods);
            for value in [hide, false] {
                hidden.set(value);
                cx.update(|_, cx| cx.notify(root.entity_id()));
                cx.run_until_parked();
            }
            cx.simulate_mouse_up(inside, MouseButton::Left, mods);
            assert_eq!(
                clicks.take(),
                usize::from(!hide),
                "hide={hide}, self={hide_self}, native={native}"
            );
            cx.simulate_click(inside, mods);
            assert_eq!(clicks.take(), 1);
        }
    }
}

#[test]
fn losing_activation_visibility_or_entering_file_drag_cancels_until_next_down() {
    use gpui::{ExternalPaths, FileDropEvent, WindowVisibility};
    for native in [false, true] {
        let mut app = TestAppContext::single();
        app.update(rui::native::init);
        let model = Rc::new(Rows::default());
        model.ids.set(&[1]);
        let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
        if native {
            cx.simulate_accessibility_activation();
        }
        cx.update(|w, _| w.activate_window());
        cx.run_until_parked();
        let pos = point(px(10.), px(10.));
        let mods = Modifiers::none();
        cx.simulate_mouse_down(pos, MouseButton::Left, mods);
        cx.deactivate_window();
        cx.update(|w, _| w.activate_window());
        cx.run_until_parked();
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        assert!(model.hits.take().is_empty());
        cx.simulate_mouse_down(pos, MouseButton::Left, mods);
        cx.simulate_visibility_change(WindowVisibility::Hidden);
        cx.simulate_visibility_change(WindowVisibility::Visible);
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        assert!(model.hits.take().is_empty());
        cx.simulate_mouse_down(pos, MouseButton::Left, mods);
        cx.simulate_event(FileDropEvent::Entered {
            position: pos,
            paths: ExternalPaths(Default::default()),
        });
        cx.simulate_event(FileDropEvent::Exited);
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        assert!(model.hits.take().is_empty());
        cx.simulate_click(pos, mods);
        assert_eq!(model.hits.take().len(), 2);
    }
}

#[test]
fn cancelling_one_window_preserves_the_other_windows_press() {
    use gpui::{VisualTestContext, WindowVisibility};
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let model = Rc::new(Rows::default());
    let (_, first) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
    let first = first.window_handle();
    let (_, second) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
    let second = second.window_handle();
    let first = &mut VisualTestContext::from_window(first, &app);
    let second = &mut VisualTestContext::from_window(second, &app);
    let pos = point(px(10.), px(10.));
    let mods = Modifiers::none();
    first.simulate_mouse_down(pos, MouseButton::Left, mods);
    second.simulate_mouse_down(pos, MouseButton::Left, mods);
    first.simulate_visibility_change(WindowVisibility::Hidden);
    first.simulate_visibility_change(WindowVisibility::Visible);
    first.simulate_mouse_up(pos, MouseButton::Left, mods);
    assert!(model.hits.take().is_empty());
    second.simulate_mouse_up(pos, MouseButton::Left, mods);
    assert_eq!(model.hits.take(), [0]);
}

#[test]
fn stopped_drag_start_then_cancel_before_draw_cannot_activate() {
    use gpui::{Empty, InputEvent, MouseDownEvent, MouseMoveEvent, MouseUpEvent};
    fn drag_host(scope: &mut Scope, model: Rc<Rows>) -> View {
        div()
            .size_full()
            .id("drag")
            .on_drag((), |_, _, _, cx| cx.new(|_| Empty))
            .child(rows(scope, model))
            .into_any_element()
    }
    for native in [false, true] {
        let mut app = TestAppContext::single();
        app.update(rui::native::init);
        let model = Rc::new(Rows::default());
        model.ids.set(&[1]);
        let (_, cx) =
            app.add_window_view(|w, cx| Root::mount_with(drag_host, model.clone(), w, cx));
        if native {
            cx.simulate_accessibility_activation();
        }
        cx.run_until_parked();
        let pos = point(px(10.), px(10.));
        cx.update(|window, cx| {
            window.dispatch_event(
                MouseDownEvent {
                    button: MouseButton::Left,
                    position: pos,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            window.dispatch_event(
                MouseMoveEvent {
                    position: point(px(20.), px(10.)),
                    pressed_button: Some(MouseButton::Left),
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
            assert!(cx.stop_active_drag(window));
            window.dispatch_event(
                MouseUpEvent {
                    button: MouseButton::Left,
                    position: pos,
                    ..Default::default()
                }
                .to_platform_input(),
                cx,
            );
        });
        assert!(model.hits.take().is_empty());
        cx.simulate_click(pos, Modifiers::none());
        assert_eq!(model.hits.take().len(), 2);
    }
}

#[test]
fn retained_hitbox_works_across_replay_and_rebuild() {
    type Probe = Rc<(Cell<usize>, Cell<usize>)>;
    fn host(scope: &mut Scope, probe: Probe) -> View {
        scope.retained_component(24., target, probe)
    }
    fn target(scope: &mut Scope, probe: Probe) -> View {
        probe.0.update(|v| v + 1);
        scope.child(
            1,
            ClickTarget::render,
            ClickTarget::Props {
                on_click: Callback::new(move |()| probe.1.update(|v| v + 1)),
            },
        )
    }
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let probe = Probe::default();
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(host, probe.clone(), w, cx));
    cx.run_until_parked();
    let builds = probe.0.get();
    let pos = point(px(10.), px(10.));
    let mods = Modifiers::none();
    cx.update(|_, cx| cx.notify(root.entity_id()));
    cx.run_until_parked();
    assert_eq!(probe.0.get(), builds);
    cx.simulate_click(pos, mods);
    assert_eq!(probe.1.take(), 1);
    cx.simulate_mouse_down(pos, MouseButton::Left, mods);
    cx.update(|_, cx| cx.notify(root.entity_id()));
    cx.run_until_parked();
    assert_eq!(probe.0.get(), builds);
    cx.simulate_mouse_up(pos, MouseButton::Left, mods);
    assert_eq!(probe.1.take(), 1);
}

#[test]
fn native_button_rejects_incomplete_presses_without_losing_keyboard_activation() {
    use rui::elements::button;
    #[derive(Default)]
    struct Button {
        invisible: Cell<bool>,
        disabled: Cell<bool>,
        clicks: Cell<usize>,
    }
    fn host(scope: &mut Scope, model: Rc<Button>) -> View {
        let mut style = rui::Styles::default().dynamic("size-full", &[]);
        if model.invisible.get() {
            style = style.native(|node| node.invisible());
        }
        button(
            scope,
            button::Props {
                style,
                label: Some("Confirm".into()),
                children: Default::default(),
                disabled: Some(model.disabled.get()),
                on_click: Some(Callback::new(move |()| model.clicks.update(|v| v + 1))),
            },
        )
    }
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let model = Rc::new(Button::default());
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(host, model.clone(), w, cx));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    assert!(cx.update(|w, _| w.debug_a11y_tree_json().unwrap().contains("Confirm")));
    let pos = point(px(10.), px(10.));
    let mods = Modifiers::none();
    for cancelled in [&model.invisible, &model.disabled] {
        cx.simulate_mouse_down(pos, MouseButton::Left, mods);
        for value in [true, false] {
            cancelled.set(value);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
        }
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        assert_eq!(model.clicks.take(), 0);
    }
    cx.simulate_mouse_down(pos, MouseButton::Left, mods);
    cx.simulate_mouse_down(pos, MouseButton::Right, mods);
    cx.simulate_mouse_up(pos, MouseButton::Right, mods);
    assert_eq!(model.clicks.get(), 0);
    cx.simulate_mouse_up(pos, MouseButton::Left, mods);
    cx.simulate_click(pos, mods);
    assert_eq!(model.clicks.take(), 1);
    let key_up = |key| gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse(key).unwrap(),
    };
    cx.simulate_keystrokes("enter");
    cx.simulate_event(key_up("a"));
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
        is_held: true,
        prefer_character_input: false,
    });
    cx.simulate_event(key_up("enter"));
    assert_eq!(model.clicks.take(), 0);
    cx.simulate_keystrokes("enter");
    for value in [true, false] {
        model.disabled.set(value);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
    }
    cx.simulate_event(gpui::KeyDownEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
        is_held: true,
        prefer_character_input: false,
    });
    cx.simulate_event(key_up("enter"));
    assert_eq!(model.clicks.take(), 0);
    for key in ["enter", "space"] {
        cx.simulate_keystrokes(key);
        cx.simulate_event(key_up(key));
        assert_eq!(model.clicks.take(), 1);
    }
}

#[test]
fn sibling_repaint_during_external_drag_keeps_its_next_click() {
    use gpui::{ExternalPaths, FileDropEvent, VisualTestContext};
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let model = Rc::new(Rows::default());
    let (_, first) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
    let first = first.window_handle();
    let (root, second) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
    let second = second.window_handle();
    let first = &mut VisualTestContext::from_window(first, &app);
    let second = &mut VisualTestContext::from_window(second, &app);
    let pos = point(px(10.), px(10.));
    second.simulate_click(pos, Modifiers::none());
    assert_eq!(model.hits.take(), [0]);
    first.simulate_event(FileDropEvent::Entered {
        position: pos,
        paths: ExternalPaths(Default::default()),
    });
    second.update(|_, cx| {
        assert!(cx.has_active_drag());
        cx.notify(root.entity_id());
    });
    second.run_until_parked();
    first.simulate_event(FileDropEvent::Exited);
    second.update(|_, cx| assert!(!cx.has_active_drag()));
    second.simulate_click(pos, Modifiers::none());
    assert_eq!(model.hits.take(), [0]);
}
