use super::*;
use gpui::{TestAppContext, point, size};
use rui::native::{Root, init};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Default)]
struct Fixture {
    hit: Rc<Cell<Option<&'static str>>>,
    actions: usize,
    full_height: bool,
}

fn caption(scope: &mut Scope, model: Fixture) -> View {
    let mut leading = Children::default();
    leading.push(div().w(px(80.)).h_full().flex_none().into_any_element());
    let mut children = Children::default();
    let hit = model.hit.clone();
    children.push(
        div()
            .id("editor")
            .debug_selector(|| "editor".into())
            .w(px(240.))
            .flex_none()
            .map(|editor| {
                if model.full_height {
                    editor.h_full()
                } else {
                    editor.h(px(30.))
                }
            })
            .on_click(move |_, _, _| hit.set(Some("editor")))
            .into_any_element(),
    );
    let mut actions = Children::default();
    for index in 0..model.actions {
        let hit = model.hit.clone();
        actions.push(
            div()
                .id(("pin", index))
                .debug_selector(move || format!("action-{index}"))
                .w(px(44.))
                .flex_none()
                .h_full()
                .on_click(move |_, _, _| hit.set(Some("action")))
                .into_any_element(),
        );
    }
    render(
        scope,
        Props {
            leading,
            children,
            actions,
        },
    )
}

#[test]
#[cfg(debug_assertions)]
fn controls_stay_on_the_right_when_space_runs_out() {
    let mut app = TestAppContext::single();
    app.update(init);
    for actions in [1, 0, 6] {
        let fixture = Fixture {
            actions,
            ..Default::default()
        };
        let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(caption, fixture, w, cx));
        for (scale, width) in [1., 1.25, 1.5, 2.].into_iter().flat_map(|scale| {
            [
                800., 604., 560., 480., 422., 420., 400., 360., 320., 181., 138., 137., 92., 46.,
                32., 1200.,
            ]
            .map(|width| (scale, width))
        }) {
            cx.simulate_scale_factor_change(scale);
            cx.simulate_resize(size(px(width), px(128.)));
            cx.run_until_parked();
            // At 125% the logical 46-pixel buttons span 57.5 device
            // pixels. Verify adjoining hit regions after pixel snapping.
            let mut right = px(width);
            let tolerance = px(1.01 / scale);
            for name in [
                "caption-control-2",
                "caption-control-1",
                "caption-control-0",
            ] {
                let bounds = cx.debug_bounds(name).unwrap();
                if right <= px(0.) {
                    assert!(bounds.right() <= tolerance);
                    continue;
                }
                assert!(
                    (bounds.right() - right).abs() <= tolerance,
                    "{name} at width={width} actions={actions} scale={scale}: {bounds:?}"
                );
                assert!(
                    (bounds.size.width - px(46.)).abs() <= tolerance,
                    "{name} at width={width} actions={actions} scale={scale}: {bounds:?}"
                );
                assert_eq!(bounds.top(), px(0.));
                assert_eq!(bounds.bottom(), px(32.));
                right = bounds.left();
            }
            let required = 138. + actions as f32 * 44.;
            if width >= 240. + required {
                let editor = cx.debug_bounds("editor").unwrap();
                assert!((editor.center().y - px(24.)).abs() <= tolerance);
                if width >= 240. + 2. * required {
                    assert!((editor.center().x - px(width / 2.)).abs() <= tolerance);
                    continue;
                }
                let edge = editor.right();
                let start = cx.debug_bounds("action-0").map_or(right, |b| b.left());
                assert!(
                    (edge - start).abs() <= tolerance,
                    "edge={edge:?} start={start:?} right={right:?} width={width} actions={actions} scale={scale}"
                );
            }
        }
    }
}

#[test]
fn action_hit_area_ends_before_the_native_controls() {
    let mut app = TestAppContext::single();
    app.update(init);
    let fixture = Fixture {
        actions: 1,
        full_height: true,
        ..Default::default()
    };
    let hit = fixture.hit.clone();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(caption, fixture, w, cx));
    for (scale, width) in [1., 1.25, 1.5, 2.].into_iter().flat_map(|scale| {
        [800., 480., 320., 182., 160., 138., 92., 46., 800.].map(|width| (scale, width))
    }) {
        cx.simulate_scale_factor_change(scale);
        cx.simulate_resize(size(px(width), px(128.)));
        cx.run_until_parked();
        let mut click = |x, y, expected| {
            cx.simulate_click(point(px(x), px(y)), Default::default());
            cx.run_until_parked();
            assert_eq!(
                hit.take(),
                expected,
                "scale={scale} width={width}, ({x}, {y})"
            );
        };
        if width > 182. {
            let x = if width >= 604. {
                width / 2.
            } else {
                width - 184.
            };
            click(x, 4., Some("editor"));
            click(x, 44., Some("editor"));
        }
        if width > 138. {
            click(width - 140., 16., Some("action"));
            click(width - 140., 40., None);
        }
        for offset in [136., 115., 69., 23.] {
            if width > offset {
                click(width - offset, 16., None);
                click(width - offset, 40., None);
            }
        }
    }
}
