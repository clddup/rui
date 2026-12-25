//! Focus references are window-bound and weak. A group is rebuilt in render
//! order each pass, but each member's handle belongs to the keyed mount.
use super::surface::Props;
use crate::{Callback, Task, native::Scope};
use gpui::{AnyWindowHandle, App, Div, FocusHandle, Stateful, WeakFocusHandle, Window, prelude::*};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

type Binding = (AnyWindowHandle, WeakFocusHandle);

#[derive(Default, Clone)]
pub struct Focus(Rc<RefCell<Weak<Binding>>>);

impl Focus {
    pub fn request<S: 'static>(&self) -> Task<S> {
        let binding = self.0.borrow().clone();
        Task::defer_for_window(move |origin, cx| {
            if let Some(binding) = binding.upgrade()
                && origin == Some(binding.0)
            {
                let _ = binding.0.update(cx, |_, w, cx| {
                    if let Some(f) = binding.1.upgrade()
                        && super::modal::can_focus(&f, w, cx)
                    {
                        f.focus(w, cx);
                    }
                });
            }
        })
    }
}

#[derive(Clone, Copy)]
pub enum Axis {
    Horizontal,
    Vertical,
    Both,
}

#[derive(Clone)]
pub struct FocusGroup {
    axis: Axis,
    activate: bool,
    entries: Rc<RefCell<Vec<(FocusHandle, Callback)>>>,
}
impl FocusGroup {
    /// Construct a new group in the parent render, never store it in State.
    pub fn new(axis: Axis, activate_on_move: bool) -> Self {
        Self {
            axis,
            activate: activate_on_move,
            entries: Default::default(),
        }
    }
    fn navigate(&self, index: usize, key: &str, w: &mut Window, cx: &mut App) {
        let list = self.entries.borrow();
        let n = list.len();
        if index >= n {
            return;
        }
        // Explicit groups include slots the receiver may have discarded. Scan
        // at most once, in display order, skipping missing or trapped targets.
        let available = |&i: &usize| super::modal::can_focus(&list[i].0, w, cx);
        let mut others = (index + 1..n).chain(0..index);
        let next = match key {
            "home" => (0..n).find(available),
            "end" => (0..n).rfind(available),
            "left" | "right" if matches!(self.axis, Axis::Vertical) => return,
            "up" | "down" if matches!(self.axis, Axis::Horizontal) => return,
            "left" | "up" => others.rfind(available),
            "right" | "down" => others.find(available),
            _ => return,
        };
        w.prevent_default();
        cx.stop_propagation();
        if let Some(next) = next.filter(|&i| i != index) {
            let (focus, action) = list[next].clone();
            drop(list);
            focus.focus(w, cx);
            if self.activate {
                action.emit((), cx)
            }
        }
    }
}
struct Mount {
    focus: FocusHandle,
    binding: Option<(Focus, Rc<Binding>)>,
    change: Option<Callback<bool>>,
    _watch: Option<[gpui::Subscription; 2]>,
}

pub(super) fn attach(scope: &mut Scope<'_>, node: Stateful<Div>, p: &Props) -> Stateful<Div> {
    if p.disabled {
        return node;
    }
    if !p.navigation_item && p.group.is_none() && p.focus.is_none() && p.on_focus_change.is_none() {
        return node.when(p.on_click.is_some() && p.tab_stop, |n| n.tab_index(0));
    }
    let window = scope.with_context(|w, _| w.window_handle());
    // Toggling an observer must not replace an explicitly addressable focus target.
    let observe = p.focus.is_some() || p.on_focus_change.is_some();
    let (_, focus) = scope.native_slot(
        if observe { 2 } else { 1 },
        |w, cx| {
            let focus = cx.focus_handle();
            let watch = observe.then(|| {
                [
                    cx.on_focus(&focus, w, |s: &mut Mount, _, cx| {
                        if let Some(cb) = &s.change {
                            cb.emit(true, cx)
                        }
                    }),
                    cx.on_blur(&focus, w, |s: &mut Mount, _, cx| {
                        if let Some(cb) = &s.change {
                            cb.emit(false, cx)
                        }
                    }),
                ]
            });
            Mount {
                focus,
                binding: None,
                change: None,
                _watch: watch,
            }
        },
        |mount| {
            mount.change = p.on_focus_change.clone();
            if let Some(handle) = &p.focus {
                if !mount
                    .binding
                    .as_ref()
                    .is_some_and(|(old, _)| Rc::ptr_eq(&old.0, &handle.0))
                {
                    let binding = Rc::new((window, mount.focus.downgrade()));
                    *handle.0.borrow_mut() = Rc::downgrade(&binding);
                    mount.binding = Some((handle.clone(), binding));
                }
            } else {
                mount.binding = None
            }
            mount.focus.clone()
        },
    );
    let mut node = node.track_focus(&focus.clone().tab_index(0).tab_stop(p.tab_stop));
    if p.navigation_item
        && let Some(cb) = p.on_click.clone()
    {
        let member = Rc::new(RefCell::new(None));
        let destination = member.clone();
        let handle = focus.clone();
        node = node
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, _, _| {
                        if let Some(group) = crate::context::<SlotGroup>() {
                            let mut entries = group.0.entries.borrow_mut();
                            let index = entries.len();
                            entries.push((handle, cb));
                            *member.borrow_mut() = Some((group.0.clone(), index));
                        }
                    },
                )
                .absolute()
                .size_0(),
            )
            .on_key_down(move |e, w, cx| {
                if focus.is_focused(w)
                    && !e.keystroke.modifiers.modified()
                    && !e.prefer_character_input
                    && let Some((group, index)) = destination.borrow().as_ref()
                {
                    group.navigate(*index, &e.keystroke.key, w, cx);
                }
            });
        return node;
    }
    if let Some(group) = p.group.clone()
        && let Some(cb) = p.on_click.clone()
    {
        let index = group.entries.borrow().len();
        group.entries.borrow_mut().push((focus.clone(), cb));
        node = node.on_key_down(move |e, w, cx| {
            if focus.is_focused(w) && !e.keystroke.modifiers.modified() && !e.prefer_character_input
            {
                group.navigate(index, &e.keystroke.key, w, cx);
            }
        });
    }
    node
}

// Slots are already built when their receiver runs. Collect the actual painted
// members, in order, rather than binding them to a global or template parent.
struct SlotGroup(FocusGroup);
struct Navigation(Axis, gpui::AnyElement);

pub(super) fn navigation(axis: Axis, child: gpui::AnyElement) -> gpui::AnyElement {
    Navigation(axis, child).into_any_element()
}

impl gpui::Element for Navigation {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<gpui::ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, ()) {
        (self.1.request_layout(w, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: gpui::Bounds<gpui::Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        self.1.prepaint(w, cx);
    }
    fn paint(
        &mut self,
        _: Option<&gpui::GlobalElementId>,
        _: Option<&gpui::InspectorElementId>,
        _: gpui::Bounds<gpui::Pixels>,
        _: &mut (),
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        crate::provide(SlotGroup(FocusGroup::new(self.0, false)), || {
            self.1.paint(w, cx)
        });
    }
}

#[test]
fn focus_group_skips_discarded_slots_in_both_directions_and_at_the_edges() {
    use crate::{
        native::{Root, View, init},
        primitives::Surface,
    };
    use gpui::{TestAppContext, div};

    fn view(scope: &mut Scope<'_>, events: Rc<RefCell<Vec<usize>>>) -> View {
        let group = FocusGroup::new(Axis::Horizontal, true);
        let mut row = div().flex();
        for i in 0..5 {
            let out = events.clone();
            let item = scope.child(
                i,
                Surface::render,
                Surface::Props::builder()
                    .group(group.clone())
                    .tab_stop(i == 1)
                    .class("size-[28px]".into())
                    .on_click(Callback::new(move |()| out.borrow_mut().push(i)))
                    .finish_props(),
            );
            // As in a slot receiver, construction does not imply insertion.
            if i == 1 || i == 3 {
                row = row.child(item);
            }
        }
        row.into_any_element()
    }
    let mut app = TestAppContext::single();
    app.update(init);
    let events = Rc::new(RefCell::new(Vec::new()));
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(view, events.clone(), w, cx));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    cx.simulate_keystrokes("tab right right left left end home home down");
    cx.run_until_parked();
    assert_eq!(*events.borrow(), [3, 1, 3, 1, 3, 1]);
}
