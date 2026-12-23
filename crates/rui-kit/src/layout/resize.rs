//! Shared mouse and keyboard contract for split panes and table columns.
use crate::{Theme, theme};
use gpui_base::{HandleEdge, ResizeHandleState, resize_handle};
use rui::native::{
    View,
    gpui::{
        Along, App, Axis, Bounds, EmptyView, Entity, EntityId, Orientation, Pixels, Role, canvas,
        div, prelude::*, rgb,
    },
};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq)]
struct Drag(EntityId, usize);

#[derive(Clone, Copy)]
pub(crate) enum Adjustment {
    Pointer(Pixels),
    Step(f32),
}
impl Adjustment {
    pub fn resolve(self, origin: Pixels, current: f32) -> f32 {
        match self {
            Self::Pointer(position) => (position - origin).into(),
            Self::Step(delta) => current + delta,
        }
    }
}

pub(crate) fn measure<T: 'static>(
    track: Entity<T>,
    record: impl Fn(&mut T, Bounds<Pixels>) -> bool + 'static,
) -> View {
    canvas(
        move |bounds, window, cx| {
            if track.update(cx, |state, _| record(state, bounds)) {
                // A notification during prepaint cannot schedule the correction frame.
                let weak = track.downgrade();
                window.defer(cx, move |_, cx| {
                    let _ = weak.update(cx, |_, cx| cx.notify());
                });
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .size_full()
    .into_any_element()
}

/// Mounted last in a relatively positioned container. A GPUI drag is broadcast
/// to all listeners of its type, including other tables and other columns.
pub(crate) fn handle(
    owner: EntityId,
    index: usize,
    axis: Axis,
    label: String,
    value: f32,
    apply: impl Fn(Adjustment, &mut App) + 'static,
) -> View {
    let drag = Drag(owner, index);
    let colors = Theme::current();
    let apply = Rc::new(apply);
    let start = apply.clone();
    let update = apply.clone();
    resize_handle(("resize", index), axis)
        .inside(HandleEdge::Trailing)
        .with_appearance(Rc::new(move |context, _, _| {
            let color = if context.state() == ResizeHandleState::Idle {
                colors.edge
            } else {
                colors.ring_color
            };
            Some(div().size_full().bg(rgb(color)).into_any_element())
        }))
        .role(Role::Splitter)
        .aria_label(label)
        .aria_value(format!("{value:.0} px"))
        .aria_orientation(if axis == Axis::Horizontal {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        })
        .tab_index(0)
        .focus_visible(theme::ring)
        .on_key_down(move |event, w, cx| {
            let key = &event.keystroke;
            if key.modifiers.modified() {
                return;
            }
            let delta = match (axis, key.key.as_str()) {
                (Axis::Horizontal, "left") | (Axis::Vertical, "up") => -8.,
                (Axis::Horizontal, "right") | (Axis::Vertical, "down") => 8.,
                _ => return,
            };
            w.prevent_default();
            cx.stop_propagation();
            apply(Adjustment::Step(delta), cx);
        })
        .on_click(|_, _, cx| cx.stop_propagation())
        .on_drag(drag, move |_, _, window, cx| {
            start(Adjustment::Pointer(window.mouse_position().along(axis)), cx);
            cx.new(|_| EmptyView)
        })
        .on_drag_move::<Drag>(move |event, _, cx| {
            if *event.drag(cx) == drag {
                update(Adjustment::Pointer(event.event.position.along(axis)), cx);
            }
        })
        .into_any_element()
}
