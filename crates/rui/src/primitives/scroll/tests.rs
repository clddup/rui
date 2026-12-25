use super::*;
use crate::native::{Root, init};
use gpui::{ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};
use std::cell::Cell;

#[derive(Default, Clone)]
struct Nested {
    show: Rc<Cell<bool>>,
    inner: ScrollRef,
    outer: ScrollRef,
}

fn scene(scope: &mut Scope<'_>, data: Nested) -> View {
    let mut rows = Children::default();
    for _ in 0..5 {
        rows.push(div().w_full().h(px(32.)).flex_shrink_0().into_any_element());
    }
    let inner = scope.child(
        1,
        render,
        Props::builder()
            .max_height(Some(64.))
            .children(rows)
            .handle(data.inner)
            .finish_props(),
    );
    let mut content = Children::default();
    if data.show.get() {
        content.push(
            div()
                .h(px(64.))
                .flex_shrink_0()
                .child(inner)
                .into_any_element(),
        );
    }
    content.push(div().h(px(300.)).flex_shrink_0().into_any_element());
    scope.child(
        2,
        render,
        Props::builder()
            .max_height(Some(120.))
            .children(content)
            .handle(data.outer)
            .finish_props(),
    )
}

#[test]
fn nested_scroll_hands_off_only_at_the_edge_and_releases_discarded_slots() {
    let mut app = TestAppContext::single();
    app.update(init);
    let props = Nested::default();
    props.show.set(true);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(scene, props.clone(), w, cx));
    let draw = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    };
    let scroll = |cx: &mut VisualTestContext, amount: f32| {
        cx.simulate_event(ScrollEvent {
            position: point(px(10.), px(10.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-amount))),
            ..Default::default()
        });
        draw(cx);
        (
            props.inner.visible().unwrap().offset,
            props.outer.visible().unwrap().offset,
        )
    };
    draw(cx);
    assert_eq!(scroll(cx, 16.), (16., 0.));
    assert_eq!(scroll(cx, 200.), (96., 0.));
    assert_eq!(scroll(cx, 16.), (96., 16.));
    assert_eq!(scroll(cx, -200.), (0., 16.));
    assert_eq!(scroll(cx, -16.), (0., 0.));
    assert_eq!(scroll(cx, 16.), (16., 0.));
    props.show.set(false);
    draw(cx);
    assert!(props.inner.visible().is_none());
    assert!(props.outer.visible().is_some());
    props.show.set(true);
    draw(cx);
    assert_eq!(props.inner.visible().unwrap().offset, 0.);
}
