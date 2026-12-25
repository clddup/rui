//! Measured, optionally interactive region. Geometry is in logical pixels.
use crate::{
    Callback, Children,
    native::{Scope, View},
};
use gpui::{Bounds, EmptyView, EntityId, Pixels, Role, canvas, div, prelude::*};
use std::any::Any;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub scale: f32,
    /// Intersection with the window content mask, in window logical pixels.
    pub visible: [f32; 4],
}

impl Layout {
    pub(super) fn measure(bounds: Bounds<Pixels>, window: &gpui::Window) -> Self {
        let clip = bounds.intersect(&window.content_mask().bounds);
        let scale = window.scale_factor();
        Self {
            x: bounds.origin.x.into(),
            y: bounds.origin.y.into(),
            width: bounds.size.width.into(),
            height: bounds.size.height.into(),
            scale,
            visible: [
                clip.origin.x.into(),
                clip.origin.y.into(),
                f32::from(clip.size.width).max(0.),
                f32::from(clip.size.height).max(0.),
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DragPoint {
    pub x: f32,
    pub y: f32,
    pub bounds: Layout,
}

/// Install a resource after first paint. Return an owned guard; Drop cleans
/// up on unmount or when the key changes. Use a new key to replace captures.
pub struct MountEffect {
    key: String,
    start: Box<dyn FnOnce() -> Box<dyn Any>>,
}
impl MountEffect {
    pub fn new<G: 'static>(key: impl Into<String>, start: impl FnOnce() -> G + 'static) -> Self {
        Self {
            key: key.into(),
            start: Box::new(move || Box::new(start())),
        }
    }
}

#[derive(Default)]
struct Mounted {
    layout: Option<Layout>,
    guard: Option<(String, Box<dyn Any>)>,
}

#[derive(Clone, Copy)]
struct Drag(EntityId, f32);

#[derive(Clone, Copy, Debug)]
pub enum Adjustment {
    Increment,
    Decrement,
    Set(f64),
}

pub use crate::native::builder_props as Props;
#[derive(typed_builder::TypedBuilder)]
#[builder(build_method(name = finish_props))]
pub struct Props {
    pub children: Children,
    #[builder(default, setter(into))]
    pub on_pointer: Option<Callback<super::PointerEvent>>,
    #[builder(default)]
    pub pointer_routing: super::Routing,
    #[builder(default, setter(into))]
    pub on_keystroke: Option<Callback<super::KeyEvent>>,
    #[builder(default)]
    pub modifiers: super::Modifiers,
    #[builder(default = true)]
    pub repeat: bool,
    #[builder(default, setter(into))]
    pub on_gesture: Option<Callback<super::Gesture>>,
    #[builder(default)]
    pub threshold: f32,
    #[builder(default)]
    pub disabled: bool,
    #[builder(default)]
    pub semantics: super::Semantics,
    #[builder(default, setter(into))]
    pub on_adjust: Option<Callback<Adjustment>>,
    #[builder(default)]
    pub label: String,
    #[builder(default, setter(into))]
    pub ring_color: Option<u32>,
    #[builder(default, setter(into))]
    pub effect: Option<MountEffect>,
    #[builder(default, setter(into))]
    pub on_layout: Option<Callback<Layout>>,
    #[builder(default, setter(into))]
    pub on_drag: Option<Callback<DragPoint>>,
    #[builder(default, setter(into))]
    pub on_key: Option<Callback<String>>,
    /// Only named unmodified keys when this region itself holds focus.
    #[builder(default)]
    pub keys: &'static [&'static str],
}

pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
    let mut node = div()
        .relative()
        .size_full()
        .id(scope.click_id(0))
        .children(p.children);
    use gpui::{AccessibleAction, accesskit::ActionData};
    use gpui_base::A11yDisabledExt as _;
    node = p.semantics.apply(node);
    if !p.label.is_empty() {
        node = node
            .when(matches!(p.semantics, super::Semantics::None), |n| {
                n.role(Role::Group)
            })
            .aria_label(p.label);
    }
    let gesture = p.on_gesture.is_some();
    if p.disabled {
        node = node
            .cursor_not_allowed()
            .capture_any_mouse_down(|_, w, cx| {
                w.prevent_default();
                cx.stop_propagation()
            });
    } else {
        if let Some(cb) = p.on_adjust {
            let inc = cb.clone();
            let dec = cb.clone();
            node = node
                .on_a11y_action(AccessibleAction::Increment, move |_, _, cx| {
                    inc.emit(Adjustment::Increment, cx)
                })
                .on_a11y_action(AccessibleAction::Decrement, move |_, _, cx| {
                    dec.emit(Adjustment::Decrement, cx)
                })
                .on_a11y_action(AccessibleAction::SetValue, move |data, _, cx| {
                    if let Some(ActionData::NumericValue(n)) = data
                        && n.is_finite()
                    {
                        cb.emit(Adjustment::Set(*n), cx);
                    }
                });
        }
    }
    let keyed = (p.on_key.is_some() || p.on_keystroke.is_some()) && !p.keys.is_empty();
    // A pointer-only capture must receive Escape without joining the tab order.
    if let Some(cb) = p.on_drag.filter(|_| !p.disabled) {
        // Window masks are only readable while painting, never from the
        // platform drag callback. Retain the most recently painted geometry.
        let rect = std::rc::Rc::new(std::cell::Cell::new(None));
        let measured = rect.clone();
        node = node.child(
            canvas(
                |_, _, _| (),
                move |bounds, _, w, _| {
                    measured.set(Some(Layout::measure(bounds, w)));
                },
            )
            .absolute()
            .inset_0()
            .size_full(),
        );
        let drag = Drag(
            scope.native_state(2, |_, _| ()).entity_id(),
            scope.scale_factor(),
        );
        node = node
            .on_drag(drag, |_, _, _, cx| cx.new(|_| EmptyView))
            .on_drag_move::<Drag>(move |event, w, cx| {
                let owner = event.drag(cx);
                if owner.0 == drag.0 && owner.1 == w.scale_factor() {
                    let Some(bounds) = rect.get() else { return };
                    let pos = event.event.position - event.bounds.origin;
                    cb.emit(
                        DragPoint {
                            x: pos.x.into(),
                            y: pos.y.into(),
                            bounds,
                        },
                        cx,
                    );
                }
            });
    }
    if p.effect.is_some() || p.on_layout.is_some() {
        // This state belongs to the *painted* region, not to a template that
        // may have prepared and then discarded a slot. No effects in prepaint.
        crate::store::require_render();
        let mount_id = scope.click_id(1);
        let probe = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let mounted = window.use_keyed_state(mount_id, cx, |_, _| Mounted::default());
                let next = Layout::measure(bounds, window);
                let current = mounted.read(cx);
                let forget_layout = p.on_layout.is_none() && current.layout.is_some();
                let layout = p.on_layout.filter(|_| current.layout != Some(next));
                let replace =
                    current.guard.as_ref().map(|g| &g.0) != p.effect.as_ref().map(|e| &e.key);
                if layout.is_none() && !replace && !forget_layout {
                    return;
                }
                let weak = mounted.downgrade();
                window.defer(cx, move |_, cx| {
                    let Some(mounted) = weak.upgrade() else {
                        return;
                    };
                    if replace {
                        let old = mounted.update(cx, |m, _| m.guard.take());
                        drop(old);
                        if let Some(effect) = p.effect {
                            let guard = (effect.start)();
                            mounted.update(cx, |m, _| m.guard = Some((effect.key, guard)));
                        }
                    }
                    if forget_layout {
                        mounted.update(cx, |m, _| m.layout = None);
                    } else if let Some(cb) = layout {
                        mounted.update(cx, |m, _| m.layout = Some(next));
                        cb.emit(next, cx);
                    }
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full();
        node = node.child(probe);
    }
    if p.disabled {
        return node.a11y_disabled(true).into_any_element();
    }
    if !keyed && !gesture {
        if let Some(cb) = p.on_pointer {
            node = super::routing::attach(node, cb, p.pointer_routing, gesture);
        }
        return node.into_any_element();
    }
    let id = scope.click_id(4);
    let focus_id = scope.click_id(5);
    super::mounted(move |w, cx| {
        let preserve_focus = p.on_pointer.is_some() && p.pointer_routing.prevent_default;
        if let Some(cb) = p.on_gesture {
            node = super::gesture::attach(w, cx, id, node, cb, p.threshold);
        }
        if let Some(cb) = p.on_pointer {
            node = super::routing::attach(node, cb, p.pointer_routing, gesture);
        }
        let focus = w
            .use_keyed_state(focus_id, cx, |_, cx| cx.focus_handle())
            .read(cx)
            .clone()
            .tab_stop(keyed);
        // A gesture consumes the down before the platform default focus action.
        let press_focus = focus.clone();
        node = node
            .when(!preserve_focus, |n| {
                n.on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| {
                    if !w.default_prevented() {
                        press_focus.focus(w, cx)
                    }
                })
            })
            .track_focus(&focus)
            .when(keyed, |n| n.tab_index(0))
            .when_some(p.ring_color, |n, color| {
                n.focus_visible(|s| super::ring(s, color))
            })
            .on_key_down(move |event, w, cx| {
                let stroke = &event.keystroke;
                if focus.is_focused(w)
                    && super::Modifiers::from(stroke.modifiers) == p.modifiers
                    && (!event.is_held || p.repeat)
                    && !event.prefer_character_input
                    && p.keys.contains(&stroke.key.as_str())
                {
                    cx.stop_propagation();
                    w.prevent_default();
                    if let Some(cb) = &p.on_keystroke {
                        cb.emit(
                            super::KeyEvent {
                                key: stroke.key.clone(),
                                modifiers: p.modifiers,
                                repeat: event.is_held,
                            },
                            cx,
                        )
                    } else if let Some(key) = &p.on_key {
                        key.emit(stroke.key.clone(), cx)
                    }
                }
            });
        node.into_any_element()
    })
}
