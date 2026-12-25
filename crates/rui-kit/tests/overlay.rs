use gpui::{
    FocusHandle, MouseButton, TestAppContext, VisualTestContext, div, point, prelude::*, px, rgb,
};
use rui::{
    Callback, Children,
    native::{Root, Scope, View, init},
};
use rui_kit::{Choice, Dialog, Select, Theme};
use std::{cell::RefCell, rc::Rc};

const LIST_HIGHLIGHT: u32 = 0x1756aa;
const SURFACE: u32 = 0x182736;

type Model = Rc<RefCell<Example>>;

#[derive(Default)]
struct Example {
    items: Vec<Choice>,
    value: String,
    disabled: bool,
    changes: Vec<String>,
    modal: bool,
    removed: bool,
    open: bool,
    dismissals: usize,
    background_presses: usize,
    tall: bool,
    field: Option<gpui::Bounds<gpui::Pixels>>,
    end: Option<gpui::Bounds<gpui::Pixels>>,
}

fn example(scope: &mut Scope<'_>, model: Model) -> View {
    // GPUI's debug_selector is a no-op without debug assertions. Observe the
    // current layout instead, never a previous frame or a guessed position.
    let mut data = model.borrow_mut();
    data.field = None;
    data.end = None;
    let theme = Theme {
        subtle: LIST_HIGHLIGHT,
        surface: SURFACE,
        ..Theme::dark()
    };
    let changes = model.clone();
    let props = Select::Props::builder()
        .label("Language".into())
        .items(data.items.clone())
        .value(data.value.clone())
        .disabled(data.disabled)
        .on_change(Callback::new(move |value| {
            changes.borrow_mut().changes.push(value)
        }))
        .finish_props();
    let select = rui::provide(theme, || scope.child(0, Select::render, props));
    let field = model.clone();
    let select = div()
        .on_children_prepainted(move |bounds, _, _| {
            let [child] = bounds.as_slice() else {
                panic!("expected a single select child")
            };
            field.borrow_mut().field = Some(*child);
        })
        .child(select)
        .into_any_element();
    if !data.modal {
        return select;
    }
    let before = scope.native_state(1, |_, cx| cx.focus_handle().tab_stop(true));
    let after = scope.native_state(2, |_, cx| cx.focus_handle().tab_stop(true));
    let background = model.clone();
    let content = scope.with_context(|_, cx| {
        div()
            .size_full()
            .track_focus(before.read(cx))
            .on_mouse_down(MouseButton::Left, move |_, _, _| {
                background.borrow_mut().background_presses += 1
            })
    });
    if data.removed {
        return content.into_any_element();
    }
    let mut children = Children::default();
    children.push(select);
    if data.tall {
        children.push(div().h(px(560.)).flex_shrink_0().into_any_element());
    }
    let end = model.clone();
    children.push(scope.with_context(|_, cx| {
        div()
            .child(
                gpui::canvas(
                    move |bounds, _, _| end.borrow_mut().end = Some(bounds),
                    |_, _, _, _| {},
                )
                .size_full(),
            )
            .track_focus(after.read(cx))
            .h(px(32.))
            .into_any_element()
    }));
    let requests = model.clone();
    let dialog = rui::provide(theme, || {
        scope.child(
            3,
            Dialog::render,
            Dialog::Props {
                open: data.open,
                title: "Preferences".into(),
                children,
                on_dismiss: Callback::new(move |()| requests.borrow_mut().dismissals += 1),
            },
        )
    });
    div()
        .size_full()
        .child(content)
        .child(dialog)
        .into_any_element()
}

fn mount(app: &mut TestAppContext, modal: bool) -> (Model, &mut VisualTestContext) {
    app.update(init);
    let model = Rc::new(RefCell::new(Example {
        items: vec![
            Choice::new("a", "Alpha"),
            Choice::new("b", "Beta").disabled(true),
            Choice::new("c", "Gamma"),
        ],
        value: "a".into(),
        modal,
        ..Example::default()
    }));
    let input = model.clone();
    let (_, cx) = app.add_window_view(move |w, cx| Root::mount_with(example, input, w, cx));
    draw(cx);
    (model, cx)
}

fn draw(cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    });
}

fn key(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    draw(cx);
}

fn focus(cx: &mut VisualTestContext) -> FocusHandle {
    cx.update(|window, cx| window.focused(cx).expect("expected a focus target"))
}

fn painted(cx: &mut VisualTestContext, color: u32) -> bool {
    cx.update(|window, _| {
        window
            .painted_quads()
            .iter()
            .any(|q| q.background == rgb(color).into())
    })
}

fn measured(bounds: Option<gpui::Bounds<gpui::Pixels>>) -> gpui::Bounds<gpui::Pixels> {
    let bounds = bounds.expect("element was not prepainted this frame");
    assert!(
        bounds.size.width > px(0.) && bounds.size.height > px(0.),
        "empty layout: {bounds:?}"
    );
    bounds
}

fn trigger(cx: &mut VisualTestContext, model: &Model) {
    let field = measured(model.borrow().field);
    cx.simulate_click(field.center(), Default::default());
    draw(cx);
}

#[test]
fn select_skips_disabled_and_keeps_cursor_by_id_when_reordered() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, false);
    key(cx, "tab");
    let button = focus(cx);
    key(cx, "enter");
    assert_ne!(button, focus(cx));
    assert!(painted(cx, LIST_HIGHLIGHT));
    key(cx, "down");
    model.borrow_mut().items.reverse();
    draw(cx);
    key(cx, "enter");
    assert_eq!(model.borrow().changes, ["c"]);
    assert_eq!(button, focus(cx));
    assert!(!painted(cx, LIST_HIGHLIGHT));
    // Parent rejected the proposal: the next open starts on Alpha again.
    key(cx, "space");
    key(cx, "space");
    assert_eq!(model.borrow().changes, ["c"]);
    key(cx, "up");
    key(cx, "up");
    model.borrow_mut().items[0].disabled = true;
    draw(cx);
    key(cx, "enter");
    assert_eq!(model.borrow().changes, ["c"]);
}

#[test]
fn select_pointer_dismissal_unknown_value_and_disabled_control() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, false);
    model.borrow_mut().value = "missing".into();
    draw(cx);
    trigger(cx, &model);
    assert!(painted(cx, LIST_HIGHLIGHT));
    key(cx, "escape");
    assert!(!painted(cx, LIST_HIGHLIGHT));
    trigger(cx, &model);
    cx.simulate_click(point(px(400.), px(350.)), Default::default());
    draw(cx);
    assert!(!painted(cx, LIST_HIGHLIGHT));
    assert!(model.borrow().changes.is_empty());
    trigger(cx, &model);
    cx.simulate_click(point(px(25.), px(85.)), Default::default());
    draw(cx);
    assert!(model.borrow().changes.is_empty());
    assert!(painted(cx, LIST_HIGHLIGHT));
    cx.simulate_click(point(px(25.), px(55.)), Default::default());
    draw(cx);
    assert_eq!(model.borrow().changes, ["a"]);
    assert!(!painted(cx, LIST_HIGHLIGHT));
    trigger(cx, &model);
    model.borrow_mut().disabled = true;
    draw(cx);
    trigger(cx, &model);
    key(cx, "enter");
    assert!(!painted(cx, LIST_HIGHLIGHT));
    assert_eq!(model.borrow().changes, ["a"]);
}

#[test]
fn invalid_or_unavailable_choices_do_not_commit() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, false);
    for items in [
        vec![Choice::new("a", "One"), Choice::new("a", "Two")],
        vec![],
        vec![Choice::new("z", "Disabled").disabled(true)],
    ] {
        model.borrow_mut().items = items;
        draw(cx);
        trigger(cx, &model);
        key(cx, "tab");
        key(cx, "down");
        assert!(!painted(cx, LIST_HIGHLIGHT));
        key(cx, "enter");
        assert!(model.borrow().changes.is_empty());
    }
}

#[test]
fn dialog_traps_focus_and_restores_only_after_parent_accepts() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, true);
    key(cx, "tab");
    let previous = focus(cx);
    model.borrow_mut().open = true;
    draw(cx);
    assert_ne!(focus(cx), previous);
    assert!(painted(cx, SURFACE));
    key(cx, "enter");
    assert_eq!(model.borrow().dismissals, 0);
    key(cx, "tab");
    let first = focus(cx);
    key(cx, "tab");
    let second = focus(cx);
    assert_ne!(first, previous);
    assert_ne!(second, previous);
    assert_ne!(first, second);
    key(cx, "tab");
    assert_eq!(focus(cx), first);
    key(cx, "shift-tab");
    assert_eq!(focus(cx), second);
    key(cx, "escape");
    assert_eq!(model.borrow().dismissals, 1);
    assert_eq!(focus(cx), second);
    model.borrow_mut().open = false;
    draw(cx);
    assert_eq!(focus(cx), previous);
    assert!(!painted(cx, SURFACE));
    assert_eq!(model.borrow().dismissals, 1);
}

#[derive(Default)]
struct Dialogs {
    a: bool,
    b: bool,
    nested: bool,
    remove_trigger: bool,
    remount: bool,
    requests: Vec<&'static str>,
}

fn dialogs(scope: &mut Scope<'_>, model: Rc<RefCell<Dialogs>>) -> View {
    let flags = model.borrow();
    let trigger = scope.native_state(0, |_, cx| cx.focus_handle().tab_stop(true));
    let field = scope.native_state(1, |_, cx| cx.focus_handle().tab_stop(true));
    let props = |open, title: &'static str, children| {
        let target = model.clone();
        Dialog::Props {
            open,
            title: title.to_owned(),
            children,
            on_dismiss: Callback::new(move |()| target.borrow_mut().requests.push(title)),
        }
    };
    let mut outer = Children::default();
    outer.push(scope.with_context(|_, cx| {
        div()
            .track_focus(field.read(cx))
            .size_4()
            .into_any_element()
    }));
    // Nested slots are assembled before their parent, in the opposite order
    // to the native layer stack.
    if flags.nested {
        outer.push(scope.child(
            2,
            Dialog::render,
            props(flags.b, "Modal B", Children::default()),
        ));
    }
    let a = scope.child(
        if flags.remount { 4 } else { 3 },
        Dialog::render,
        props(flags.a, "Modal A", outer),
    );
    div()
        .size_full()
        .when(!flags.remove_trigger, |root| {
            root.child(scope.with_context(|_, cx| div().track_focus(trigger.read(cx)).size_full()))
        })
        .child(a)
        .when(!flags.nested, |root| {
            root.child(scope.child(
                5,
                Dialog::render,
                props(flags.b, "Modal B", Children::default()),
            ))
        })
        .into_any_element()
}

fn show(cx: &mut VisualTestContext, model: &Rc<RefCell<Dialogs>>, a: bool, b: bool) {
    model.borrow_mut().a = a;
    model.borrow_mut().b = b;
    draw(cx);
    cx.run_until_parked();
}

#[test]
fn sibling_swap_remount_and_unrendered_trigger() {
    let mut app = TestAppContext::single();
    app.update(init);
    let model = Rc::new(RefCell::new(Dialogs::default()));
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(dialogs, model.clone(), w, cx));
    key(cx, "tab");
    let background = focus(cx);
    for (a, b) in [(false, true), (true, false), (false, true), (true, false)] {
        show(cx, &model, a, b);
        assert_ne!(focus(cx), background);
        key(cx, "escape");
        assert_eq!(
            model.borrow_mut().requests.pop(),
            Some(if a { "Modal A" } else { "Modal B" })
        );
    }
    let old = focus(cx);
    model.borrow_mut().remount = true;
    show(cx, &model, true, false);
    assert_ne!(focus(cx), old);
    show(cx, &model, false, false);
    assert_eq!(focus(cx), background);
    show(cx, &model, true, false);
    // The entity is still alive, but its focus target is no longer mounted.
    model.borrow_mut().remove_trigger = true;
    show(cx, &model, false, false);
    assert!(cx.update(|window, cx| window.focused(cx)).is_none());
}

#[test]
fn nested_dialog_returns_to_last_child_and_ignores_unused_slots() {
    let mut app = TestAppContext::single();
    app.update(init);
    let model = Rc::new(RefCell::new(Dialogs {
        nested: true,
        ..Default::default()
    }));
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(dialogs, model.clone(), w, cx));
    cx.simulate_accessibility_activation();
    key(cx, "tab");
    let background = focus(cx);
    show(cx, &model, false, true);
    assert_eq!(focus(cx), background);
    show(cx, &model, true, false);
    key(cx, "tab");
    let child = focus(cx);
    show(cx, &model, true, true);
    assert_ne!(focus(cx), child);
    let nested = focus(cx);
    for (scale, width, height) in [
        (1., 480., 320.),
        (1.25, 412., 286.),
        (1.5, 360., 250.),
        (2., 480., 360.),
        (1., 480., 320.),
    ] {
        cx.simulate_scale_factor_change(scale);
        cx.simulate_resize(gpui::size(px(width), px(height)));
        draw(cx);
        assert_eq!(focus(cx), nested);
        for direction in ["tab", "shift-tab"] {
            key(cx, direction);
            assert_eq!(focus(cx), nested);
        }
    }
    key(cx, "escape");
    assert_eq!(model.borrow_mut().requests.pop(), Some("Modal B"));
    let tree = cx.update(|window, _| window.debug_a11y_tree_json().unwrap());
    let json: gpui::private::serde_json::Value =
        gpui::private::serde_json::from_str(&tree).unwrap();
    let focused = &json["nodes"][json["gpui_focus"].as_str().unwrap()]["aria"];
    assert_eq!(focused["label"], "Modal B");
    assert_eq!(focused["role"], "Dialog");
    cx.simulate_click(point(px(8.), px(8.)), Default::default());
    draw(cx);
    assert_eq!(model.borrow_mut().requests.pop(), Some("Modal B"));
    assert!(model.borrow().requests.is_empty());
    show(cx, &model, true, false);
    assert_eq!(focus(cx), child);
    show(cx, &model, false, false);
    assert_eq!(focus(cx), background);
    show(cx, &model, true, true);
    key(cx, "escape");
    assert_eq!(model.borrow_mut().requests.pop(), Some("Modal B"));
    show(cx, &model, false, true);
    assert_eq!(focus(cx), background);
}

#[test]
fn covered_release_and_window_close_cannot_steal_focus() {
    let mut app = TestAppContext::single();
    app.update(init);
    let mut other = app.clone();
    let models = [
        Rc::new(RefCell::new(Dialogs::default())),
        Rc::new(RefCell::new(Dialogs::default())),
    ];
    let (_, one) = app.add_window_view(|w, cx| Root::mount_with(dialogs, models[0].clone(), w, cx));
    let (_, two) =
        other.add_window_view(|w, cx| Root::mount_with(dialogs, models[1].clone(), w, cx));
    key(two, "tab");
    let background = focus(two);
    show(one, &models[0], true, false);
    show(two, &models[1], true, false);
    show(two, &models[1], true, true);
    let top = focus(two);
    show(two, &models[1], false, true);
    assert_eq!(focus(two), top);
    one.update(|window, _| window.remove_window());
    two.run_until_parked();
    assert_eq!(focus(two), top);
    key(two, "escape");
    assert_eq!(models[1].borrow_mut().requests.pop(), Some("Modal B"));
    show(two, &models[1], false, false);
    assert_eq!(focus(two), background);
}

#[test]
fn disabling_a_focused_select_keeps_modal_keys_until_unmount() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, true);
    key(cx, "tab");
    let previous = focus(cx);
    model.borrow_mut().open = true;
    draw(cx);
    trigger(cx, &model);
    assert!(painted(cx, LIST_HIGHLIGHT));
    model.borrow_mut().disabled = true;
    draw(cx);
    assert!(!painted(cx, LIST_HIGHLIGHT));
    key(cx, "escape");
    assert_eq!(model.borrow().dismissals, 1);
    model.borrow_mut().removed = true;
    draw(cx);
    cx.run_until_parked();
    assert_eq!(focus(cx), previous);
    assert_eq!(model.borrow().dismissals, 1);
}

#[test]
fn dialog_blocks_background_and_inner_select_handles_first_escape() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, true);
    let outside = point(px(8.), px(8.));
    cx.simulate_click(outside, Default::default());
    assert_eq!(model.borrow().background_presses, 1);
    model.borrow_mut().open = true;
    draw(cx);
    let field = measured(model.borrow().field);
    cx.simulate_click(field.origin - point(px(8.), px(8.)), Default::default());
    draw(cx);
    assert_eq!(model.borrow().dismissals, 0);
    trigger(cx, &model);
    assert!(painted(cx, LIST_HIGHLIGHT));
    key(cx, "escape");
    assert!(!painted(cx, LIST_HIGHLIGHT));
    assert_eq!(model.borrow().dismissals, 0);
    key(cx, "escape");
    assert_eq!(model.borrow().dismissals, 1);
    cx.simulate_click(outside, Default::default());
    draw(cx);
    assert_eq!(model.borrow().dismissals, 2);
    assert_eq!(model.borrow().background_presses, 1);
    assert!(painted(cx, SURFACE));
}

#[test]
fn long_dialog_scrolls_within_the_viewport() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, true);
    cx.simulate_resize(gpui::size(px(390.), px(280.)));
    model.borrow_mut().open = true;
    model.borrow_mut().tall = true;
    draw(cx);
    cx.update(|w, _| {
        let panel = w
            .painted_quads()
            .iter()
            .find(|q| q.background == rgb(SURFACE).into())
            .unwrap()
            .bounds;
        assert!(panel.size.height.0 <= 248. * w.scale_factor());
        assert!(panel.size.width.0 <= 358. * w.scale_factor());
    });
    let before = measured(model.borrow().end);
    assert!(before.top() >= px(280.), "already visible: {before:?}");
    cx.simulate_event(gpui::ScrollEvent {
        position: point(px(190.), px(140.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-800.))),
        ..Default::default()
    });
    cx.run_until_parked();
    draw(cx);
    let end = measured(model.borrow().end);
    assert!(end.top() > px(0.) && end.bottom() < px(280.), "{end:?}");
    assert_eq!(model.borrow().dismissals, 0);
}

#[test]
fn select_trigger_rejects_mixed_releases_and_cross_scale_clicks() {
    for scale in [false, true] {
        let mut app = TestAppContext::single();
        let (model, cx) = mount(&mut app, false);
        let position = measured(model.borrow().field).center();
        cx.simulate_mouse_down(position, MouseButton::Left, Default::default());
        if scale {
            cx.simulate_scale_factor_change(1.5);
            draw(cx);
        }
        let button = if scale {
            MouseButton::Left
        } else {
            MouseButton::Right
        };
        cx.simulate_mouse_up(position, button, Default::default());
        draw(cx);
        assert!(
            !painted(cx, LIST_HIGHLIGHT),
            "invalid click, scale change: {scale}"
        );
        trigger(cx, &model);
        assert!(painted(cx, LIST_HIGHLIGHT));
    }
}

#[test]
fn controlled_layer_cannot_override_modal_or_another_windows_context() {
    use rui::primitives::Layer;
    use std::cell::Cell;
    let mut app = TestAppContext::single();
    app.update(init);
    let mut other = app.clone();
    let show = Rc::new(Cell::new(false));
    let modal = Rc::new(Cell::new(true));
    let (_, one) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |s, (show, modal): (Rc<Cell<bool>>, Rc<Cell<bool>>)| {
                div()
                    .size_full()
                    .child(
                        s.child(
                            0,
                            Layer::render,
                            Layer::Props::builder()
                                .label("background".into())
                                .trigger(Children::default())
                                .children(Children::default())
                                .open(show.get())
                                .on_open_change(Callback::new(|_| {}))
                                .finish_props(),
                        ),
                    )
                    .child(s.child(
                        1,
                        Dialog::render,
                        Dialog::Props {
                            open: modal.get(),
                            title: "foreground".into(),
                            children: Children::default(),
                            on_dismiss: Callback::new(|_| {}),
                        },
                    ))
                    .into_any_element()
            },
            (show.clone(), modal.clone()),
            w,
            cx,
        )
    });
    let (_, two) = other
        .add_window_view(|w, cx| Root::mount_with(|_, ()| div().into_any_element(), (), w, cx));
    let activate = |cx: &mut VisualTestContext| {
        cx.update(|w, _| w.activate_window());
        cx.run_until_parked();
    };
    let claimed = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| gpui_base::GlobalState::is_in_deferred_context(cx))
    };
    activate(one);
    draw(one);
    let dialog = focus(one);
    show.set(true);
    draw(one);
    assert_eq!(focus(one), dialog);
    assert!(!claimed(one));
    modal.set(false);
    draw(one);
    draw(one);
    assert!(claimed(one));
    activate(two);
    assert!(!claimed(two));
    activate(one);
    assert!(claimed(one));
}
