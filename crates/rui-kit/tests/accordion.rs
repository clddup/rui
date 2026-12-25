use gpui::{KeyUpEvent, Keystroke, TestAppContext, VisualTestContext, point, px, rgb};
use rui::{
    Callback, Children,
    native::{Root, Scope, View, init},
};
use rui_kit::{Accordion, AccordionItem, Button, Theme};
use std::{cell::RefCell, rc::Rc};

#[derive(Debug, PartialEq)]
enum Event {
    First(bool),
    Second(bool),
    Action,
}

#[derive(Default)]
struct Model {
    open: bool,
    disabled: bool,
    events: Vec<Event>,
}

fn render(scope: &mut Scope<'_>, model: Rc<RefCell<Model>>) -> View {
    let log = |event: fn(bool) -> Event| {
        let model = model.clone();
        Callback::new(move |open| model.borrow_mut().events.push(event(open)))
    };
    let action = model.clone();
    let model = model.borrow();
    let mut body = Children::default();
    body.push(
        scope.child(
            0,
            Button::render,
            Button::Props::builder()
                .label("Apply".into())
                .on_click(Callback::new(move |()| {
                    action.borrow_mut().events.push(Event::Action)
                }))
                .finish_props(),
        ),
    );
    let mut children = Children::default();
    children.push(
        scope.child(
            1,
            AccordionItem::render,
            AccordionItem::Props::builder()
                .label("Advanced".into())
                .open(model.open)
                .disabled(model.disabled)
                .on_open_change(log(Event::First))
                .children(body)
                .finish_props(),
        ),
    );
    children.push(
        scope.child(
            2,
            AccordionItem::render,
            AccordionItem::Props::builder()
                .label("Network".into())
                .open(false)
                .on_open_change(log(Event::Second))
                .children(Children::default())
                .finish_props(),
        ),
    );
    scope.child(
        3,
        Accordion::render,
        Accordion::Props {
            label: "Settings".into(),
            children,
        },
    )
}

fn draw(cx: &mut VisualTestContext, open: bool) {
    cx.run_until_parked();
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
        let tree = w.debug_a11y_tree_json().unwrap();
        for name in ["Settings", "Advanced", "Network"] {
            assert!(tree.contains(&format!(r#""label": "{name}""#)), "{tree}");
        }
        assert_eq!(tree.matches(r#""role": "Heading""#).count(), 2);
        assert_eq!(tree.contains(r#""role": "Region""#), open);
        assert_eq!(tree.contains(r#""expanded": true"#), open);
        assert_eq!(tree.contains("Apply"), open);
        let panel = w
            .painted_quads()
            .iter()
            .any(|q| q.background == rgb(Theme::dark().panel).into());
        assert_eq!(panel, open);
    });
}

fn press(cx: &mut VisualTestContext, key: &'static str) {
    cx.simulate_keystrokes(key);
    cx.simulate_event(KeyUpEvent {
        keystroke: Keystroke::parse(key).unwrap(),
    });
    cx.run_until_parked();
}

#[test]
fn controlled_panels_follow_the_owner_and_only_visible_controls_join_tab_order() {
    let mut app = TestAppContext::single();
    app.update(init);
    let model = Rc::new(RefCell::new(Model::default()));
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, model| rui::provide(Theme::dark(), || render(scope, model)),
            model.clone(),
            w,
            cx,
        )
    });
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    draw(cx, false);

    // Reject the pointer request. Enter must ask for the same state again.
    let click = |cx: &mut VisualTestContext| {
        cx.simulate_click(point(px(16.), px(16.)), Default::default());
        cx.run_until_parked();
    };
    click(cx);
    press(cx, "enter");
    draw(cx, false);
    press(cx, "tab");
    press(cx, "space");
    assert_eq!(
        model.borrow().events,
        [Event::First(true), Event::First(true), Event::Second(true)]
    );
    model.borrow_mut().events.clear();
    model.borrow_mut().open = true;
    draw(cx, true);
    click(cx);
    press(cx, "tab");
    press(cx, "enter");
    press(cx, "shift-tab");
    press(cx, "space");
    assert_eq!(
        model.borrow().events,
        [Event::First(false), Event::Action, Event::First(false)]
    );

    // The two headers came through an opaque slot. Navigation skips the
    // open section's action, while normal Tab above still visits it.
    model.borrow_mut().events.clear();
    press(cx, "down");
    press(cx, "enter");
    press(cx, "home");
    press(cx, "enter");
    assert_eq!(
        model.borrow().events,
        [Event::Second(true), Event::First(false)]
    );

    // A locked section may stay open. Its header is inert, not its contents.
    model.borrow_mut().events.clear();
    model.borrow_mut().disabled = true;
    draw(cx, true);
    cx.update(|w, cx| w.blur(cx));
    click(cx);
    press(cx, "tab");
    press(cx, "enter");
    assert_eq!(model.borrow().events, [Event::Action]);
    model.borrow_mut().open = false;
    draw(cx, false);
}
