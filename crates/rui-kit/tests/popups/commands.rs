use super::*;
use gpui::{Bounds, MouseButton, Pixels};
use rui_kit::{Choice, ContextMenu, Dialog, DropdownMenu, Toast};

#[derive(Default)]
struct Commands {
    items: Vec<Choice>,
    selected: Vec<String>,
    modal: bool,
    disabled: bool,
    dismissals: usize,
    notice: bool,
    clicks: usize,
    removed: bool,
}
type Log = Rc<RefCell<Commands>>;

fn commands(scope: &mut Scope<'_>, log: Log) -> View {
    let data = log.borrow();
    let colors = Theme {
        surface: SURFACE,
        subtle: INK,
        ..Theme::light()
    };
    rui::provide(colors, || {
        let on_select = {
            let log = log.clone();
            Callback::new(move |id| log.borrow_mut().selected.push(id))
        };
        let mut content = div().flex().flex_col().items_start().gap(px(8.));
        if !data.removed {
            let button = scope.child(
                0,
                DropdownMenu::render,
                DropdownMenu::Props {
                    label: "Commands".into(),
                    items: data.items.clone(),
                    children: slot("Actions"),
                    on_select: on_select.clone(),
                    disabled: data.disabled,
                },
            );
            let area = scope.child(
                1,
                ContextMenu::render,
                ContextMenu::Props {
                    label: "Area".into(),
                    items: data.items.clone(),
                    children: slot(div().w(px(290.)).h(px(80.)).child("Target")),
                    on_select,
                    disabled: data.disabled,
                },
            );
            content = content.child(button).child(area);
        }
        let clicks = log.clone();
        content = content.child(
            div()
                .id("outside")
                .focusable()
                .tab_stop(true)
                .w(px(80.))
                .h(px(30.))
                .on_click(move |_, _, _| clicks.borrow_mut().clicks += 1)
                .child("Other"),
        );
        if data.modal {
            let close = log.clone();
            return scope.child(
                2,
                Dialog::render,
                Dialog::Props {
                    open: true,
                    title: "Dialog".into(),
                    children: slot(content),
                    on_dismiss: Callback::new(move |_| close.borrow_mut().dismissals += 1),
                },
            );
        }
        let close = log.clone();
        let notice = scope.child(
            3,
            Toast::render,
            Toast::Props {
                open: data.notice,
                message: "Task complete".into(),
                dismiss_label: "Dismiss".into(),
                on_dismiss: Callback::new(move |_| close.borrow_mut().dismissals += 1),
            },
        );
        content.child(notice).into_any_element()
    })
}
fn setup(app: &mut TestAppContext, modal: bool) -> (Log, &mut VisualTestContext) {
    app.update(init);
    let model = Rc::new(RefCell::new(Commands {
        items: vec![
            Choice::new("a", "Alpha"),
            Choice::new("b", "Beta").disabled(true),
            Choice::new("c", "Gamma"),
        ],
        modal,
        ..Default::default()
    }));
    let input = model.clone();
    let (_, cx) = app.add_window_view(move |w, cx| Root::mount_with(commands, input, w, cx));
    cx.simulate_resize(size(px(480.), px(340.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    draw(cx);
    (model, cx)
}
fn rect(cx: &mut VisualTestContext, color: u32) -> Bounds<Pixels> {
    cx.update(|w, _| {
        let b = w
            .painted_quads()
            .iter()
            .find(|q| q.background == rgb(color).into())
            .expect("missing painted surface")
            .bounds;
        let s = w.scale_factor();
        Bounds::new(
            point(px(b.origin.x.0 / s), px(b.origin.y.0 / s)),
            size(px(b.size.width.0 / s), px(b.size.height.0 / s)),
        )
    })
}
fn active(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| gpui_base::GlobalState::is_in_deferred_context(cx))
}
fn right(cx: &mut VisualTestContext, x: f32, y: f32) {
    let position = point(px(x), px(y));
    cx.simulate_mouse_down(position, MouseButton::Right, Default::default());
    cx.simulate_mouse_up(position, MouseButton::Right, Default::default());
    draw(cx);
}

#[test]
fn dropdown_keeps_command_identity_and_handles_unavailable_items() {
    let mut app = TestAppContext::single();
    let (log, cx) = setup(&mut app, false);
    press(cx, "tab");
    let button = focus(cx).unwrap();
    press(cx, "enter");
    assert!(active(cx));
    assert!(cx.update(|w, _| w.debug_a11y_tree_json().unwrap().contains("MenuItem")));
    press(cx, "down");
    log.borrow_mut().items.swap(0, 2);
    draw(cx);
    press(cx, "enter");
    assert_eq!(log.borrow().selected, ["c"]);
    assert_eq!(focus(cx), Some(button.clone()));
    press(cx, "space");
    press(cx, "end");
    log.borrow_mut().items.pop();
    draw(cx);
    press(cx, "space");
    assert_eq!(log.borrow().selected, ["c", "c"]);
    click(cx, 18., 16.);
    assert!(active(cx));
    click(cx, 18., 16.);
    assert!(!active(cx));
    click(cx, 18., 16.);
    assert!(active(cx));
    log.borrow_mut().items[0].disabled = true;
    draw(cx);
    assert!(!active(cx));
    click(cx, 18., 16.);
    right(cx, 50., 50.);
    assert!(!active(cx));
    assert_eq!(log.borrow().selected.len(), 2);
}

#[test]
fn context_menu_uses_pointer_and_keyboard_anchor_and_dismisses_without_stealing_clicks() {
    let mut app = TestAppContext::single();
    let (log, cx) = setup(&mut app, false);
    click(cx, 120., 75.);
    assert!(!active(cx));
    right(cx, 120., 75.);
    assert!(active(cx));
    let menu = rect(cx, SURFACE);
    assert_eq!(menu.origin, point(px(120.), px(75.)));
    click(cx, 155., 120.);
    assert!(log.borrow().selected.is_empty());
    click(cx, 155., 149.);
    assert_eq!(log.borrow().selected, ["c"]);
    assert!(!active(cx));
    right(cx, 287., 115.);
    assert!(rect(cx, SURFACE).right() <= px(480.));
    click(cx, 30., 140.);
    assert_eq!(log.borrow().clicks, 1);
    let other = focus(cx).unwrap();
    assert!(!active(cx));
    press(cx, "shift-tab");
    let area = focus(cx).unwrap();
    assert_ne!(area, other);
    press(cx, "shift-f10");
    assert!(active(cx));
    let menu = rect(cx, SURFACE);
    assert!(menu.origin.x <= px(10.) && menu.origin.y >= px(118.));
    press(cx, "escape");
    assert_eq!(focus(cx), Some(area));
    right(cx, 125., 67.);
    assert!(active(cx));
    log.borrow_mut().removed = true;
    draw(cx);
    draw(cx);
    assert!(!active(cx));
}

#[test]
fn menu_inside_dialog_owns_first_escape() {
    let mut app = TestAppContext::single();
    let (log, cx) = setup(&mut app, true);
    press(cx, "tab");
    press(cx, "enter");
    assert!(active(cx));
    press(cx, "escape");
    assert!(!active(cx));
    assert_eq!(log.borrow().dismissals, 0);
    press(cx, "escape");
    assert_eq!(log.borrow().dismissals, 1);
}

#[test]
fn disabled_menus_ignore_pointer_activation_until_reenabled() {
    let mut app = TestAppContext::single();
    let (log, cx) = setup(&mut app, false);
    log.borrow_mut().disabled = true;
    draw(cx);
    click(cx, 30., 16.);
    assert!(!active(cx));
    right(cx, 120., 75.);
    assert!(!active(cx));
    assert!(log.borrow().selected.is_empty());
    log.borrow_mut().disabled = false;
    draw(cx);
    right(cx, 120., 75.);
    assert!(active(cx));
    press(cx, "escape");
    click(cx, 30., 16.);
    assert!(active(cx));
}

#[test]
fn disabling_open_menus_blocks_reopening_but_preserves_dialog_escape() {
    for context in [false, true] {
        let mut app = TestAppContext::single();
        let (log, cx) = setup(&mut app, true);
        press(cx, "tab");
        if context {
            press(cx, "tab");
            press(cx, "shift-f10");
        } else {
            press(cx, "enter");
        }
        assert!(active(cx));
        log.borrow_mut().disabled = true;
        draw(cx);
        assert!(!active(cx));
        for key in ["shift-f10", "down", "enter"] {
            press(cx, key);
            assert!(!active(cx));
        }
        assert!(log.borrow().selected.is_empty());
        press(cx, "escape");
        assert_eq!(log.borrow().dismissals, 1);
    }
}

#[test]
fn disabling_an_open_context_menu_keeps_the_dialog_escape_path() {
    let mut app = TestAppContext::single();
    let (log, cx) = setup(&mut app, true);
    for key in ["tab", "tab", "shift-f10", "shift-f10"] {
        press(cx, key);
    }
    assert!(active(cx));
    log.borrow_mut().items.clear();
    draw(cx);
    assert!(!active(cx));
    press(cx, "escape");
    assert_eq!(log.borrow().dismissals, 1);
}

#[test]
fn notification_does_not_move_focus_and_waits_for_its_owner() {
    let mut app = TestAppContext::single();
    let (log, cx) = setup(&mut app, false);
    press(cx, "tab");
    let before = focus(cx).unwrap();
    log.borrow_mut().notice = true;
    draw(cx);
    assert_eq!(focus(cx), Some(before.clone()));
    assert!(cx.update(|w, _| w.debug_a11y_tree_json().unwrap().contains("Task complete")));
    let toast = rect(cx, SURFACE);
    assert_eq!(toast.bottom_right(), point(px(464.), px(324.)));
    click(cx, 444., 303.);
    assert_eq!(log.borrow().dismissals, 1);
    assert_eq!(focus(cx), Some(before));
    assert!(painted(cx, SURFACE));
    log.borrow_mut().notice = false;
    draw(cx);
    assert!(!painted(cx, SURFACE));
}

#[test]
fn scaled_menus_keep_their_command_and_restore_the_trigger() {
    for context in [false, true] {
        let mut app = TestAppContext::single();
        let (log, cx) = setup(&mut app, false);
        press(cx, "tab");
        if context {
            press(cx, "tab");
        }
        let trigger = focus(cx).unwrap();
        press(cx, if context { "shift-f10" } else { "enter" });
        press(cx, "end");
        for (scale, width, height) in [
            (1.25, 360., 240.),
            (1.5, 300., 195.),
            (2., 520., 380.),
            (1., 480., 340.),
        ] {
            cx.simulate_scale_factor_change(scale);
            cx.simulate_resize(size(px(width), px(height)));
            draw(cx);
            assert!(active(cx));
            let menu = rect(cx, SURFACE);
            assert!(menu.origin.x >= px(0.) && menu.origin.y >= px(0.));
            assert!(
                menu.right() <= px(width + 1.) && menu.bottom() <= px(height + 1.),
                "{menu:?}"
            );
        }
        press(cx, "enter");
        assert_eq!(log.borrow().selected, ["c"]);
        assert!(!active(cx));
        assert_eq!(focus(cx), Some(trigger));
    }
}
