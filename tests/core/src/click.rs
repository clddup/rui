use crate::{ClickRows, ClickTarget, cache};
use gpui::{Modifiers, MouseButton, TestAppContext, div, point, prelude::*, px};
use rui::{
    Callback, Store,
    native::{Root, Scope, View, callback},
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

#[derive(Default)]
struct Rows {
    ids: Cell<&'static [u8]>,
    renders: Cell<usize>,
    stop: Cell<bool>,
    hits: RefCell<Vec<usize>>,
}

fn rows(scope: &mut Scope, model: Rc<Rows>) -> View {
    let revision = model.renders.get() + 1;
    model.renders.set(revision);
    let parent = model.clone();
    scope.child(
        0,
        ClickRows::render,
        ClickRows::Props {
            ids: model.ids.get(),
            parent: Callback::new(move |()| parent.hits.borrow_mut().push(0)),
            child: callback(move |(), cx| {
                model.hits.borrow_mut().push(revision);
                if model.stop.get() {
                    cx.stop_propagation();
                }
            }),
        },
    )
}

#[test]
fn plain_click_respects_hit_testing_and_propagation_without_redrawing() {
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let model = Rc::new(Rows::default());
    model.ids.set(&[1, 2]);
    let (_root, cx) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
    cx.run_until_parked();
    let initial = model.renders.get();
    let inside = point(px(10.), px(10.));
    let outside = point(px(10.), px(80.));
    let mods = Modifiers::none();
    cx.simulate_mouse_down(inside, MouseButton::Right, mods);
    cx.simulate_mouse_up(inside, MouseButton::Right, mods);
    cx.simulate_mouse_down(inside, MouseButton::Left, mods);
    assert!(model.hits.take().is_empty());
    cx.simulate_mouse_move(outside, MouseButton::Left, mods);
    cx.simulate_mouse_up(outside, MouseButton::Left, mods);
    cx.simulate_mouse_up(inside, MouseButton::Left, mods);
    assert!(model.hits.take().is_empty());
    model.stop.set(true);
    cx.simulate_click(inside, mods);
    cx.simulate_mouse_up(inside, MouseButton::Left, mods);
    assert_eq!(model.hits.take(), [initial]);
    model.stop.set(false);
    cx.simulate_click(inside, mods);
    assert_eq!(model.hits.take(), [initial, 0]);
    cx.run_until_parked();
    assert_eq!(model.renders.get(), initial);
}

#[test]
fn press_follows_the_mounted_key_and_uses_the_current_callback() {
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let model = Rc::new(Rows::default());
    model.ids.set(&[1, 2]);
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(rows, model.clone(), w, cx));
    cx.run_until_parked();
    let pos = point(px(10.), px(10.));
    let mods = Modifiers::none();
    let first = model.renders.get();
    cx.simulate_mouse_down(pos, MouseButton::Left, mods);
    cx.update(|_, cx| cx.notify(root.entity_id()));
    cx.run_until_parked();
    cx.simulate_mouse_up(pos, MouseButton::Left, mods);
    assert_eq!(model.hits.take(), [first + 1, 0]);
    cx.simulate_mouse_down(pos, MouseButton::Left, mods);
    model.ids.set(&[2, 1]);
    cx.update(|_, cx| cx.notify(root.entity_id()));
    cx.run_until_parked();
    cx.simulate_mouse_up(pos, MouseButton::Left, mods);
    assert_eq!(model.hits.take(), [0]); // same parent, different child
    cx.simulate_mouse_down(pos, MouseButton::Left, mods);
    for ids in [&[][..], &[2, 1]] {
        model.ids.set(ids);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
    }
    cx.simulate_mouse_up(pos, MouseButton::Left, mods);
    assert_eq!(model.hits.take(), [0]); // remount must not inherit the press
}

#[test]
fn switching_to_or_from_native_interactivity_cancels_the_press() {
    use rui::elements::container;
    fn host(scope: &mut Scope, (native, clicks): (Rc<Cell<bool>>, Rc<Cell<usize>>)) -> View {
        let mut style = rui::Styles::default().dynamic("size-full", &[]);
        if native.get() {
            style = style.native(|div| div.cursor_pointer());
        }
        container(
            scope,
            container::Props {
                style,
                children: Default::default(),
                on_click: Some(Callback::new(move |()| clicks.update(|n| n + 1))),
                commands: None,
                on_command: None,
                on_drop_files: None,
                drag_over_color: None,
            },
        )
    }
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let native = Rc::new(Cell::new(false));
    let clicks = Rc::new(Cell::new(0));
    let (root, cx) = app
        .add_window_view(|w, cx| Root::mount_with(host, (native.clone(), clicks.clone()), w, cx));
    cx.run_until_parked();
    let pos = point(px(10.), px(10.));
    let mods = Modifiers::none();
    for next in [true, false] {
        cx.simulate_mouse_down(pos, MouseButton::Left, mods);
        native.set(next);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        cx.simulate_mouse_up(pos, MouseButton::Left, mods);
        assert_eq!(clicks.get(), 0);
        cx.simulate_click(pos, mods);
        assert_eq!(clicks.take(), 1);
    }
}

fn store_host(scope: &mut Scope, (input, store): (Rc<cache::Input>, Store<u32>)) -> View {
    let value = store.select(|v| *v);
    input.value.set(value);
    div()
        .size_full()
        .flex()
        .flex_col()
        .child(scope.child(
            1,
            ClickTarget::render,
            ClickTarget::Props {
                on_click: Callback::new(move |()| store.set(value + 1)),
            },
        ))
        .child(cache::render(scope, input))
        .into_any_element()
}

#[test]
fn template_click_rebuilds_only_the_changed_retained_row() {
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let input = Rc::new(cache::Input {
        count: 4,
        depth: 3,
        ..Default::default()
    });
    let (_root, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(store_host, (input.clone(), Store::new(0)), w, cx)
    });
    cx.run_until_parked();
    for expected in 1..=4 {
        let roots = input.roots.get();
        cache::take_builds();
        cx.simulate_click(point(px(10.), px(10.)), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(input.roots.get(), roots + 1);
        let built = cache::take_builds();
        assert_eq!((built.count, built.value), (1, expected));
    }
}
