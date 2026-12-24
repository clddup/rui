use super::{HITS, Motion};
use gpui::{Modifiers, MouseButton, Rgba, TestAppContext, VisualTestContext, point, px};
use rui::native::{Root, init};
use std::time::Duration;

#[derive(Debug)]
struct Tile {
    x: f32,
    y: f32,
    color: Rgba,
}
fn frame(cx: &mut VisualTestContext, ms: u64) -> Vec<Tile> {
    cx.dispatcher.advance_clock(Duration::from_millis(ms));
    cx.update(|w, cx| {
        w.simulate_next_frame(cx);
        w.draw(cx).clear(cx);
        let scale = w.scale_factor();
        let mut tiles: Vec<_> = w
            .painted_quads()
            .into_iter()
            .filter(|q| {
                q.bounds.size.width.0 == 20. * scale && q.bounds.size.height.0 == 20. * scale
            })
            .map(|q| Tile {
                x: q.bounds.origin.x.0 / scale,
                y: q.bounds.origin.y.0 / scale,
                color: q.background.as_solid().unwrap().into(),
            })
            .collect();
        tiles.sort_by(|a, b| a.y.total_cmp(&b.y));
        tiles
    })
}
fn scene(test: impl FnOnce(&Motion::Props, &mut VisualTestContext)) {
    let mut app = TestAppContext::single();
    app.update(init);
    let p = Motion::Props::default();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(Motion::render, p.clone(), w, cx));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    test(&p, cx);
}

#[test]
fn finished_and_cancelled_motion_stop_requesting_frames() {
    scene(|p, cx| {
        // Do not call frame() here: forcing draw would mask a stuck or
        // perpetually rescheduled animation. Deliver only pending callbacks.
        let tick = |cx: &mut VisualTestContext| {
            cx.dispatcher.advance_clock(Duration::from_millis(20));
            let pending = cx.update(|w, cx| w.simulate_next_frame(cx));
            cx.run_until_parked();
            pending
        };
        let change = |cx: &mut VisualTestContext| {
            cx.update(|w, _| w.refresh());
            cx.run_until_parked();
        };
        let settle = |cx: &mut VisualTestContext| {
            let start = p.frames.get();
            for _ in 0..40 {
                if tick(cx) == 0 {
                    break;
                }
            }
            let end = p.frames.get();
            assert!(end > start, "expected a real animation");
            for _ in 0..50 {
                assert_eq!(tick(cx), 0);
            }
            assert_eq!(p.frames.get(), end);
        };
        p.target.set(120);
        p.show.set(true);
        change(cx);
        settle(cx);
        p.show.set(false);
        p.target.set(0);
        change(cx);
        settle(cx);
        let exits = p.renders.get();
        p.preset.set("animate-pulse");
        change(cx);
        for _ in 0..25 {
            assert!(tick(cx) > 0);
        }
        p.preset.set("animate-none");
        change(cx);
        // There may be one callback already queued by the old preset.
        tick(cx);
        let end = p.frames.get();
        for _ in 0..50 {
            assert_eq!(tick(cx), 0);
        }
        assert_eq!(p.frames.get(), end);
        assert_eq!(p.renders.get(), exits);
    });
}
fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_click(point(px(x), px(y)), Modifiers::none());
    cx.run_until_parked();
}

#[test]
fn keyed_motion_follows_rows_and_moves_hitboxes_not_layout() {
    scene(|p, cx| {
        p.driver.set("ease-[cubic-bezier(0,0,1,1)]");
        frame(cx, 0);
        p.target.set(100);
        assert_eq!(frame(cx, 0)[0].x, 0.);
        let a = frame(cx, 100);
        assert_eq!(
            (a[0].x, a[1].x, a[3].x, a[4].x),
            (50., 160., 50., 25.),
            "{a:?}"
        );
        let slide = a
            .iter()
            .find(|t| t.color.g > 0.99 && t.color.b > 0.99)
            .unwrap();
        assert_eq!(slide.y, 104.);
        assert!((slide.color.a - 0.4).abs() < 0.01);
        click(cx, 5., 10.);
        click(cx, 55., 10.);
        click(cx, 5., 70.);
        click(cx, 55., 70.);
        HITS.with_borrow(|hits| assert_eq!(hits, &[0, 3]));
        p.reverse.set(true);
        p.target.set(0);
        let b = frame(cx, 0);
        assert_eq!((b[0].x, b[1].x, b[1].y), (160., 50., 20.));
        assert_eq!(frame(cx, 50)[1].x, 25.);
        assert_eq!(frame(cx, 50)[1].x, 0.);
        p.driver.set("spring-smooth");
        frame(cx, 0);
        p.target.set(100);
        assert_eq!(frame(cx, 0)[3].x, 0.);
        let midway = frame(cx, 48)[3].x;
        assert!((1.0..99.).contains(&midway));
        p.target.set(0);
        assert_eq!(frame(cx, 0)[3].x, midway);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        p.target.set(-10);
        let end = frame(cx, 0);
        assert_eq!((end[1].x, end[3].x, end[4].x), (-10., -10., -10.));
    });
}

#[test]
fn presence_reverses_then_stops_constructing_and_dispatching() {
    scene(|p, cx| {
        assert_eq!(p.renders.get(), 0);
        p.show.set(true);
        frame(cx, 0);
        assert_eq!(frame(cx, 100).last().unwrap().x, 50.);
        p.show.set(false);
        assert_eq!(frame(cx, 0).last().unwrap().x, 50.);
        assert_eq!(frame(cx, 50).last().unwrap().x, 25.);
        click(cx, 32., 130.);
        p.show.set(true);
        assert_eq!(frame(cx, 0).last().unwrap().x, 25.);
        assert_eq!(frame(cx, 200).last().unwrap().x, 100.);
        click(cx, 107., 130.);
        p.show.set(false);
        frame(cx, 0);
        assert_eq!(frame(cx, 200).len(), 6);
        let count = p.renders.get();
        click(cx, 5., 130.);
        frame(cx, 50);
        assert_eq!(count, p.renders.get());
        HITS.with_borrow(|hits| assert_eq!(hits, &[4]));
        cx.update(|_, cx| cx.set_reduce_motion(true));
        p.show.set(true);
        assert_eq!(frame(cx, 0).last().unwrap().x, 100.);
        p.show.set(false);
        assert_eq!(frame(cx, 0).len(), 6);
    });
}

#[test]
fn presets_restart_on_change_not_redraw_and_finish_at_rest() {
    scene(|p, cx| {
        frame(cx, 300);
        p.preset.set("animate-bounce");
        assert_eq!(frame(cx, 0)[5].y, 98.);
        assert_eq!(frame(cx, 100)[5].y, 90.);
        assert_eq!(frame(cx, 50)[5].y, 94.);
        assert_eq!(frame(cx, 150)[5].y, 90.);
        p.preset.set("animate-pulse");
        assert_eq!(frame(cx, 0)[5].y, 98.);
        assert!((frame(cx, 100)[5].color.a - 0.36).abs() < 0.01);
        p.preset.set("animate-fade-in");
        frame(cx, 0);
        assert!((frame(cx, 50)[5].color.a - 0.2).abs() < 0.01);
        cx.update(|_, cx| cx.set_reduce_motion(true));
        for preset in [
            "animate-pulse",
            "animate-slide-up",
            "animate-bounce",
            "animate-fade-in",
        ] {
            p.preset.set(preset);
            let a = frame(cx, 0);
            assert_eq!(a[5].y, 98.);
            assert!((a[5].color.a - 0.8).abs() < 0.01);
        }
    });
}

#[test]
fn delay_holds_the_initial_position_even_with_a_jump_start() {
    scene(|p, cx| {
        p.steps.set("ease-[steps(4,start)]");
        frame(cx, 0);
        p.target.set(100);
        assert_eq!(frame(cx, 0)[4].x, 0.);
        assert_eq!(frame(cx, 39)[4].x, 0.);
        assert_eq!(frame(cx, 2)[4].x, 25.);
    });
}

#[test]
fn stationary_hover_survives_dynamic_transition_removal_and_restore() {
    scene(|p, cx| {
        cx.simulate_mouse_move(point(px(10.), px(50.)), None, Modifiers::none());
        cx.run_until_parked();
        frame(cx, 0);
        assert_eq!(frame(cx, 200)[2].color.r, 1.);
        p.hover_mode.set("transition-none");
        assert_eq!(frame(cx, 0)[2].color.r, 1.);
        frame(cx, 16);
        p.hover_mode.set("transition-all");
        frame(cx, 0);
        assert_eq!(frame(cx, 200)[2].color.r, 1.);
        cx.simulate_mouse_move(point(px(40.), px(50.)), None, Modifiers::none());
        cx.run_until_parked();
        frame(cx, 0);
        assert_eq!(frame(cx, 200)[2].color.r, 0.);
    });
}

#[test]
fn disabled_hover_tracks_the_pointer_without_scheduling_a_render() {
    scene(|p, cx| {
        p.disabled.set(true);
        frame(cx, 0);
        frame(cx, 500);
        cx.run_until_parked();
        let before = p.frames.get();
        assert!(before > 0);
        for x in [10., 40., 10., 40., 10.] {
            cx.simulate_mouse_move(point(px(x), px(50.)), None, Modifiers::none());
            cx.run_until_parked();
        }
        assert_eq!(p.frames.get(), before);
        p.disabled.set(false);
        frame(cx, 0);
        assert_eq!(frame(cx, 200)[2].color.r, 1.);
    });
}

#[test]
fn hover_interpolates_while_press_and_disabled_are_native() {
    scene(|p, cx| {
        let position = point(px(10.), px(50.));
        cx.simulate_mouse_move(position, None, Modifiers::none());
        cx.run_until_parked();
        frame(cx, 0);
        let c = frame(cx, 100)[2].color;
        assert!(
            (c.r - 0.5).abs() < 0.01 && (c.a - 0.75).abs() < 0.01,
            "{c:?}"
        );
        cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
        let c = frame(cx, 0)[2].color;
        assert_eq!((c.r, c.g), (1., 0.));
        cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
        p.disabled.set(true);
        let c = frame(cx, 0)[2].color;
        assert_eq!((c.r, c.g), (0., 1.));
        click(cx, 10., 50.);
        frame(cx, 250);
        p.disabled.set(false);
        frame(cx, 0);
        let c = frame(cx, 200)[2].color;
        assert_eq!((c.r, c.g, c.a), (1., 1., 0.5));
        HITS.with_borrow(|hits| assert_eq!(hits, &[2]));
    });
}
