use gpui::{IntoElement, Modifiers, TestAppContext, point, px};
use rui::{
    Callback,
    native::{Root, Scope, View, init},
};
use rui_consumer_tests::ForwardAction;
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
struct Input {
    target: Cell<Option<u32>>,
    disabled: Cell<bool>,
    theme: Cell<u32>,
    show: Cell<bool>,
    hit: Rc<Cell<u32>>,
}

fn view(scope: &mut Scope, input: Rc<Input>) -> View {
    if !input.show.get() {
        return gpui::div().into_any_element();
    }
    let props = ForwardAction::Props {
        disabled: input.disabled.get(),
        on_click: input.target.get().map(|id| {
            let hit = input.hit.clone();
            Callback::new(move |()| hit.set(id))
        }),
    };
    rui::provide_eq(input.theme.get(), || {
        scope.child(1, ForwardAction::render, props)
    })
}

#[test]
fn cached_forwarding_tracks_retarget_presence_and_mount() {
    let mut app = TestAppContext::single();
    app.update(init);
    let input = Rc::new(Input::default());
    input.show.set(true);
    input.target.set(Some(1));
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(view, input.clone(), w, cx));
    cx.run_until_parked();
    let redraw = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
    };
    let click = |cx: &mut gpui::VisualTestContext| {
        input.hit.set(0);
        cx.simulate_click(point(px(15.), px(15.)), Modifiers::none());
        cx.run_until_parked();
        input.hit.get()
    };
    redraw(cx);
    #[cfg(feature = "binding-probe")]
    rui::__private::take_boundary_paints();
    input.target.set(Some(17));
    redraw(cx);
    #[cfg(feature = "binding-probe")]
    assert_eq!(rui::__private::take_boundary_paints(), [1, 0, 0]);
    assert_eq!(click(cx), 17);
    // A press can span many parent renders. Activation resolves the last
    // binding; the route must not retain any of the intervening handlers.
    input.hit.set(0);
    let position = point(px(15.), px(15.));
    cx.simulate_mouse_down(position, gpui::MouseButton::Left, Modifiers::none());
    for id in 18..=117 {
        input.target.set(Some(id));
        redraw(cx);
        assert_eq!(Rc::strong_count(&input.hit), 2);
    }
    assert_eq!(input.hit.get(), 0);
    cx.simulate_mouse_up(position, gpui::MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(input.hit.get(), 117);
    input.theme.set(2);
    redraw(cx);
    assert_eq!(click(cx), 117);
    input.target.set(None);
    redraw(cx);
    assert_eq!(click(cx), 0);
    input.target.set(Some(41));
    input.disabled.set(true);
    redraw(cx);
    assert_eq!(click(cx), 0);
    input.disabled.set(false);
    redraw(cx);
    assert_eq!(click(cx), 41);
    input.show.set(false);
    redraw(cx);
    assert_eq!(Rc::strong_count(&input.hit), 1);
    input.target.set(Some(22));
    input.show.set(true);
    redraw(cx);
    assert_eq!(click(cx), 22);
}

#[test]
fn replay_routes_follow_business_keys_across_sort_removal_and_reinsertion() {
    use gpui::{ParentElement, Styled};
    use std::cell::RefCell;
    type Target = Rc<Cell<u32>>;
    type Rows = Rc<RefCell<Vec<(&'static str, Target)>>>;
    fn list(scope: &mut Scope, rows: Rows) -> View {
        let rows = rows.borrow();
        let children = scope.rows(
            4,
            rows.iter()
                .map(|(key, target)| (key.to_string(), target.clone())),
            |scope, target, out| {
                let props = ForwardAction::Props {
                    disabled: false,
                    on_click: Some(Callback::new(move |()| target.update(|n| n + 1))),
                };
                out.push(scope.child(1, ForwardAction::render, props));
            },
        );
        gpui::div()
            .flex()
            .flex_col()
            .children(children)
            .into_any_element()
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let old = Target::default();
    let other = Target::default();
    let new = Target::default();
    let rows = Rc::new(RefCell::new(vec![
        ("a", old.clone()),
        ("a/1", other.clone()),
    ]));
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(list, rows.clone(), w, cx));
    cx.run_until_parked();
    let redraw = |cx: &mut gpui::VisualTestContext| {
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
    };
    let click = |cx: &mut gpui::VisualTestContext, row: usize| {
        cx.simulate_click(
            point(px(15.), px(15. + 40. * row as f32)),
            Modifiers::none(),
        );
        cx.run_until_parked();
    };
    redraw(cx);
    click(cx, 0);
    rows.borrow_mut().reverse();
    redraw(cx);
    click(cx, 0);
    click(cx, 1);
    assert_eq!((old.get(), other.get()), (2, 1));
    rows.borrow_mut().pop();
    redraw(cx);
    assert_eq!(Rc::strong_count(&old), 1);
    rows.borrow_mut().push(("a", new.clone()));
    redraw(cx);
    click(cx, 1);
    assert_eq!((old.get(), other.get(), new.get()), (2, 1, 1));
}
