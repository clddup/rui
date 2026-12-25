//! Controlled layers. No knowledge of row models, selection, commands or styling.
use crate::{
    Callback, Children,
    native::{Scope, View},
};
use gpui::{
    Anchor, Bounds, FocusHandle, Modifiers, MouseButton, Pixels, Point, Role, WeakFocusHandle,
    canvas, deferred, div, prelude::*, px,
};
use gpui_base::{
    A11yDisabledExt as _, DeferredPopover, GlobalState, Popup, Positioner,
    actions::{Cancel, Confirm},
};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Trigger {
    #[default]
    Button,
    Context,
    Composite,
    Manual,
}

/// Which corner of the floating content meets its trigger. Leading and
/// trailing edges follow layout direction. The popup may flip at an edge.
#[derive(Clone, Copy, Default)]
pub enum Corner {
    #[default]
    TopStart,
    TopCenter,
    TopEnd,
    BottomStart,
    BottomCenter,
    BottomEnd,
}
impl From<Corner> for Anchor {
    fn from(c: Corner) -> Self {
        match c {
            Corner::TopStart => Self::TopLeft,
            Corner::TopCenter => Self::TopCenter,
            Corner::TopEnd => Self::TopRight,
            Corner::BottomStart => Self::BottomLeft,
            Corner::BottomCenter => Self::BottomCenter,
            Corner::BottomEnd => Self::BottomRight,
        }
    }
}
pub use crate::native::builder_props as Props;
#[derive(typed_builder::TypedBuilder)]
#[builder(build_method(name=finish_props))]
pub struct Props {
    pub label: String,
    #[builder(default)]
    pub value: String,
    pub trigger: Children,
    pub children: Children,
    pub open: bool,
    #[builder(default)]
    pub disabled: bool,
    #[builder(default)]
    pub mode: Trigger,
    #[builder(default)]
    pub corner: Corner,
    #[builder(default = 4.)]
    pub offset: f32,
    #[builder(default)]
    pub keys: &'static [&'static str],
    #[builder(default)]
    pub open_keys: &'static [&'static str],
    #[builder(default)]
    pub full_width: bool,
    #[builder(default, setter(into))]
    pub width: Option<f32>,
    #[builder(default, setter(into))]
    pub ring_color: Option<u32>,
    #[builder(default, setter(into))]
    pub on_key: Option<Callback<String>>,
    pub on_open_change: Callback<bool>,
}
struct State {
    trigger: FocusHandle,
    layer: FocusHandle,
    bounds: Bounds<Pixels>,
    point: Option<Point<Pixels>>,
    previous: Option<WeakFocusHandle>,
    activation: Option<gpui::Subscription>,
    registration: Option<DeferredPopover>,
    pending_tab: Option<bool>,
    sent_blur: bool,
    first_layout: bool,
}
pub(crate) fn init(cx: &mut gpui::App) {
    struct Installed;
    impl gpui::Global for Installed {}
    if !cx.has_global::<Installed>() {
        cx.set_global(Installed);
        // Root's Tab actions run before raw key listeners. Only the open
        // layer owns traversal until the controlled close is accepted.
        // Root::attach runs inside window creation. App::bind_keys would
        // refresh *all* windows, including this root after its first frame.
        // No rendered layer can use this private context before installation.
        cx.key_bindings().borrow_mut().add_bindings(
            ["tab", "shift-tab"]
                .map(|key| gpui::KeyBinding::new(key, gpui::NoAction {}, Some("RuiLayer"))),
        );
    }
}

fn advance(w: &mut gpui::Window, cx: &mut gpui::App, reverse: bool) {
    let trap = super::modal::focus_scope(w, cx).or_else(|| gpui_base::active_focus_trap(w, cx));
    let step = if reverse {
        gpui::Window::focus_prev
    } else {
        gpui::Window::focus_next
    };
    step(w, cx);
    if let Some(trap) = trap {
        let mut seen = Vec::new();
        while !trap.contains_focused(w, cx) {
            let current = w.focused(cx);
            if seen.contains(&current) {
                trap.focus(w, cx);
                break;
            }
            seen.push(current);
            step(w, cx);
        }
    }
}

pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
    let id = scope.click_id(0);
    let trigger_id = scope.click_id(1);
    let body_id = scope.click_id(2);
    let host_id = scope.click_id(3);
    let state_id = scope.click_id(4);
    let pointer = scope.pointer.clone();
    super::mounted(move |w, cx| {
        let context = p.mode == Trigger::Context;
        let manual = p.mode == Trigger::Manual;
        let state = w.use_keyed_state(state_id, cx, |_, cx| State {
            trigger: cx.focus_handle(),
            layer: cx.focus_handle(),
            bounds: Default::default(),
            point: None,
            previous: None,
            activation: None,
            registration: None,
            pending_tab: None,
            sent_blur: false,
            first_layout: true,
        });
        let (visible, viewport, focus, layer, point) = state.update(cx, |s, cx| {
            // A just-inserted trigger has no path in the last rendered focus tree yet.
            let trap = super::modal::focus_scope(w, cx);
            let allowed = manual
                || trap
                    .as_ref()
                    .is_none_or(|host| host.contains(&s.trigger, w));
            if s.first_layout && !allowed && p.open {
                w.defer(cx, |w, _| w.refresh());
            }
            s.first_layout = false;
            let visible = p.open && !p.disabled && allowed;

            if visible && s.activation.is_none() {
                s.sent_blur = false;
                // gpui-base uses a single app-wide flag for input context menus.
                // A controlled popup left open in another window must not own it.
                s.registration = w
                    .is_window_active()
                    .then(|| GlobalState::register_deferred_popover(cx));
                s.activation = Some(cx.observe_window_activation(w, |s, w, cx| {
                    s.registration = w
                        .is_window_active()
                        .then(|| GlobalState::register_deferred_popover(cx));
                }));
                if !manual {
                    s.previous = w
                        .focused(cx)
                        .filter(|_| s.trigger.contains_focused(w, cx))
                        .map(|h| h.downgrade());
                    s.layer.focus(w, cx);
                }
            } else if !visible && s.activation.take().is_some() {
                s.registration = None;
                let tab = s.pending_tab.take();
                s.point = None;
                if !manual && s.layer.contains_focused(w, cx) {
                    if p.disabled || !allowed {
                        if let Some(trap) = trap.or_else(|| gpui_base::active_focus_trap(w, cx)) {
                            trap.focus(w, cx)
                        } else {
                            w.blur(cx)
                        }
                    } else {
                        s.previous
                            .take()
                            .and_then(|h| h.upgrade())
                            .filter(|h| h.is_rendered(w))
                            .unwrap_or_else(|| s.trigger.clone())
                            .focus(w, cx);
                        if let Some(reverse) = tab {
                            // Walk the next rendered order, in which the trigger
                            // is a tab stop again. Never steal an intervening focus.
                            let trigger = s.trigger.clone();
                            w.defer(cx, move |w, cx| {
                                if trigger.is_focused(w) && super::modal::can_focus(&trigger, w, cx)
                                {
                                    advance(w, cx, reverse)
                                }
                            });
                        }
                    }
                }
            } else if visible && !manual {
                if s.layer.contains_focused(w, cx) {
                    s.sent_blur = false;
                } else if !std::mem::replace(&mut s.sent_blur, true) {
                    s.pending_tab = None;
                    let close = p.on_open_change.clone();
                    w.defer(cx, move |_, cx| close.emit(false, cx));
                }
            }
            (
                visible,
                Bounds::new(Default::default(), w.viewport_size()),
                s.trigger.clone(),
                s.layer.clone(),
                s.point.unwrap_or_else(|| s.bounds.bottom_left()),
            )
        });
        let measure = state.clone();
        let mut trigger = div()
            .relative()
            .id(trigger_id)
            .children(p.trigger)
            .when(p.full_width, |n| n.w_full())
            .child(
                canvas(
                    move |bounds, _, cx| measure.update(cx, |s, _| s.bounds = bounds),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0()
                .size_full(),
            );
        if !manual {
            trigger = trigger
                .track_focus(&focus.clone().tab_stop(!p.disabled && !visible))
                .when(p.disabled, |n| {
                    n.capture_any_mouse_down(|_, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation()
                    })
                })
                .when_some(p.ring_color, |n, c| n.focus_visible(|s| super::ring(s, c)));
        }
        // A manual trigger owns its read-only editor semantics.
        if !p.disabled || !manual {
            trigger = trigger
                .role(match p.mode {
                    Trigger::Context => Role::Group,
                    Trigger::Button => Role::Button,
                    _ => Role::ComboBox,
                })
                .aria_label(p.label)
                .aria_expanded(visible)
                .when(!p.value.is_empty(), |n| n.aria_value(p.value));
        }
        if !p.disabled {
            let open = p.on_open_change.clone();
            if context {
                let toggle = open.clone();
                let anchor = state.clone();
                trigger = trigger.on_mouse_down(MouseButton::Right, move |e, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    anchor.update(cx, |s, _| s.point = Some(e.position));
                    toggle.emit(true, cx);
                });
            } else if !manual {
                trigger = trigger.capture_any_mouse_down(move |e, w, _| {
                    if visible && e.button == MouseButton::Left {
                        w.prevent_default()
                    }
                });
            }
            if !manual && !visible {
                let confirm = open.clone();
                trigger = trigger
                    .on_key_down(move |e, w, cx| {
                        let k = &e.keystroke;
                        if k.is_ime_in_progress() {
                            return;
                        }
                        if (context
                            && ((k.key == "f10" && k.modifiers == Modifiers::shift())
                                || (k.key == "menu" && !k.modifiers.modified())))
                            || (!context
                                && !k.modifiers.modified()
                                && p.open_keys.contains(&k.key.as_str()))
                        {
                            w.prevent_default();
                            cx.stop_propagation();
                            open.emit(true, cx)
                        }
                    })
                    .when(!context, |n| {
                        n.on_action(move |_: &Confirm, _, cx| {
                            cx.stop_propagation();
                            confirm.emit(true, cx)
                        })
                    });
            }
        }
        let trigger = if !p.disabled && !manual && !context {
            let toggle = p.on_open_change.clone();
            pointer.paired_click(trigger, move |_, cx| {
                cx.stop_propagation();
                toggle.emit(!visible, cx)
            })
        } else {
            trigger
                .a11y_disabled(p.disabled && !manual)
                .into_any_element()
        };
        let popup = |body: Option<View>| {
            Popup::new(id, trigger)
                .when(p.full_width, |n| n.w_full())
                .boundary(viewport)
                .anchor(p.corner)
                .offset(px(if p.offset.is_finite() { p.offset } else { 0. }))
                .when_some(body, |popup, body| popup.content(body))
                .into_any_element()
        };
        let tab_state = state.clone();
        let cancel_state = state.clone();
        let confirm_state = state.clone();
        let pointer_state = state.clone();
        let outside = p.on_open_change.clone();
        let mut body = div()
            .id(body_id)
            .max_h((viewport.size.height - px(16.)).max(px(1.)))
            .max_w((viewport.size.width - px(16.)).max(px(1.)))
            .when_some(p.width, |n, width| n.w(px(width.max(1.))))
            .children(p.children)
            .on_any_mouse_down(|_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
            })
            .on_mouse_down_out(move |e, _, cx| {
                if context || !state.read(cx).bounds.contains(&e.position) {
                    state.update(cx, |s, _| {
                        s.sent_blur = true;
                        s.pending_tab = None;
                    });
                    outside.emit(false, cx);
                }
            });
        let mut host = div()
            .id(host_id)
            .relative()
            .flex_shrink_0()
            .when(p.full_width, |n| n.w_full());
        if visible && !manual {
            let cancel = p.on_open_change.clone();
            let dismiss = p.on_open_change;
            let confirm = p.on_key.clone();
            host = host
                .track_focus(&layer)
                .key_context("RuiLayer")
                .capture_any_mouse_down(move |_, _, cx| {
                    pointer_state.update(cx, |s, _| s.pending_tab = None)
                })
                .on_key_down(move |e, w, cx| {
                    tab_state.update(cx, |s, _| s.pending_tab = None);
                    let k = &e.keystroke;
                    if k.is_ime_in_progress()
                        || k.modifiers.alt
                        || k.modifiers.control
                        || k.modifiers.platform
                    {
                        return;
                    }
                    let name = if k.modifiers.shift {
                        format!("shift-{}", k.key)
                    } else {
                        k.key.clone()
                    };
                    if name == "tab" || name == "shift-tab" {
                        // A controlled owner may reject the close. Move only after acceptance.
                        tab_state.update(cx, |s, _| s.pending_tab = Some(k.modifiers.shift));
                        dismiss.emit(false, cx);
                    } else if name == "escape" {
                        dismiss.emit(false, cx)
                    } else if let Some(key) = p
                        .on_key
                        .as_ref()
                        .filter(|_| p.keys.contains(&name.as_str()))
                    {
                        key.emit(name, cx)
                    } else {
                        return;
                    }
                    w.prevent_default();
                    cx.stop_propagation();
                })
                .on_action(move |_: &Cancel, _, cx| {
                    cx.stop_propagation();
                    cancel_state.update(cx, |s, _| s.pending_tab = None);
                    cancel.emit(false, cx)
                })
                .on_action(move |_: &Confirm, _, cx| {
                    confirm_state.update(cx, |s, _| s.pending_tab = None);
                    if let Some(cb) = &confirm {
                        cx.stop_propagation();
                        cb.emit("enter".into(), cx)
                    }
                });
        }
        if context {
            // Keep this subtree in the normal focus order; defer only the floating part.
            body = body.when(visible, |n| n.occlude());
            host.child(popup(None))
                .when(visible, |n| {
                    n.child(
                        deferred(
                            Positioner::corner(Anchor::TopLeft, point)
                                .margin(px(8.))
                                .boundary(viewport)
                                .occlude()
                                .child(body),
                        )
                        .with_priority(gpui_base::layer_priority(gpui_base::POPUP_PRIORITY)),
                    )
                })
                .into_any_element()
        } else {
            host.child(popup(visible.then(|| body.into_any_element())))
                .into_any_element()
        }
    })
}
