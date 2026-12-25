use gpui::{MouseButton, TestAppContext, VisualTestContext, div, point, prelude::*, px, size};
use rui::{
    Callback,
    native::{Root, Scope, View, init},
};
use rui_kit::{NumberInput, Slider};
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Settings {
    disabled: bool,
    readonly: bool,
    value: f64,
    end: bool,
    numbers: Vec<f64>,
    requests: Vec<(usize, f32)>,
}
type Model = Rc<RefCell<Settings>>;
fn render(scope: &mut Scope<'_>, model: Model) -> View {
    let state = model.borrow();
    let log = model.clone();
    let field = scope.child(
        0,
        NumberInput::render,
        NumberInput::Props::builder()
            .label("Scale".into())
            .value(state.value)
            .min(-1.)
            .max(2.)
            .step(0.25)
            .disabled(state.disabled)
            .readonly(state.readonly)
            .on_change(Callback::new(move |v| log.borrow_mut().numbers.push(v)))
            .finish_props(),
    );
    let mut node = div().flex().flex_col().w_full().child(field);
    for i in 1..=2 {
        let log = model.clone();
        node = node.child(
            scope.child(
                i,
                Slider::render,
                Slider::Props::builder()
                    .label(format!("Track {i}"))
                    .value(if state.end { 10. } else { 5. })
                    .min(if state.end { 0. } else { 1. })
                    .max(10.)
                    .step(if state.end { 3. } else { 2. })
                    .disabled(state.disabled)
                    .on_change(Callback::new(move |value| {
                        log.borrow_mut().requests.push((i, value))
                    }))
                    .finish_props(),
            ),
        );
    }
    node.into_any_element()
}
fn mount(app: &mut TestAppContext) -> (Model, &mut VisualTestContext) {
    app.update(init);
    let model = Model::default();
    let data = model.clone();
    let (_, cx) = app.add_window_view(move |w, cx| Root::mount_with(render, data, w, cx));
    cx.simulate_resize(size(px(320.), px(160.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    (model, cx)
}
fn key(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    cx.run_until_parked();
}
fn tree(cx: &mut VisualTestContext) -> String {
    cx.update(|w, _| w.debug_a11y_tree_json().unwrap())
}
fn redraw(cx: &mut VisualTestContext) {
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}
fn replace(cx: &mut VisualTestContext, text: &str) {
    key(
        cx,
        if cfg!(target_os = "macos") {
            "cmd-a"
        } else {
            "ctrl-a"
        },
    );
    cx.simulate_input(text);
    cx.run_until_parked();
}
#[test]
fn incomplete_drafts_cancel_commit_and_restore_rejected_values() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    key(cx, "tab");
    let has = |cx: &mut VisualTestContext, text: &str| {
        let t = tree(cx);
        assert!(t.contains(&format!("\"value\": \"{text}\"")), "{t}");
    };
    replace(cx, "-");
    has(cx, "-");
    key(cx, "enter");
    has(cx, "0");
    replace(cx, "1.");
    has(cx, "1.");
    key(cx, "escape");
    has(cx, "0");
    assert!(model.borrow().numbers.is_empty());
    replace(cx, "-0.72");
    key(cx, "enter");
    has(cx, "0");
    key(cx, "up");
    key(cx, "down");
    replace(cx, "99");
    key(cx, "tab");
    has(cx, "0");
    assert_eq!(model.borrow().numbers, [-0.75, 0.25, -0.25, 2.]);
    key(cx, "shift-tab");
    replace(cx, "1.25");
    model.borrow_mut().value = 1.5;
    redraw(cx);
    has(cx, "1.5");
    key(cx, "enter");
    assert_eq!(model.borrow().numbers.len(), 4);
    cx.simulate_click(point(px(303.), px(16.)), Default::default());
    cx.run_until_parked();
    assert_eq!(model.borrow().numbers.last(), Some(&1.75));
    model.borrow_mut().readonly = true;
    redraw(cx);
    key(cx, "up");
    key(cx, "enter");
    assert_eq!(model.borrow().numbers.len(), 5);
}

#[test]
fn slider_keys_and_drag_use_the_controlled_value_and_instance() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    for k in ["tab", "tab", "right", "right", "home", "end"] {
        key(cx, k);
    }
    assert_eq!(
        model.borrow().requests,
        [(1, 7.), (1, 7.), (1, 1.), (1, 10.)]
    );
    let start = point(px(143.), px(74.));
    let end = point(px(315.), px(45.));
    cx.simulate_mouse_down(start, MouseButton::Left, Default::default());
    cx.simulate_mouse_move(
        point(px(200.), px(74.)),
        Some(MouseButton::Left),
        Default::default(),
    );
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Default::default());
    cx.simulate_mouse_up(end, MouseButton::Left, Default::default());
    cx.run_until_parked();
    assert_eq!(model.borrow().requests.last(), Some(&(2, 10.)));
    assert!(model.borrow().requests[4..].iter().all(|(id, _)| *id == 2));
    let count = model.borrow().requests.len();
    model.borrow_mut().disabled = true;
    redraw(cx);
    key(cx, "left");
    cx.simulate_click(point(px(12.), px(74.)), Default::default());
    cx.run_until_parked();
    assert_eq!(model.borrow().requests.len(), count);
}

#[test]
fn invalid_draft_cannot_decrement_and_short_last_interval_is_one_step() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    key(cx, "tab");
    replace(cx, "-");
    key(cx, "down");
    let numbers = model.borrow().numbers.clone();
    model.borrow_mut().end = true;
    redraw(cx);
    key(cx, "tab");
    key(cx, "left");
    assert_eq!(
        (numbers, model.borrow().requests.clone()),
        (vec![], vec![(1, 9.)])
    );
}

#[test]
fn hundredths_leave_the_maximum_even_when_the_final_grid_point_rounds_up() {
    let mut app = TestAppContext::single();
    app.update(init);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let log = requests.clone();
    let props = Slider::Props::builder()
        .label("Opacity".into())
        .value(1.)
        .max(1.)
        .step(0.01)
        .on_change(Callback::new(move |v| log.borrow_mut().push(v)))
        .finish_props();
    let (_, cx) = app.add_window_view(move |w, cx| Root::mount_with(Slider::render, props, w, cx));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    key(cx, "tab");
    key(cx, "left");
    assert_eq!(*requests.borrow(), [0.99]);
}

#[test]
fn incrementing_an_invalid_draft_at_max_restores_without_a_request() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app);
    model.borrow_mut().value = 2.;
    redraw(cx);
    key(cx, "tab");
    for keyboard in [true, false] {
        replace(cx, "-");
        assert!(tree(cx).contains(r#""value": "-""#));
        if keyboard {
            key(cx, "up");
        } else {
            cx.simulate_click(point(px(303.), px(16.)), Default::default());
            cx.run_until_parked();
        }
        assert!(tree(cx).contains(r#""value": "2""#));
        assert!(model.borrow().numbers.is_empty());
    }
}
