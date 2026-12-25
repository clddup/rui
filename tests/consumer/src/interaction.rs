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
fn grid_spans_and_absolute_offsets_reach_paint_and_clip_hit_testing() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|_, _| Root::new(GridLayout::render));
    cx.update(|w, cx| {
        w.draw(cx).clear(cx);
        let scale = w.scale_factor();
        let quads = w.painted_quads();
        for (color, bounds) in [
            (0x112233, [0., 0., 210., 40.]),
            (0x445566, [220., 0., 100., 90.]),
            (0xaabbcc, [110., 50., 100., 40.]),
        ] {
            let b = quads
                .iter()
                .find(|q| q.background == gpui::rgb(color).into())
                .unwrap()
                .bounds;
            assert_eq!(
                [b.origin.x.0, b.origin.y.0, b.size.width.0, b.size.height.0],
                bounds.map(|v| v * scale)
            );
        }
    });
    HITS.with_borrow_mut(Vec::clear);
    click(cx, 290., 20.); // outside after the inline offset
    click(cx, 330., 20.); // inside the child, outside the parent's clip
    HITS.with_borrow(|hits| assert!(hits.is_empty()));
    click(cx, 310., 20.);
    HITS.with_borrow(|hits| assert_eq!(hits, &[1]));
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
fn button_states_paint_without_moving_or_reactivating_disabled_controls() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(ButtonStates::render, w, cx));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    let position = |y| point(px(80.), px(y));
    let paint = |cx: &mut VisualTestContext, color: u32, focus: bool| {
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            let scale = w.scale_factor();
            let quads = w.painted_quads();
            for (top, expected) in [(0., color), (40., 0x778899)] {
                let quad = quads
                    .iter()
                    .find(|q| {
                        q.bounds.origin.y.0 == scale * top && q.bounds.size.width.0 == 200. * scale
                    })
                    .unwrap();
                assert_eq!(quad.bounds.size.height.0, 40. * scale);
                assert_eq!(quad.background, gpui::rgb(expected).into());
                if top == 0. && focus {
                    // The renderer may split background and border quads.
                    assert!(
                        quads.iter().any(|q| q.bounds == quad.bounds
                            && q.border_color == gpui::rgb(0x223344).into())
                    );
                }
            }
        });
    };
    cx.simulate_mouse_move(position(120.), None, Modifiers::none());
    paint(cx, 0x112233, false);
    cx.simulate_keystrokes("tab");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("tab").unwrap(),
    });
    paint(cx, 0x112233, true);
    for key in ["enter", "space"] {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
        });
        cx.run_until_parked();
    }
    HITS.with_borrow(|hits| assert_eq!(hits, &[1, 1]));
    for y in [20., 60.] {
        cx.simulate_mouse_move(position(y), None, Modifiers::none());
        paint(cx, if y == 20. { 0x334455 } else { 0x112233 }, false);
        cx.simulate_mouse_down(position(y), gpui::MouseButton::Left, Modifiers::none());
        paint(cx, if y == 20. { 0x556677 } else { 0x112233 }, false);
        cx.simulate_mouse_up(position(y), gpui::MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_move(position(120.), None, Modifiers::none());
        paint(cx, 0x112233, false);
    }
    HITS.with_borrow(|hits| assert_eq!(hits, &[1, 1, 1]));
}

#[test]
fn document_commands_bubble_once_in_the_focused_window_and_respect_modals() {
    use gpui::VisualContext;
    use rui::Command::*;
    let mut app = TestAppContext::single();
    app.update(init);
    let mut window = || {
        let props = Commands::Props::default();
        let log = props.log.clone();
        let (root, cx) =
            app.add_window_view(move |w, cx| Root::mount_with(Commands::render, props, w, cx));
        cx.update(|w, _| w.activate_window());
        cx.run_until_parked();
        cx.simulate_accessibility_activation();
        click(cx, 12., 18.);
        (root, cx.window_handle(), log)
    };
    let (_a, first, left) = window();
    let (_b, second, right) = window();
    let main = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    let press = |app: &mut TestAppContext, handle, key: &str| {
        app.simulate_keystrokes(handle, &format!("{main}-{key}"));
        app.run_until_parked();
    };
    for key in ["s", "shift-s", "o", "n", "alt-s"] {
        press(&mut app, second, key);
    }
    assert_eq!(*right.borrow(), [(2, Save), (1, SaveAs), (1, Open)]);
    assert!(left.borrow().is_empty());
    press(&mut app, first, "s");
    assert_eq!(*left.borrow(), [(2, Save)]);
    let cx = &mut VisualTestContext::from_window(second, &app);
    click(cx, 12., 58.);
    assert!(cx.update(|w, _| w.debug_a11y_tree_json().unwrap().contains("Confirm")));
    press(&mut app, second, "s");
    assert_eq!(right.borrow().len(), 3);
}

#[test]
fn external_drop_paints_only_during_drag_and_dispatches_once() {
    use gpui::{ExternalPaths, FileDropEvent as Drop, rgb};
    use std::path::PathBuf;
    let mut app = TestAppContext::single();
    app.update(init);
    let props = FileDrop::Props::default();
    let log = props.log.clone();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(FileDrop::render, props, w, cx));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let paths = vec![PathBuf::from("中文 拖入.txt"), PathBuf::from("folder")];
    let position = point(px(20.), px(20.));
    let enter = |cx: &mut VisualTestContext, paths: &[PathBuf]| {
        cx.simulate_event(Drop::Entered {
            position,
            paths: ExternalPaths(paths.iter().cloned().collect()),
        });
        cx.simulate_event(Drop::Pending { position });
    };
    let highlighted = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            w.draw(cx).clear(cx);
            w.painted_quads().iter().any(|q| {
                q.background == rgb(0x3478ed).into()
                    && q.bounds.size.width.0 == 200. * w.scale_factor()
            })
        })
    };
    assert!(!highlighted(cx));
    enter(cx, &paths);
    assert!(highlighted(cx));
    cx.simulate_event(Drop::Exited);
    assert!(!highlighted(cx));
    for invalid in [vec![], vec![PathBuf::new()]] {
        enter(cx, &invalid);
        assert!(!highlighted(cx));
        cx.simulate_event(Drop::Submit { position });
    }
    assert!(log.borrow().is_empty());
    enter(cx, &paths);
    cx.simulate_event(Drop::Submit { position });
    assert_eq!(*log.borrow(), [(2, paths.clone())]);
    assert!(!highlighted(cx));
    let outer = point(px(20.), px(150.));
    enter(cx, &paths);
    cx.simulate_event(Drop::Pending { position: outer });
    cx.simulate_event(Drop::Submit { position: outer });
    assert_eq!(log.borrow()[1], (1, paths.clone()));
    click(cx, 20., 80.);
    assert!(cx.update(|w, _| w.debug_a11y_tree_json().unwrap().contains("Confirm")));
    enter(cx, &paths);
    assert!(!highlighted(cx));
    cx.simulate_event(Drop::Submit { position });
    assert_eq!(log.borrow().len(), 2);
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
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(Requests::render, w, cx));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    // Inspect the last published label without forcing a redraw: an explicit
    // draw here would mask a missed notification after task completion.
    let status = |cx: &mut VisualTestContext, expected: &str| {
        let json = cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
        let tree: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(
            tree["nodes"].as_object().unwrap().values().any(|node| {
                node["aria"]["role"] == "Button" && node["aria"]["label"] == expected
            }),
            "expected {expected}: {tree}"
        );
    };
    let complete = |cx: &mut VisualTestContext, value| {
        let sender = PENDING.with_borrow_mut(|pending| pending.pop().unwrap());
        let _ = sender.send(value);
        cx.run_until_parked();
    };
    status(cx, "Load");
    click(cx, 10., 60.);
    status(cx, "Loading");
    click(cx, 10., 60.);
    complete(cx, 2);
    status(cx, "Loaded 2");
    complete(cx, 1);
    status(cx, "Loaded 2");
    click(cx, 10., 60.);
    click(cx, 10., 100.);
    complete(cx, 3);
    status(cx, "Cancelled");
    click(cx, 10., 60.);
    click(cx, 10., 20.);
    click(cx, 10., 20.);
    complete(cx, 4);
    status(cx, "Load");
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
#[test]
fn imported_text_contract_preserves_inference_order_and_owned_buffers() {
    thread_local! {
        static BUFFER: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
        static VISITS: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    fn temporary() -> String {
        let text = "x".repeat(65536);
        assert_eq!(BUFFER.replace(text.as_ptr() as usize), 0);
        text
    }
    fn inspect(index: usize, title: &str, subtitle: &str, subscribed: bool) {
        VISITS.with_borrow_mut(|log| log.push(index));
        assert_eq!(subscribed, index == 1);
        match index {
            1 => assert_eq!((title, subtitle), ("查询", "查询")),
            2 => {
                assert_eq!(title.as_ptr() as usize, BUFFER.replace(0));
                assert_eq!((title.len(), subtitle), (65536, "查询"));
            }
            3 => assert_eq!((title, subtitle), ("", "查询")),
            4 => assert_eq!((title, subtitle), ("old", "literal")),
            5 => assert_eq!((title, subtitle), ("查询", "fallback")),
            _ => unreachable!(),
        }
    }
    let mut app = gpui::TestAppContext::single();
    app.update(rui::native::init);
    let props = crate::TextTransfers::Props {
        inspect,
        temporary,
        on_pick: None,
    };
    let (_, cx) = app.add_window_view(|w, cx| {
        rui::native::Root::mount_with(crate::TextTransfers::render, props, w, cx)
    });
    cx.run_until_parked();
    let visits = VISITS.take();
    assert!(!visits.is_empty());
    assert!(visits.chunks(5).all(|v| v == [1, 2, 3, 4, 5]));
}
