//! GPUI handles hit testing, clipping and bubble order. One root listener
//! pairs events even if the pressed child disappears or stops propagation.
use crate::Callback;
use gpui::{
    AnyElement, App, Bounds, ClickEvent, Context, Display, Div, Element, ElementId, FileDropEvent,
    GlobalElementId, Hitbox, HitboxId, InspectorElementId, InteractiveElement, IntoElement,
    KeyboardButton, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Subscription, Visibility, Window,
};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
pub(crate) struct PointerSession {
    pointer: Pointer,
    subscriptions: Option<[Subscription; 2]>,
}

impl PointerSession {
    pub(crate) fn handle(&self) -> &Pointer {
        &self.pointer
    }

    pub(crate) fn wrap<T: 'static>(
        &mut self,
        child: AnyElement,
        epoch: Rc<crate::store::BuildEpoch>,
        window: &mut Window,
        cx: &Context<T>,
    ) -> AnyElement {
        self.subscriptions.get_or_insert_with(|| {
            let focus = self.pointer.clone();
            let visibility = self.pointer.clone();
            [
                cx.observe_window_activation(window, move |_, window, _| {
                    if !window.is_window_active() {
                        focus.cancel_window();
                    }
                }),
                cx.observe_window_visibility(window, move |_, state, _, _| {
                    if !state.is_visible() {
                        visibility.cancel_window();
                    }
                }),
            ]
        });
        RootInput {
            child,
            pointer: self.pointer.clone(),
            _epoch: epoch,
        }
        .into_any_element()
    }
}

#[derive(Clone, Default)]
pub(crate) struct Pointer(Rc<Cell<Gesture>>);

#[derive(Clone, Copy, Default)]
struct Gesture {
    sequence: u64,
    activation: u64,
    down_scale: f32,
    phase: Phase,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Down,
    Moving,
    Released,
}

impl Pointer {
    pub(crate) fn same(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }

    fn cancel(&self) {
        self.0.update(|g| Gesture {
            phase: Phase::Idle,
            ..g
        });
    }

    fn cancel_window(&self) {
        self.0.update(|g| Gesture {
            phase: Phase::Idle,
            activation: g.activation.wrapping_add(1),
            ..g
        });
    }

    fn listen(&self, window: &mut Window, cx: &App) {
        // The old press hit a different device-pixel grid. Cancel it on
        // repaint even if the window returns to its original scale before up.
        // This is not focus loss: keyboard activation remains valid.
        let pending = self.0.get();
        if cx.has_active_drag()
            || (pending.phase != Phase::Idle && pending.down_scale != window.scale_factor())
        {
            self.cancel();
        }
        let down = self.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if cx.has_active_drag() || !window.is_visible() {
                down.cancel();
            } else if phase.capture() && event.button == MouseButton::Left {
                down.0.update(|g| Gesture {
                    sequence: g.sequence.wrapping_add(1),
                    down_scale: window.scale_factor(),
                    phase: Phase::Down,
                    ..g
                });
            }
        });

        let movement = self.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
            // GPUI can start a drag in a Div's bubble listener, then stop
            // propagation. If we miss the tail we cannot prove it wasn't a
            // drag, even if it was cancelled before the next draw or event.
            if cx.has_active_drag() || event.pressed_button.is_none() {
                movement.cancel();
            } else {
                movement.0.update(|g| Gesture {
                    phase: match (phase.capture(), g.phase) {
                        (true, Phase::Down) => Phase::Moving,
                        (false, Phase::Moving) => Phase::Down,
                        _ => Phase::Idle,
                    },
                    ..g
                });
            }
        });
        let drop = self.clone();
        window.on_mouse_event(move |_: &FileDropEvent, _, _, _| drop.cancel());

        let up = self.clone();
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if cx.has_active_drag() {
                up.cancel();
            } else if event.button == MouseButton::Left {
                // Take the entire gesture in capture, regardless of hit test.
                // A stopped bubble cannot transfer eligibility to a later up.
                up.0.update(|g| Gesture {
                    phase: if phase.capture()
                        && g.phase == Phase::Down
                        && g.down_scale == window.scale_factor()
                    {
                        Phase::Released
                    } else {
                        Phase::Idle
                    },
                    ..g
                });
            }
        });
    }
}

// Transparent paint hook: no extra layout box, focus node or element ID.
struct RootInput {
    child: AnyElement,
    pointer: Pointer,
    // Lazy slots render during layout, after Root::render returns. Pin this
    // draw's snapshots here, never in a retained host or a mounted slot.
    _epoch: Rc<crate::store::BuildEpoch>,
}

impl Element for RootInput {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.pointer.listen(window, cx);
        self.child.paint(window, cx);
    }
}

// Only the gesture markers cross draws, never a callback or its captures.
struct Press {
    pointer: Pointer,
    down: Cell<Option<u64>>,
    key: Cell<Option<(u64, KeyboardButton)>>,
    hit: Cell<Option<HitboxId>>,
    native: bool,
}

impl Press {
    fn released(&self, window: &Window, cx: &App) -> bool {
        let gesture = self.pointer.0.get();
        self.down.take() == Some(gesture.sequence)
            && gesture.phase == Phase::Released
            && self.hit.get().is_some_and(|hit| hit.is_hovered(window))
            && !cx.has_active_drag()
    }
}

pub(super) struct Click<E> {
    node: E,
    plain_id: Option<ElementId>,
    press: Rc<Press>,
}

// A plain Div doesn't need GPUI's stateful press decoration, which refreshes
// the entire window on every down/up. Keep its ID on the wrapper instead.
pub(super) fn plain(id: ElementId, node: Div, pointer: &Pointer, callback: Callback) -> Click<Div> {
    Click::new(node, Some(id), pointer, move |_, cx| callback.emit((), cx))
}

pub(super) fn native<E: InteractiveElement>(
    node: E,
    pointer: &Pointer,
    callback: Callback,
) -> Click<E> {
    Click::new(node, None, pointer, move |_, cx| callback.emit((), cx))
}

/// Filter clicks on native elements that implement their own hit testing
/// and press tracking (for example virtual table cells). The native element
/// still owns its identity and keyboard semantics. Prefer Scope::paired_click
/// for Div buttons, which also checks per-element press continuity.
#[derive(Clone)]
pub struct ClickGuard {
    pointer: Pointer,
}

impl ClickGuard {
    /// Pair both keyboard and mouse presses on a lazily generated button.
    pub fn paired_click(
        &self,
        node: gpui::Stateful<Div>,
        activate: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        self.pointer.paired_click(node, activate)
    }

    /// For pointer-only targets. The caller must invalidate native press
    /// state when the item becomes disabled or changes identity.
    pub fn accepts_pointer(&self, event: &ClickEvent, cx: &App) -> bool {
        match event {
            ClickEvent::Mouse(event) => {
                event.down.button == MouseButton::Left
                    && event.up.button == MouseButton::Left
                    && self.pointer.0.get().phase == Phase::Released
                    && !cx.has_active_drag()
            }
            ClickEvent::Keyboard(_) => false,
            ClickEvent::Touch(_) => true,
        }
    }
}

impl crate::native::Scope<'_> {
    /// Share the window's pointer validation with a native virtual host.
    pub fn click_guard(&self) -> ClickGuard {
        ClickGuard {
            pointer: self.pointer.clone(),
        }
    }

    /// Attach Rui's window-local press/release guard to a custom GPUI button.
    /// Supply a stable ID, role, label and tab order on the div. Do not also
    /// install an unguarded on_click listener on the same element.
    pub fn paired_click(
        &self,
        node: gpui::Stateful<Div>,
        activate: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        self.pointer.paired_click(node, activate)
    }
}

impl Pointer {
    pub(crate) fn paired_click(
        &self,
        node: gpui::Stateful<Div>,
        activate: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        Click::new(node, None, self, activate).into_any_element()
    }
}

impl<E: InteractiveElement> Click<E> {
    fn new(
        mut node: E,
        plain_id: Option<ElementId>,
        pointer: &Pointer,
        callback: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        let press = Rc::new(Press {
            pointer: pointer.clone(),
            down: Cell::new(None),
            key: Cell::new(None),
            hit: Cell::new(None),
            native: plain_id.is_none(),
        });
        // Install before prepaint so GPUI allocates a real hitbox.
        let down = press.clone();
        node.interactivity()
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                let gesture = down.pointer.0.get();
                if gesture.phase == Phase::Down && down.hit.get().is_some() && !cx.has_active_drag()
                {
                    down.down.set(Some(gesture.sequence));
                }
            });
        let up = press.clone();
        if press.native {
            // GPUI handles focus generation, modifiers and interrupted keys,
            // but can retain its keyboard down across disable / re-enable.
            let keyboard = press.clone();
            node.interactivity().on_key_down(move |event, window, _| {
                if window.default_prevented() || event.keystroke.modifiers.modified() {
                    keyboard.key.set(None);
                    return;
                }
                // Auto-repeat cannot start a new press after cancellation.
                if event.is_held {
                    return;
                }
                let button = match event.keystroke.key.as_str() {
                    "enter" => Some(KeyboardButton::Enter),
                    "space" => Some(KeyboardButton::Space),
                    _ => None,
                };
                keyboard
                    .key
                    .set(button.map(|b| (keyboard.pointer.0.get().activation, b)));
            });
            // GPUI checks its native pending key before this bubble listener.
            // An unrelated release must invalidate our token too, even if
            // GPUI later treats a held key as another activation.
            let reset = press.clone();
            node.interactivity()
                .on_key_up(move |_, _, _| reset.key.set(None));
            node.interactivity().on_click(move |event, window, cx| {
                // GPUI can consume a pending left down on *any* release.
                // Reject mismatches; never synthesize a replacement click.
                let valid = match event {
                    ClickEvent::Mouse(event) => {
                        event.down.button == MouseButton::Left
                            && event.up.button == MouseButton::Left
                            && up.released(window, cx)
                    }
                    ClickEvent::Keyboard(event) => {
                        up.key.take() == Some((up.pointer.0.get().activation, event.button))
                    }
                    ClickEvent::Touch(_) => true,
                };
                if valid {
                    callback(window, cx);
                }
            });
        } else {
            node.interactivity()
                .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                    if up.released(window, cx) {
                        callback(window, cx);
                    }
                });
        }
        Self {
            node,
            plain_id,
            press,
        }
    }
}

impl<E: InteractiveElement + Element<PrepaintState = Option<Hitbox>>> Element for Click<E> {
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        self.plain_id.clone().or_else(|| Element::id(&self.node))
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.node.source_location()
    }

    fn a11y_role(&self) -> Option<gpui::Role> {
        self.node.a11y_role()
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        self.node.write_a11y_info(node);
    }

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut gpui::A11ySubtreeBuilder,
    ) {
        self.node.a11y_synthetic_children(prepaint, builder);
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.node
            .request_layout(id.filter(|_| self.press.native), inspector, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.node.prepaint(
            id.filter(|_| self.press.native),
            inspector,
            bounds,
            state,
            window,
            cx,
        )
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        hitbox: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let native_id = id.filter(|_| self.press.native);
        if let Some(hit) = hitbox.as_ref() {
            let visible = if self.press.native {
                let style =
                    self.node
                        .interactivity()
                        .compute_style(native_id, hitbox.as_ref(), window, cx);
                style.display != Display::None && style.visibility != Visibility::Hidden
            } else {
                let style = &self.node.interactivity().base_style;
                style.display != Some(Display::None) && style.visibility != Some(Visibility::Hidden)
            };
            if visible {
                self.press.hit.set(Some(hit.id));
                // A drag in another window can end without repainting here.
                // Register the new hitbox now; discard only the old gesture.
                let dragging = cx.has_active_drag();
                window.with_element_state(id.unwrap(), |old: Option<Rc<Press>>, _| {
                    if !dragging
                        && let Some(old) = old
                        && old.native == self.press.native
                        && old.pointer.same(&self.press.pointer)
                    {
                        self.press.down.set(old.down.take());
                        self.press.key.set(old.key.take());
                    }
                    ((), self.press.clone())
                });
            }
        }
        self.node
            .paint(native_id, inspector, bounds, state, hitbox, window, cx);
    }
}
