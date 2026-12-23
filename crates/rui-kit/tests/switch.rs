use gpui::{IntoElement, ParentElement, Styled, TestAppContext, VisualTestContext, div, rgb};
use rui::{
    Callback,
    native::{Root, Scope, View, init},
};
use rui_kit::{Switch, Theme};
use std::{cell::Cell, rc::Rc, time::Duration};

#[derive(Clone, Default)]
struct Model {
    checked: Rc<Cell<bool>>,
    disabled: Rc<Cell<bool>>,
}

fn pair(scope: &mut Scope<'_>, model: Model) -> View {
    let control = |checked, disabled| {
        Switch::Props::builder()
            .checked(checked)
            .disabled(disabled)
            .label("Sync".into())
            .on_change(Callback::new(|_| {
                panic!("animation must not emit a change")
            }))
            .finish_props()
    };
    div()
        .flex()
        .flex_col()
        .child(scope.child(
            0,
            Switch::render,
            control(model.checked.get(), model.disabled.get()),
        ))
        .child(scope.child(1, Switch::render, control(true, false)))
        .into_any_element()
}

// Sample painted geometry, not the spring helper. Same-label siblings must not
// share position, velocity, or an animation channel.
fn frame(cx: &mut VisualTestContext, ms: u64) -> f32 {
    cx.dispatcher.advance_clock(Duration::from_millis(ms));
    cx.update(|w, cx| {
        w.simulate_next_frame(cx);
        w.draw(cx).clear(cx);
        let scale = w.scale_factor();
        let mut thumbs = w
            .painted_quads()
            .into_iter()
            .filter(|q| {
                q.background == rgb(Theme::light().switch_thumb).into()
                    && q.bounds.size.width.0 == 16. * scale
                    && q.bounds.size.height.0 == 16. * scale
            })
            .map(|q| q.bounds.origin)
            .collect::<Vec<_>>();
        thumbs.sort_by(|a, b| a.y.0.total_cmp(&b.y.0));
        // A rounded fill can be split into several clipped quads.
        thumbs.dedup();
        assert_eq!(thumbs.len(), 2, "{thumbs:?}");
        assert_eq!(thumbs[1].x.0 / scale, 18.);
        thumbs[0].x.0 / scale
    })
}

#[test]
fn controlled_switch_retargets_in_flight_and_settles_without_motion_when_required() {
    let mut app = TestAppContext::single();
    app.update(init);
    let model = Model::default();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(pair, model.clone(), w, cx));
    assert_eq!(frame(cx, 0), 2.);
    model.checked.set(true);
    assert_eq!(frame(cx, 0), 2.);
    let halfway = frame(cx, 64);
    assert!((8.0..=11.0).contains(&halfway), "64ms: {halfway}");
    model.checked.set(false);
    assert_eq!(frame(cx, 0), halfway);
    let returning = frame(cx, 80);
    assert!(returning > 2. && returning < halfway);
    model.checked.set(true);
    assert_eq!(frame(cx, 0), returning);
    assert_eq!(frame(cx, 512), 18.);
    model.checked.set(false);
    assert_eq!(frame(cx, 0), 18.);
    assert!(frame(cx, 64) > 2.);
    model.disabled.set(true);
    assert_eq!(frame(cx, 0), 2.);
    model.disabled.set(false);
    assert_eq!(frame(cx, 64), 2.);
    cx.update(|_, cx| cx.set_reduce_motion(true));
    model.checked.set(true);
    assert_eq!(frame(cx, 0), 18.);
}
