use super::Instrument;
use gpui::{MouseButton, TestAppContext, VisualTestContext, point, px, rgb, size};
use rui::{
    Callback,
    native::{Root, init},
    primitives::*,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

fn draw(cx: &mut VisualTestContext) {
    cx.update(|w, cx| {
        w.refresh();
        w.draw(cx).clear(cx);
    });
    cx.run_until_parked();
}

#[test]
fn region_reports_distinct_geometry_and_replaces_resources_after_paint() {
    struct Guard(u32, Rc<RefCell<Vec<i64>>>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.1.borrow_mut().push(-i64::from(self.0));
        }
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let life = Rc::new(RefCell::new(vec![]));
    let log = life.clone();
    let layouts = Rc::new(RefCell::new(Vec::new()));
    let dimensions = layouts.clone();
    let events = Rc::new(RefCell::new(Vec::new()));
    let keys = events.clone();
    let drags = Rc::new(RefCell::new(Vec::new()));
    let points = drags.clone();
    let props = Instrument::Props {
        show: Rc::new(Cell::new(true)),
        measuring: Rc::new(Cell::new(true)),
        key: Rc::new(Cell::new(1)),
        on_event: Callback::new(move |k| keys.borrow_mut().push(k)),
        on_layout: Callback::new(move |l| dimensions.borrow_mut().push(l)),
        on_drag: Callback::new(move |p| points.borrow_mut().push(p)),
        mount: Rc::new(move |id| {
            log.borrow_mut().push(i64::from(id));
            Box::new(Guard(id, log.clone()))
        }),
    };
    let (_, cx) =
        app.add_window_view(|w, cx| Root::mount_with(Instrument::render, props.clone(), w, cx));
    cx.simulate_resize(size(px(320.), px(200.)));
    cx.update(|w, _| w.activate_window());
    draw(cx);
    let n = layouts.borrow().len();
    assert!(n > 0);
    assert_eq!(layouts.borrow().last().unwrap().width, 160.);
    draw(cx);
    assert_eq!(layouts.borrow().len(), n);
    props.measuring.set(false);
    draw(cx);
    props.measuring.set(true);
    draw(cx);
    assert_eq!(layouts.borrow().len(), n + 1);
    assert_eq!(*life.borrow(), [1]);
    cx.update(|w, _| {
        assert!(
            w.painted_quads()
                .iter()
                .any(|q| q.background == rgb(0xabc123).into())
        )
    });
    cx.simulate_keystrokes("tab right up");
    draw(cx);
    assert_eq!(*events.borrow(), ["right"]);
    let pos = |x| point(px(x), px(16.));
    cx.simulate_mouse_down(pos(12.), MouseButton::Left, Default::default());
    for x in [42., 64., 88.] {
        cx.simulate_mouse_move(pos(x), Some(MouseButton::Left), Default::default());
        draw(cx);
    }
    cx.simulate_mouse_up(pos(88.), MouseButton::Left, Default::default());
    draw(cx);
    assert_eq!(drags.borrow().last().unwrap().x, 88.);
    cx.simulate_click(pos(180.), Default::default());
    draw(cx);
    assert_eq!(*events.borrow(), ["right", "next"]);
    props.key.set(2);
    cx.simulate_scale_factor_change(1.5);
    draw(cx);
    assert_eq!(layouts.borrow().last().unwrap().scale, 1.5);
    assert_eq!(*life.borrow(), [1, -1, 2]);
    props.show.set(false);
    draw(cx);
    assert_eq!(*life.borrow(), [1, -1, 2, -2]);
}

#[test]
fn parts_follow_the_row_key_and_replacing_the_template_resets_its_mounts() {
    use crate::PartList;
    use gpui::IntoElement;
    use rui::{
        Part,
        native::{Scope, View},
    };

    // Inspect the actual mount IDs, not just the labels painted on screen.
    type Log = Rc<RefCell<Vec<(&'static str, gpui::EntityId)>>>;
    fn first(scope: &mut Scope<'_>, (key, log): (&'static str, Log)) -> View {
        let id = scope.native_state(0, |_, _| ()).entity_id();
        log.borrow_mut().push((key, id));
        gpui::div().into_any_element()
    }
    fn second(scope: &mut Scope<'_>, props: (&'static str, Log)) -> View {
        first(scope, props)
    }
    let log = Log::default();
    let data = {
        let log = log.clone();
        move |key| (key, log.clone())
    };
    let props = PartList::Props {
        keys: Rc::new(Cell::new(&["a", "b"])),
        row: Rc::new(RefCell::new(Part::new(first, data.clone()))),
    };
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) =
        app.add_window_view(|w, cx| Root::mount_with(PartList::render, props.clone(), w, cx));
    let sample = |cx: &mut VisualTestContext| {
        log.borrow_mut().clear();
        draw(cx);
        let rows = log.borrow();
        let n = rows.len();
        (rows[n - 2], rows[n - 1])
    };
    let (a, b) = sample(cx);
    assert_ne!(a.1, b.1);
    props.keys.set(&["b", "a"]);
    props.row.replace(Part::new(first, data.clone()));
    assert_eq!(sample(cx), (b, a));
    props.row.replace(Part::new(second, data));
    let (new_b, new_a) = sample(cx);
    assert_ne!(new_b.1, b.1);
    assert_ne!(new_a.1, a.1);
    let render: fn(&mut Scope<'_>, (&'static str, Log)) -> View = first;
    let make = |name| {
        Part::named(name, render, {
            let log = log.clone();
            move |key| (key, log.clone())
        })
    };
    props.row.replace(make("compact"));
    let compact = sample(cx);
    props.row.replace(make("compact"));
    assert_eq!(sample(cx), compact);
    props.row.replace(make("full"));
    assert_ne!(sample(cx), compact);
}

#[test]
fn selection_requests_are_keyed_and_never_mutate_the_source() {
    let items = [
        Choice::new("a", "One"),
        Choice::new("b", "Two").disabled(true),
        Choice::new("c", "One"),
    ];
    let empty = Selection::Multiple(Default::default());
    let a = empty.toggle(&items, "a").unwrap();
    assert!(!empty.contains("a"));
    let both = a.toggle(&items, "c").unwrap();
    assert!(both.contains("a") && both.contains("c"));
    assert_eq!(both.toggle(&items, "c"), Some(a.clone()));
    assert_eq!(both.toggle(&items, "b"), None);
    assert_eq!(both.toggle(&items, "missing"), None);
    assert_eq!(next_enabled(&items, 0, true), Some(2));
    assert_eq!(next_enabled(&items, 0, false), Some(2));
    assert_eq!(next_enabled(&[], 0, false), None);
    assert_eq!(empty.range(&items, "c", "a", false), Some(both.clone()));
    assert_eq!(empty.range(&items, "a", "b", false), None);
    assert_eq!(a.range(&items, "c", "c", true), Some(both.clone()));
    assert_eq!(
        empty.range(&[items[0].clone(), items[0].clone()], "a", "a", false),
        None
    );
    let single = Selection::Single(Some("a".to_string()));
    assert_eq!(single.toggle(&items, "a"), None);
    assert_eq!(
        single.toggle(&items, "c"),
        Some(Selection::Single(Some("c".to_string())))
    );
}

#[test]
fn template_editor_handle_focus_and_inspection_do_not_retain_disabled_targets() {
    use crate::EditorProbe;
    let mut app = TestAppContext::single();
    app.update(init);
    let enabled = Rc::new(Cell::new(true));
    let bound = Rc::new(Cell::new(true));
    let result = Rc::new(RefCell::new(Vec::new()));
    let log = result.clone();
    let props = EditorProbe::Props {
        on_input: Callback::new(|_| {}),
        on_read: Callback::new(move |status| log.borrow_mut().push(status)),
        enabled: enabled.clone(),
        bound: bound.clone(),
    };
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(EditorProbe::render, props, w, cx));
    cx.update(|w, _| w.activate_window());
    draw(cx);
    let click = |cx: &mut VisualTestContext, y| {
        cx.simulate_click(point(px(10.), px(y)), Default::default());
        draw(cx);
    };
    click(cx, 16.);
    let editor = cx.update(|w, cx| w.focused(cx).unwrap());
    click(cx, 48.);
    assert_eq!(
        *result.borrow(),
        [Some(EditorStatus {
            focused: false,
            composing: false,
            editable: true,
            selection: (0, 0),
            reversed: false
        })]
    );
    bound.set(false);
    draw(cx);
    click(cx, 16.);
    cx.update(|w, _| assert!(!editor.is_focused(w)));
    click(cx, 48.);
    assert_eq!(result.borrow().as_slice().last(), Some(&None));
    bound.set(true);
    draw(cx);
    click(cx, 16.);
    cx.update(|w, _| assert!(editor.is_focused(w)));
    enabled.set(false);
    draw(cx);
    click(cx, 16.);
    cx.update(|w, _| assert!(!editor.is_focused(w)));
    click(cx, 48.);
    assert_eq!(result.borrow().len(), 3);
    assert_eq!(result.borrow().as_slice().last(), Some(&None));
}

#[test]
fn authoring_routing_capture_scroll_and_release_are_mount_bound() {
    use crate::Interactions;
    let mut app = TestAppContext::single();
    app.update(init);
    fn log<T: 'static>() -> (Callback<T>, Rc<RefCell<Vec<T>>>) {
        let events = Rc::new(RefCell::new(vec![]));
        let out = events.clone();
        (Callback::new(move |v| out.borrow_mut().push(v)), events)
    }
    let (on_capture, gestures) = log();
    let (on_pointer, pointer) = log();
    let (on_focus, focus) = log();
    let (on_key, keys) = log();
    let props = Interactions::Props {
        show: Rc::new(Cell::new(true)),
        reverse: Rc::new(Cell::new(false)),
        scroll: ScrollRef::default(),
        on_capture,
        on_pointer,
        on_focus,
        on_key,
    };
    let (_, cx) =
        app.add_window_view(|w, cx| Root::mount_with(Interactions::render, props.clone(), w, cx));
    cx.simulate_resize(size(px(320.), px(220.)));
    cx.update(|w, _| w.activate_window());
    draw(cx);
    let pos = |x, y| point(px(x), px(y));
    let drag = |cx: &mut VisualTestContext| {
        cx.simulate_mouse_down(pos(10., 10.), MouseButton::Left, Default::default());
        cx.simulate_mouse_move(pos(12., 10.), Some(MouseButton::Left), Default::default());
        assert!(gestures.borrow().is_empty());
        cx.simulate_mouse_move(pos(125., 15.), Some(MouseButton::Left), Default::default());
        draw(cx);
    };
    drag(cx);
    cx.simulate_mouse_up(pos(125., 15.), MouseButton::Left, Default::default());
    draw(cx);
    let phases = || {
        gestures
            .borrow()
            .iter()
            .map(|g| g.phase)
            .collect::<Vec<_>>()
    };
    assert_eq!(phases(), [Phase::Start, Phase::Move, Phase::End]);
    assert_eq!(gestures.borrow()[1].dx, 115.);
    cx.simulate_keystrokes("right shift-right");
    draw(cx);
    assert_eq!(keys.borrow().len(), 1);
    assert!(keys.borrow()[0].modifiers.shift);
    for change_scale in [false, true] {
        gestures.borrow_mut().clear();
        drag(cx);
        if change_scale {
            cx.simulate_scale_factor_change(1.5);
        } else {
            cx.simulate_keystrokes("escape");
        }
        draw(cx);
        cx.simulate_mouse_up(pos(125., 15.), MouseButton::Left, Default::default());
        draw(cx);
        assert_eq!(phases(), [Phase::Start, Phase::Move, Phase::Cancel]);
    }
    cx.simulate_event(gpui::MouseDownEvent {
        position: pos(10., 44.),
        button: MouseButton::Right,
        click_count: 2,
        ..Default::default()
    });
    cx.simulate_mouse_up(pos(10., 44.), MouseButton::Right, Default::default());
    draw(cx);
    assert!(
        pointer
            .borrow()
            .iter()
            .any(|e| e.phase == PointerPhase::Down
                && e.clicks == 2
                && e.button == Some(PointerButton::Secondary)
                && e.y == 12.)
    );
    gestures.borrow_mut().clear();
    cx.simulate_mouse_down(pos(10., 172.), MouseButton::Left, Default::default());
    draw(cx);
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(pos(10., 172.), MouseButton::Left, Default::default());
    draw(cx);
    assert_eq!(phases(), [Phase::Start, Phase::Cancel]);
    assert_eq!(props.scroll.visible().unwrap().indices, 0..2);
    cx.simulate_click(pos(10., 78.), Default::default());
    draw(cx);
    assert!(focus.borrow().contains(&true));
    let visible = props.scroll.visible().unwrap().indices;
    assert!(visible.contains(&15), "{visible:?}");
    props.reverse.set(true);
    draw(cx);
    assert!(
        props
            .scroll
            .visible()
            .unwrap()
            .indices
            .contains(&(19 - visible.start))
    );
    gestures.borrow_mut().clear();
    drag(cx);
    props.show.set(false);
    draw(cx);
    assert!(props.scroll.visible().is_none());
    assert_eq!(phases().last(), Some(&Phase::Cancel));
}

#[test]
fn focus_request_and_horizontal_clip_follow_scale_and_disable() {
    use super::ScrollProbe;
    let mut app = TestAppContext::single();
    app.update(init);
    let focus = Rc::new(RefCell::new(Vec::new()));
    let layouts = Rc::new(RefCell::new(Vec::new()));
    let changes = focus.clone();
    let measured = layouts.clone();
    let props = ScrollProbe::Props {
        disabled: Rc::new(Cell::new(false)),
        on_measure: Callback::new(move |v| measured.borrow_mut().push(v)),
        on_focus: Callback::new(move |v| changes.borrow_mut().push(v)),
        handle: ScrollRef::default(),
    };
    let (_, cx) =
        app.add_window_view(|w, cx| Root::mount_with(ScrollProbe::render, props.clone(), w, cx));
    cx.simulate_resize(size(px(320.), px(220.)));
    cx.update(|w, _| w.activate_window());
    for scale in [1., 1.25, 1.5, 2.] {
        cx.simulate_scale_factor_change(scale);
        draw(cx);
        let count = layouts.borrow().len();
        draw(cx);
        assert_eq!(count, layouts.borrow().len());
        let geometry = *layouts.borrow().last().unwrap();
        assert_eq!(geometry.scale, scale);
        assert_eq!(geometry.width, 80.);
        assert_eq!(geometry.visible, [80., 64., 40., 24.]);
    }
    let jump = point(px(10.), px(10.));
    cx.simulate_click(jump, Default::default());
    draw(cx);
    assert_eq!(*focus.borrow(), [true]);
    cx.simulate_keystrokes("enter");
    cx.simulate_event(gpui::KeyUpEvent {
        keystroke: gpui::Keystroke::parse("enter").unwrap(),
    });
    draw(cx);
    assert_eq!(props.handle.visible().unwrap().offset, 40.);
    assert_eq!(
        layouts.borrow().last().unwrap().visible,
        [40., 64., 80., 24.]
    );
    props.disabled.set(true);
    draw(cx);
    focus.borrow_mut().clear();
    cx.simulate_click(jump, Default::default());
    draw(cx);
    assert!(!focus.borrow().contains(&true));
}

#[test]
fn discarded_layer_cannot_focus_and_rejected_tab_does_not_escape() {
    use gpui::{div, prelude::*};
    let mut app = TestAppContext::single();
    app.update(init);
    let show = Rc::new(Cell::new(false));
    let requests = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |s, (show, log): (Rc<Cell<bool>>, Rc<RefCell<Vec<bool>>>)| {
                let layer = s.child(
                    0,
                    Layer::render,
                    Layer::Props::builder()
                        .label("pick".into())
                        .trigger(Default::default())
                        .children(Default::default())
                        .open(true)
                        .on_open_change(Callback::new(move |open| log.borrow_mut().push(open)))
                        .finish_props(),
                );
                div()
                    .size_full()
                    .when(show.get(), |n| n.child(layer))
                    .child(div().id("other").tab_index(0))
                    .into_any_element()
            },
            (show.clone(), requests.clone()),
            w,
            cx,
        )
    });
    cx.update(|w, _| w.activate_window());
    draw(cx);
    let focused = |cx: &mut VisualTestContext| cx.update(|w, cx| w.focused(cx));
    assert!(focused(cx).is_none());
    show.set(true);
    draw(cx);
    let popup = focused(cx).unwrap();
    for k in ["tab", "shift-tab"] {
        cx.simulate_keystrokes(k);
        draw(cx);
        assert_eq!(focused(cx), Some(popup.clone()));
    }
    assert_eq!(*requests.borrow(), [false, false]);
}

#[test]
fn discarded_region_cancels_capture_and_routing_preserves_focus() {
    use gpui::{div, prelude::*};
    let mut app = TestAppContext::single();
    app.update(init);
    let mode = Rc::new(Cell::new(1));
    let phases = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |s, (mode, log): (Rc<Cell<u8>>, Rc<RefCell<Vec<Phase>>>)| {
                let props =
                    Region::Props::builder()
                        .children(Default::default())
                        .keys(&["right"])
                        .on_key(Callback::new(|_| {}))
                        .on_pointer(Callback::new(|_| {}))
                        .pointer_routing(Routing {
                            prevent_default: true,
                            stop: true,
                        })
                        .on_gesture((mode.get() != 2).then(|| {
                            Callback::new(move |g: Gesture| log.borrow_mut().push(g.phase))
                        }))
                        .finish_props();
                let region = s.child(0, Region::render, props);
                div()
                    .size_full()
                    .when(mode.get() != 0, |n| n.child(region))
                    .into_any_element()
            },
            (mode.clone(), phases.clone()),
            w,
            cx,
        )
    });
    cx.update(|w, _| w.activate_window());
    draw(cx);
    let p = point(px(8.), px(8.));
    cx.simulate_mouse_down(p, MouseButton::Left, Default::default());
    draw(cx);
    assert_eq!(*phases.borrow(), [Phase::Start]);
    assert!(cx.update(|w, cx| w.focused(cx).is_none()));
    cx.simulate_keystrokes("escape");
    cx.simulate_mouse_up(p, MouseButton::Left, Default::default());
    draw(cx);
    assert_eq!(*phases.borrow(), [Phase::Start, Phase::Cancel]);
    phases.borrow_mut().clear();
    cx.simulate_mouse_down(p, MouseButton::Left, Default::default());
    draw(cx);
    mode.set(0);
    draw(cx);
    assert_eq!(*phases.borrow(), [Phase::Start, Phase::Cancel]);
    cx.simulate_mouse_up(p, MouseButton::Left, Default::default());
    mode.set(2);
    draw(cx);
    cx.simulate_click(p, Default::default());
    draw(cx);
    assert!(cx.update(|w, cx| w.focused(cx).is_none()));
}

#[test]
fn nested_layers_dismiss_only_the_innermost_owner() {
    let mut app = TestAppContext::single();
    app.update(init);
    let requests = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |s, requests: Rc<RefCell<Vec<usize>>>| {
                let mut children = rui::Children::default();
                let props = |index: usize, children| {
                    let log = requests.clone();
                    Layer::Props::builder()
                        .label(index.to_string())
                        .trigger(Default::default())
                        .children(children)
                        .open(true)
                        .on_open_change(Callback::new(move |_| log.borrow_mut().push(index)))
                        .finish_props()
                };
                children.push(s.child(1, Layer::render, props(1, Default::default())));
                s.child(0, Layer::render, props(0, children))
            },
            requests.clone(),
            w,
            cx,
        )
    });
    cx.update(|w, _| w.activate_window());
    draw(cx);
    for k in ["escape", "tab"] {
        cx.simulate_keystrokes(k);
        draw(cx);
    }
    assert_eq!(*requests.borrow(), [1, 1]);
}

#[test]
fn accepted_layer_tab_uses_direction_even_after_unrelated_redraws() {
    use gpui::{div, prelude::*};
    #[derive(Clone)]
    struct Model {
        open: Rc<Cell<bool>>,
        ends: [gpui::FocusHandle; 2],
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let data = app.update(|cx| Model {
        open: Rc::new(Cell::new(true)),
        ends: [
            cx.focus_handle().tab_stop(true),
            cx.focus_handle().tab_stop(true),
        ],
    });
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |s, p: Model| {
                div()
                    .size_full()
                    .child(div().id("prev").track_focus(&p.ends[0]))
                    .child(
                        s.child(
                            0,
                            Layer::render,
                            Layer::Props::builder()
                                .label("pick".into())
                                .trigger(Default::default())
                                .children(Default::default())
                                .open(p.open.get())
                                .on_open_change(Callback::new(|_| {}))
                                .finish_props(),
                        ),
                    )
                    .child(div().id("next").track_focus(&p.ends[1]))
                    .into_any_element()
            },
            data.clone(),
            w,
            cx,
        )
    });
    cx.update(|w, _| w.activate_window());
    for (k, index) in [("tab", 1), ("shift-tab", 0)] {
        data.open.set(true);
        draw(cx);
        cx.simulate_keystrokes(k);
        draw(cx);
        draw(cx);
        data.open.set(false);
        draw(cx);
        assert_eq!(
            cx.update(|w, cx| w.focused(cx)),
            Some(data.ends[index].clone()),
            "{k}"
        );
    }
}
