use gpui::{
    Bounds, FocusHandle, Pixels, Point, TestAppContext, VisualTestContext, div, point, prelude::*,
    px, rgb, size,
};
use rui::{
    Callback, Children,
    native::{Root, Scope, View, init},
};
use rui_kit::{Date, DatePicker, Dialog, Theme};
use std::{cell::RefCell, rc::Rc};

const SELECTED: u32 = 0x2357ad;
const SURFACE: u32 = 0x1b2943;

type Model = Rc<RefCell<Example>>;
struct Example {
    value: Date,
    min: Option<Date>,
    max: Option<Date>,
    changes: Vec<Date>,
    disabled: bool,
    modal: bool,
    dismissals: usize,
    removed: bool,
    field: Option<Bounds<Pixels>>,
}

fn date(year: i16, month: i8, day: i8) -> Date {
    Date::new(year, month, day).unwrap()
}

fn example(scope: &mut Scope<'_>, model: Model) -> View {
    let data = model.borrow();
    let root = div().size_full().flex().flex_col().items_start();
    if data.removed {
        return root.into_any_element();
    }
    let changes = model.clone();
    let theme = Theme {
        accent: SELECTED,
        surface: SURFACE,
        ..Theme::dark()
    };
    let picker = rui::provide(theme, || {
        scope.child(
            0,
            DatePicker::render,
            DatePicker::Props::builder()
                .label("Due date".into())
                .value(data.value)
                .min(data.min)
                .max(data.max)
                .disabled(data.disabled)
                .on_change(Callback::new(move |day| {
                    changes.borrow_mut().changes.push(day)
                }))
                .finish_props(),
        )
    });
    let field = model.clone();
    let picker = div()
        .on_children_prepainted(move |bounds, _, _| {
            field.borrow_mut().field = Some(bounds[0]);
        })
        .child(picker)
        .into_any_element();
    if !data.modal {
        return root
            .child(picker)
            .child(
                div()
                    .id("other")
                    .focusable()
                    .tab_stop(true)
                    .mt(px(320.))
                    .w(px(150.))
                    .h(px(32.))
                    .child("Other"),
            )
            .into_any_element();
    }
    let mut children = Children::default();
    children.push(picker);
    let requests = model.clone();
    root.child(scope.child(
        1,
        Dialog::render,
        Dialog::Props {
            title: "Edit".into(),
            children,
            open: true,
            on_dismiss: Callback::new(move |()| requests.borrow_mut().dismissals += 1),
        },
    ))
    .into_any_element()
}

fn mount(app: &mut TestAppContext, value: Date) -> (Model, &mut VisualTestContext) {
    app.update(init);
    let model = Rc::new(RefCell::new(Example {
        value,
        min: None,
        max: None,
        changes: Vec::new(),
        disabled: false,
        modal: false,
        dismissals: 0,
        removed: false,
        field: None,
    }));
    let input = model.clone();
    let (_, cx) = app.add_window_view(move |w, cx| Root::mount_with(example, input, w, cx));
    cx.simulate_resize(size(px(560.), px(480.)));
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

fn key(cx: &mut VisualTestContext, key: &str) {
    cx.simulate_keystrokes(key);
    draw(cx);
}

fn click(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_click(at, Default::default());
    draw(cx);
}

fn trigger(cx: &mut VisualTestContext, model: &Model) {
    let field = model.borrow().field.unwrap();
    click(cx, field.center());
}

fn focus(cx: &mut VisualTestContext) -> Option<FocusHandle> {
    cx.update(|w, cx| w.focused(cx))
}

fn open(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| gpui_base::GlobalState::is_in_deferred_context(cx))
}

// Use the actual painted calendar / selected cell, even in release builds.
fn painted(cx: &mut VisualTestContext, color: u32) -> Option<Bounds<Pixels>> {
    cx.update(|w, _| {
        let scale = w.scale_factor();
        let q = w
            .painted_quads()
            .into_iter()
            .filter(|q| q.background == rgb(color).into())
            .max_by(|a, b| a.bounds.size.height.0.total_cmp(&b.bounds.size.height.0))?;
        let b = q.bounds;
        Some(Bounds::new(
            point(px(b.origin.x.0 / scale), px(b.origin.y.0 / scale)),
            size(px(b.size.width.0 / scale), px(b.size.height.0 / scale)),
        ))
    })
}

#[test]
fn keyboard_leap_day_rejection_and_external_changes() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, date(2024, 2, 28));
    key(cx, "tab");
    let button = focus(cx).unwrap();
    key(cx, "enter");
    assert_ne!(focus(cx).unwrap(), button);
    let initial = painted(cx, SELECTED).unwrap();
    key(cx, "right");
    assert_eq!(painted(cx, SELECTED), Some(initial));
    assert!(model.borrow().changes.is_empty());
    key(cx, "enter");
    assert_eq!(focus(cx), Some(button.clone()));
    assert_eq!(model.borrow().changes, [date(2024, 2, 29)]);
    assert!(!open(cx));
    // Parent rejected the proposal. Reopening and confirming without moving is a no-op.
    key(cx, "space");
    assert_eq!(painted(cx, SELECTED), Some(initial));
    key(cx, "space");
    assert_eq!(model.borrow().changes.len(), 1);
    assert!(!open(cx));
    key(cx, "down");
    key(cx, "left");
    model.borrow_mut().value = date(2024, 2, 29);
    draw(cx);
    key(cx, "right");
    key(cx, "space");
    assert_eq!(
        model.borrow().changes,
        [date(2024, 2, 29), date(2024, 3, 1)]
    );
    assert_eq!(focus(cx), Some(button));
}

#[test]
fn month_and_year_navigation_never_commit_until_confirmed() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, date(2024, 1, 31));
    trigger(cx, &model);
    key(cx, "pagedown");
    key(cx, "shift-pagedown");
    assert!(model.borrow().changes.is_empty());
    key(cx, "enter");
    assert_eq!(model.borrow().changes, [date(2025, 2, 28)]);
    trigger(cx, &model);
    key(cx, "pageup");
    key(cx, "shift-pageup");
    key(cx, "escape");
    assert!(!open(cx));
    assert_eq!(model.borrow().changes.len(), 1);
    trigger(cx, &model);
    let bounds = painted(cx, SURFACE).unwrap();
    click(cx, bounds.top_right() + point(px(-60.), px(24.)));
    click(cx, bounds.top_right() + point(px(-22.), px(24.)));
    assert!(open(cx));
    assert_eq!(model.borrow().changes.len(), 1);
    key(cx, "space");
    assert_eq!(model.borrow().changes, [date(2025, 2, 28); 2]);
}

#[test]
fn mouse_selection_disabled_days_toggle_outside_and_unmount() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, date(2024, 2, 28));
    model.borrow_mut().min = Some(date(2024, 2, 28));
    model.borrow_mut().max = Some(date(2024, 2, 29));
    draw(cx);
    trigger(cx, &model);
    let cell = painted(cx, SELECTED).unwrap();
    let offset = point(cell.size.width, px(0.));
    click(cx, cell.center() - offset);
    click(cx, cell.center() + offset + offset);
    assert!(open(cx));
    assert!(model.borrow().changes.is_empty());
    click(cx, cell.center() + offset);
    assert_eq!(model.borrow().changes, [date(2024, 2, 29)]);
    assert!(!open(cx));
    let button = focus(cx).unwrap();
    trigger(cx, &model);
    trigger(cx, &model);
    assert!(!open(cx));
    trigger(cx, &model);
    click(cx, point(px(50.), px(365.)));
    assert!(!open(cx));
    assert_ne!(focus(cx).unwrap(), button);
    trigger(cx, &model);
    assert!(open(cx));
    model.borrow_mut().removed = true;
    draw(cx);
    assert!(!open(cx));
    assert!(focus(cx).is_none());
}

#[test]
fn bounds_are_inclusive_and_reconciled_without_synthetic_changes() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, date(2024, 1, 25));
    model.borrow_mut().min = Some(date(2024, 2, 27));
    model.borrow_mut().max = Some(date(2024, 3, 1));
    draw(cx);
    trigger(cx, &model);
    assert!(painted(cx, SELECTED).is_none());
    key(cx, "pageup");
    key(cx, "left");
    key(cx, "enter");
    assert_eq!(model.borrow().changes, [date(2024, 2, 27)]);
    trigger(cx, &model);
    key(cx, "down");
    key(cx, "right");
    key(cx, "enter");
    assert_eq!(model.borrow().changes.last(), Some(&date(2024, 3, 1)));
    trigger(cx, &model);
    model.borrow_mut().min = Some(date(2024, 2, 29));
    draw(cx);
    key(cx, "enter");
    assert_eq!(model.borrow().changes.last(), Some(&date(2024, 2, 29)));
    model.borrow_mut().max = Some(date(2024, 2, 28));
    draw(cx);
    trigger(cx, &model);
    key(cx, "enter");
    assert!(!open(cx));
    assert_eq!(model.borrow().changes.len(), 3);
}

#[test]
fn six_week_month_and_civil_date_limits() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, date(2025, 8, 31));
    trigger(cx, &model);
    let last = painted(cx, SELECTED).unwrap();
    let popup = painted(cx, SURFACE).unwrap();
    assert!(popup.contains(&last.center()));
    click(cx, last.center() + point(last.size.width, px(0.)));
    assert_eq!(model.borrow().changes, [date(2025, 9, 1)]);
    for (value, arrow, page) in [
        (Date::MIN, "left", "pageup"),
        (Date::MAX, "right", "pagedown"),
    ] {
        model.borrow_mut().value = value;
        draw(cx);
        trigger(cx, &model);
        assert!(painted(cx, SELECTED).is_some());
        key(cx, arrow);
        key(cx, page);
        key(cx, "space");
        assert!(!open(cx));
        assert_eq!(model.borrow().changes.len(), 1);
    }
}

#[test]
fn short_viewport_reveals_the_cursor_on_open_and_navigation() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, date(2025, 8, 31));
    cx.simulate_resize(size(px(320.), px(160.)));
    draw(cx);
    trigger(cx, &model);
    let visible = |cx: &mut VisualTestContext| {
        cx.update(|w, _| {
            let quads = w.painted_quads();
            let cell = quads
                .iter()
                .find(|q| {
                    q.border_color == rgb(Theme::dark().ring_color).into()
                        && q.bounds.size.width.0 < 50. * w.scale_factor()
                })
                .expect("calendar cursor must be painted");
            // GPUI splits a rounded border into separate edge masks.
            let clip = quads
                .iter()
                .filter(|q| q.bounds == cell.bounds && q.border_color == cell.border_color)
                .map(|q| q.content_mask.bounds)
                .reduce(|a, b| a.union(&b))
                .unwrap();
            assert!(
                cell.bounds.top() >= clip.top() && cell.bounds.bottom() <= clip.bottom(),
                "cursor {:?} clipped by {clip:?}",
                cell.bounds
            );
            assert!(cell.bounds.top().0 >= 0. && cell.bounds.bottom().0 <= 160. * w.scale_factor());
        });
    };
    visible(cx);
    for direction in ["up", "down"] {
        for _ in 0..4 {
            key(cx, direction);
            visible(cx);
        }
    }
    key(cx, "end");
    visible(cx);
    key(cx, "enter");
    assert_eq!(model.borrow().changes, [date(2025, 9, 6)]);
}

#[test]
fn tab_leaves_the_calendar_and_disabled_picker_is_skipped() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, date(2024, 2, 28));
    key(cx, "tab");
    let button = focus(cx).unwrap();
    key(cx, "space");
    key(cx, "tab");
    assert!(!open(cx));
    let other = focus(cx).unwrap();
    assert_ne!(button, other);
    key(cx, "shift-tab");
    assert_eq!(focus(cx), Some(button));
    model.borrow_mut().disabled = true;
    draw(cx);
    key(cx, "tab");
    assert_eq!(focus(cx), Some(other.clone()));
    trigger(cx, &model);
    assert_eq!(focus(cx), Some(other));
    assert!(!open(cx));
    assert!(model.borrow().changes.is_empty());
}

#[test]
fn dialog_keeps_escape_and_focus_after_selection_and_disable() {
    let mut app = TestAppContext::single();
    let (model, cx) = mount(&mut app, date(2024, 2, 28));
    model.borrow_mut().modal = true;
    draw(cx);
    key(cx, "tab");
    let trigger_focus = focus(cx).unwrap();
    key(cx, "enter");
    assert!(open(cx));
    key(cx, "escape");
    assert_eq!(focus(cx), Some(trigger_focus.clone()));
    assert_eq!(model.borrow().dismissals, 0);
    key(cx, "enter");
    key(cx, "right");
    key(cx, "enter");
    assert_eq!(model.borrow().changes, [date(2024, 2, 29)]);
    assert_eq!(focus(cx), Some(trigger_focus));
    trigger(cx, &model);
    assert!(open(cx));
    model.borrow_mut().disabled = true;
    draw(cx);
    assert!(!open(cx));
    trigger(cx, &model);
    key(cx, "space");
    assert!(!open(cx));
    key(cx, "escape");
    assert_eq!(model.borrow().dismissals, 1);
    assert_eq!(model.borrow().changes.len(), 1);
}
