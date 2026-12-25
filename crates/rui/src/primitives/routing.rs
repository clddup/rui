//! Optional bubbling listeners. A handler's routing policy is decided before
//! dispatch, not by a deferred state method after the platform event has left.
use super::region::Layout;
use crate::Callback;
use gpui::{App, Div, Stateful, Window, canvas, prelude::*};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub platform: bool,
    pub function: bool,
}
impl From<gpui::Modifiers> for Modifiers {
    fn from(m: gpui::Modifiers) -> Self {
        Self {
            shift: m.shift,
            control: m.control,
            alt: m.alt,
            platform: m.platform,
            function: m.function,
        }
    }
}
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Routing {
    pub stop: bool,
    pub prevent_default: bool,
}
impl Routing {
    pub(super) fn apply(self, w: &mut Window, cx: &mut App) {
        if self.stop {
            cx.stop_propagation()
        }
        if self.prevent_default {
            w.prevent_default()
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Secondary,
    Middle,
    Navigation,
}
impl From<gpui::MouseButton> for Button {
    fn from(b: gpui::MouseButton) -> Self {
        match b {
            gpui::MouseButton::Left => Self::Primary,
            gpui::MouseButton::Right => Self::Secondary,
            gpui::MouseButton::Middle => Self::Middle,
            gpui::MouseButton::Navigate(_) => Self::Navigation,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerPhase {
    Enter,
    Leave,
    Down,
    Move,
    Up,
}
#[derive(Clone, Copy, Debug)]
pub struct PointerEvent {
    pub phase: PointerPhase,
    pub bounds: Layout,
    pub x: f32,
    pub y: f32,
    pub button: Option<Button>,
    pub clicks: usize,
    pub modifiers: Modifiers,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyEvent {
    pub key: String,
    pub modifiers: Modifiers,
    pub repeat: bool,
}

pub(super) fn attach(
    node: Stateful<Div>,
    cb: Callback<PointerEvent>,
    route: Routing,
    with_gesture: bool,
) -> Stateful<Div> {
    let last = Rc::new(Cell::new(None));
    let rect = last.clone();
    let report = move |phase,
                       position: gpui::Point<gpui::Pixels>,
                       button: Option<gpui::MouseButton>,
                       clicks,
                       modifiers: gpui::Modifiers,
                       w: &mut Window,
                       cx: &mut App| {
        let Some(bounds): Option<Layout> = last.get() else {
            return;
        };
        if bounds.scale != w.scale_factor() {
            return;
        }
        if !matches!(phase, PointerPhase::Enter | PointerPhase::Leave) {
            // The gesture listener for this same primary down runs next and
            // stops bubbling itself. Do not suppress it with our own stop.
            let mut policy = route;
            if with_gesture
                && phase == PointerPhase::Down
                && button == Some(gpui::MouseButton::Left)
            {
                policy.stop = false;
            }
            policy.apply(w, cx);
        }
        cb.emit(
            PointerEvent {
                phase,
                bounds,
                x: f32::from(position.x) - bounds.x,
                y: f32::from(position.y) - bounds.y,
                button: button.map(Into::into),
                clicks,
                modifiers: modifiers.into(),
            },
            cx,
        );
    };
    let down = report.clone();
    let up = report.clone();
    let hover = report.clone();
    let mut node = node
        .child(
            canvas(
                |_, _, _| (),
                move |b, _, w, _| rect.set(Some(Layout::measure(b, w))),
            )
            .absolute()
            .inset_0()
            .size_full(),
        )
        .on_hover(move |over, w, cx| {
            hover(
                if *over {
                    PointerPhase::Enter
                } else {
                    PointerPhase::Leave
                },
                w.mouse_position(),
                None,
                0,
                w.modifiers(),
                w,
                cx,
            )
        })
        .on_any_mouse_down(move |e, w, cx| {
            down(
                PointerPhase::Down,
                e.position,
                Some(e.button),
                e.click_count,
                e.modifiers,
                w,
                cx,
            )
        });
    node.interactivity().on_any_mouse_up(move |e, w, cx| {
        up(
            PointerPhase::Up,
            e.position,
            Some(e.button),
            e.click_count,
            e.modifiers,
            w,
            cx,
        )
    });
    node.on_mouse_move(move |e, w, cx| {
        report(
            PointerPhase::Move,
            e.position,
            e.pressed_button,
            0,
            e.modifiers,
            w,
            cx,
        )
    })
}
