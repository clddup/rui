//! Window-local left pointer capture. Only the node receiving the down can
//! start a session. Keep the original logical coordinate space until release.
use super::region::Layout;
use crate::Callback;
use gpui::{
    App, Div, MouseButton, MouseMoveEvent, MouseUpEvent, Pixels, Point, Stateful, Subscription,
    canvas, prelude::*,
};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Start,
    Move,
    End,
    Cancel,
}
#[derive(Clone, Copy, Debug)]
pub struct Gesture {
    pub phase: Phase,
    pub bounds: Layout,
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
}
#[derive(Clone, Copy)]
struct Press {
    origin: Point<Pixels>,
    bounds: Layout,
    threshold: f32,
    started: bool,
}
struct Capture {
    press: Option<Press>,
    escape: Option<Subscription>,
    callback: Callback<Gesture>,
    _watch: [Subscription; 4],
}
impl Capture {
    fn cancel(&mut self, cx: &mut App) {
        self.escape = None;
        if let Some(p) = self.press.take()
            && p.started
        {
            self.callback.emit(p.at(Phase::Cancel, p.origin), cx);
        }
    }
    fn advance(&mut self, pos: Point<Pixels>, scale: f32, end: bool, cx: &mut App) {
        let Some(mut p) = self.press else { return };
        if p.bounds.scale != scale {
            self.cancel(cx);
            return;
        }
        let event = p.at(if end { Phase::End } else { Phase::Move }, pos);
        if end {
            self.escape = None;
            self.press = None
        }
        if !p.started {
            if event.dx.hypot(event.dy) < p.threshold {
                return;
            }
            p.started = true;
            if !end {
                self.press = Some(p);
            }
            self.callback.emit(p.at(Phase::Start, p.origin), cx);
        }
        self.callback.emit(event, cx);
    }
}
impl Press {
    fn at(&self, phase: Phase, pos: Point<Pixels>) -> Gesture {
        Gesture {
            phase,
            bounds: self.bounds,
            x: f32::from(pos.x) - self.bounds.x,
            y: f32::from(pos.y) - self.bounds.y,
            dx: f32::from(pos.x) - f32::from(self.origin.x),
            dy: f32::from(pos.y) - f32::from(self.origin.y),
        }
    }
}
pub(super) fn attach(
    w: &mut gpui::Window,
    cx: &mut App,
    id: gpui::SharedString,
    node: Stateful<Div>,
    callback: Callback<Gesture>,
    threshold: f32,
) -> Stateful<Div> {
    let initial = callback.clone();
    let state = w.use_keyed_state(id, cx, |w, cx| Capture {
        press: None,
        escape: None,
        callback: initial,
        _watch: [
            cx.on_release(|s: &mut Capture, cx| s.cancel(cx)),
            cx.observe_window_activation(w, |s: &mut Capture, w, cx| {
                if !w.is_window_active() {
                    s.cancel(cx)
                }
            }),
            cx.observe_window_visibility(w, |s, v, _, cx| {
                if !v.is_visible() {
                    s.cancel(cx)
                }
            }),
            cx.observe_window_bounds(w, |s, w, cx| {
                if s.press.is_some_and(|p| p.bounds.scale != w.scale_factor()) {
                    s.cancel(cx)
                }
            }),
        ],
    });
    state.update(cx, |s, _| s.callback = callback);
    let layout = Rc::new(Cell::new(None));
    let bounds = layout.clone();
    let weak = state.downgrade();
    let tracker = canvas(
        |_, _, _| (),
        move |rect, _, w, _| {
            bounds.set(Some(Layout::measure(rect, w)));
            let movement = weak.clone();
            w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                if !phase.capture() {
                    return;
                }
                let _ = movement.update(cx, |s, cx| {
                    if s.press.is_none() {
                        return;
                    }
                    if e.pressed_button != Some(MouseButton::Left) || cx.has_active_drag() {
                        s.cancel(cx);
                    } else {
                        s.advance(e.position, w.scale_factor(), false, cx);
                    }
                });
            });
            w.on_mouse_event(move |e: &MouseUpEvent, phase, w, cx| {
                if phase.capture() && e.button == MouseButton::Left {
                    let _ = weak.update(cx, |s, cx| {
                        s.advance(e.position, w.scale_factor(), true, cx)
                    });
                }
            });
        },
    )
    .absolute()
    .inset_0()
    .size_full();
    node.child(tracker)
        .on_mouse_down(MouseButton::Left, move |e, w, cx| {
            let Some(bounds) = layout.get() else { return };
            if w.scale_factor() != bounds.scale {
                return;
            }
            cx.stop_propagation();
            state.update(cx, |s, cx| {
                s.cancel(cx);
                let p = Press {
                    origin: e.position,
                    bounds,
                    threshold: threshold.max(0.),
                    started: threshold <= 0.,
                };
                // Pointer capture need not own keyboard focus. Intercept only
                // for this window and only during the active press.
                let target = w.window_handle();
                let weak = cx.weak_entity();
                s.escape = Some(cx.intercept_keystrokes(move |event, w, cx| {
                    if w.window_handle() == target
                        && event.keystroke.key == "escape"
                        && !event.keystroke.is_ime_in_progress()
                    {
                        let _ = weak.update(cx, |s, cx| {
                            if s.press.is_some() {
                                s.cancel(cx);
                                w.prevent_default();
                                cx.stop_propagation();
                            }
                        });
                    }
                }));
                s.press = Some(p);
                if p.started {
                    s.callback.emit(p.at(Phase::Start, p.origin), cx);
                }
            });
        })
}
