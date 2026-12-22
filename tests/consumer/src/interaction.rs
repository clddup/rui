use super::*;
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px};
use rui::native::{Root, init};

fn click(cx: &mut VisualTestContext, x: f32, y: f32) {
    cx.simulate_click(point(px(x), px(y)), Modifiers::none());
    cx.run_until_parked();
}

#[test]
fn native_control_receives_styles_and_dispatches_payloads_with_captures() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|_, _| Root::new(Extensions::render));
    for y in [20., 60.] {
        click(cx, 120., y); // outside width after the final override
        click(cx, 80., y); // inside only if the registered transform ran
    }
    STEPS.with_borrow(|steps| assert_eq!(steps, &[("a".into(), 1), ("b".into(), -1)]));
    click(cx, 95., 100.); // library step-frame ends at 90px, application ends at 150px
    click(cx, 80., 100.);
    click(cx, 80., 20.);
    click(cx, 80., 60.);
    click(cx, 80., 100.);
    STEPS.with_borrow(|steps| {
        assert_eq!(
            &steps[2..],
            &[
                ("c".into(), 2),
                ("a".into(), 2),
                ("b".into(), -2),
                ("c".into(), 4)
            ]
        )
    });
    click(cx, 15., 130.);
    cx.simulate_keystrokes("a b");
    click(cx, 15., 170.);
    cx.simulate_keystrokes("c");
    EDITS.with_borrow(|edits| {
        assert_eq!(edits, &[(1, "a".into()), (1, "ab".into()), (0, "c".into())])
    });
}

#[test]
fn static_dynamic_and_inline_borders_reach_the_renderer() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|_, _| Root::new(Borders::render));
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        let scale = window.scale_factor();
        let quads = window.painted_quads();
        // Rounded borders retain their width metadata. GPUI flattens plain
        // borders to four solid strips whose own border widths are zero.
        let mut cleared = quads
            .iter()
            .filter(|q| q.bounds.size.width.0 == 70. * scale);
        assert_eq!(
            cleared.next().unwrap().background,
            gpui::rgb(0x654321).into()
        );
        assert!(
            cleared.next().is_none(),
            "border-0 must remove all border strips"
        );
        for (size, width) in [(40., 1.), (50., 2.), (60., 3.), (70., 0.)] {
            let quad = quads
                .iter()
                .find(|q| q.bounds.size.width.0 == size * scale)
                .unwrap_or_else(|| panic!("missing {size}px square"));
            if width > 0. {
                assert_eq!(quad.border_color, gpui::rgb(0x385afe).into());
            }
            let edges = quad.border_widths;
            for edge in [edges.left, edges.top, edges.right, edges.bottom] {
                assert_eq!(edge.0, width * scale);
            }
        }
    });
}

#[test]
fn button_layout_is_owned_by_the_caller() {
    let mut app = TestAppContext::single();
    let (_, cx) = app.add_window_view(|_, _| Root::new(Position::render));
    click(cx, 5., 5.);
    click(cx, 100., 20.);
    click(cx, 5., 45.);
    click(cx, 100., 60.);
    click(cx, 100., 100.);
    HITS.with_borrow(|hits| assert_eq!(hits, &[1, 2]));
}

#[test]
fn keyed_reorder_removal_and_reinsertion() {
    let mut app = TestAppContext::single();
    app.update(init);
    let props = List::Props { ids: vec![0, 1] };
    let (_, cx) =
        app.add_window_view(|window, cx| Root::mount_with(List::render, props, window, cx));
    let frames = || FRAMES.with_borrow(|v| *v);
    let lifetime = || (MOUNTS.get(), DROPS.get());
    assert_eq!(lifetime(), (2, 0));
    assert_eq!(frames(), [(2, 2), (2, 2)]);
    click(cx, 20., 140.); // row 0
    click(cx, 20., 20.); // reverse
    assert_eq!(frames(), [(2, 3), (2, 2)]);
    click(cx, 20., 180.); // row 0 moved down
    assert_eq!(frames(), [(2, 4), (2, 2)]);
    assert_eq!(lifetime(), (2, 0));
    click(cx, 120., 180.); // captured key removes 0, not 1
    assert_eq!(frames()[1], (1, 2)); // fresh props, old state
    assert_eq!(lifetime(), (2, 1));
    click(cx, 20., 140.);
    click(cx, 20., 60.); // 0 mounts fresh, 1 retains its local state
    assert_eq!(frames(), [(2, 2), (2, 3)]);
    assert_eq!(lifetime(), (3, 1));
    click(cx, 20., 100.); // duplicate keys must not mount a partial list
    click(cx, 20., 140.);
    assert_eq!(frames(), [(2, 2), (2, 3)]);
    assert_eq!(lifetime(), (3, 3));
    click(cx, 20., 60.);
    assert_eq!(frames(), [(2, 2), (2, 2)]);
    assert_eq!(lifetime(), (5, 3));
}

#[test]
fn registered_tag_forwards_typed_edit_and_submit_events() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|_, _| Root::new(Editing::render));
    let snapshot = || EDIT.with_borrow(|v| v.clone());
    click(cx, 10., 10.);
    cx.simulate_keystrokes("a b c");
    assert_eq!(snapshot(), ("abc".to_owned(), 3, String::new()));
    cx.simulate_keystrokes("backspace enter");
    assert_eq!(snapshot(), (String::new(), 4, "ab".to_owned()));
    cx.simulate_keystrokes("z");
    assert_eq!(snapshot(), ("z".to_owned(), 5, "ab".to_owned()));
}

#[test]
fn focus_and_caret_follow_row_identity() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|_, _| Root::new(Focus::render));
    click(cx, 8., 10.);
    cx.simulate_keystrokes("a b left enter");
    cx.run_until_parked();
    cx.simulate_keystrokes("c");
    ROWS.with_borrow(|rows| assert_eq!(rows, &["acb", ""]));
    click(cx, 8., 10.);
    cx.simulate_keystrokes("d");
    ROWS.with_borrow(|rows| assert_eq!(rows, &["acb", "d"]));
}

#[test]
fn late_results_cannot_update_replaced_cancelled_or_unmounted_instances() {
    let mut app = TestAppContext::single();
    let (_, cx) = app.add_window_view(|_, _| Root::new(Requests::render));
    let complete = |cx: &mut VisualTestContext, value| {
        let sender = PENDING.with_borrow_mut(|pending| pending.pop().unwrap());
        let _ = sender.send(value);
        cx.run_until_parked();
    };
    click(cx, 10., 60.);
    click(cx, 10., 60.);
    complete(cx, 2);
    complete(cx, 1);
    assert_eq!(RESULT.get(), 2);
    click(cx, 10., 60.);
    click(cx, 10., 100.);
    complete(cx, 3);
    assert_eq!(RESULT.get(), 2);
    click(cx, 10., 60.);
    click(cx, 10., 20.);
    click(cx, 10., 20.);
    complete(cx, 4);
    assert_eq!(RESULT.get(), 0);
    APPLIED.with_borrow(|results| assert_eq!(results, &[2]));
}

#[test]
fn keyboard_activation_keeps_traversal_when_an_action_disables_itself() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|window, cx| Root::mount(Keyboard::render, window, cx));
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let press = |cx: &mut VisualTestContext, key: &'static str| {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
        });
    };
    press(cx, "tab");
    press(cx, "enter");
    press(cx, "tab");
    press(cx, "space");
    HITS.with_borrow(|hits| assert_eq!(hits, &[1, 2]));
    press(cx, "space");
    click(cx, 10., 60.); // disabled target must not activate the parent
    press(cx, "tab");
    press(cx, "enter");
    press(cx, "shift-tab");
    press(cx, "space");
    HITS.with_borrow(|hits| assert_eq!(hits, &[1, 2, 3, 1]));
}

#[test]
fn scroll_offset_changes_hit_target_and_survives_rerender() {
    let mut app = TestAppContext::single();
    let (_, cx) = app.add_window_view(|_, _| Root::new(Scrolling::render));
    click(cx, 20., 20.);
    cx.simulate_event(gpui::ScrollEvent {
        position: point(px(20.), px(20.)),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-40.))),
        ..Default::default()
    });
    click(cx, 20., 20.);
    click(cx, 20., 20.);
    HITS.with_borrow(|hits| assert_eq!(hits, &[0, 1, 1]));
}

#[test]
fn absent_library_callback_and_full_capture_tuple() {
    let mut app = TestAppContext::single();
    let (_, cx) = app.add_window_view(|_, _| Root::new(Actions::render));
    click(cx, 5., 10.);
    HITS.with_borrow(|hits| assert!(hits.is_empty()));
    click(cx, 5., 50.);
    HITS.with_borrow(|hits| assert_eq!(hits, &[36]));
}

#[test]
fn template_library_sends_typed_changes_and_parent_can_unmount_sender() {
    let mut app = TestAppContext::single();
    let (_, cx) = app.add_window_view(|_, _| Root::new(LibraryEvents::render));
    click(cx, 5., 10.);
    click(cx, 5., 50.);
    click(cx, 5., 10.); // parent's change handler unmounts first counter
    click(cx, 5., 10.); // second counter now occupies the first row
    HITS.with_borrow(|hits| assert_eq!(hits, &[11, 21, 12, 22]));
}
