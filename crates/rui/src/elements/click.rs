//! A plain container has no press decoration or keyboard focus. GPUI 0.3
//! refreshes the whole window on press and release for a stateful Div,
//! even without an active style. Keep its ID on this element instead.
use crate::Callback;
use gpui::{
    App, Bounds, Div, Element, ElementId, GlobalElementId, InspectorElementId, InteractiveElement,
    LayoutId, MouseButton, MouseUpEvent, Pixels, Window,
};
use std::{cell::Cell, rc::Rc};

pub(super) struct PlainClick {
    pub id: ElementId,
    pub node: Div,
    pub callback: Callback,
}

#[derive(Default)]
pub(super) struct Press {
    down: Cell<bool>,
    released: Cell<bool>,
}

impl Element for PlainClick {
    type RequestLayoutState = (<Div as Element>::RequestLayoutState, Rc<Press>);
    type PrepaintState = <Div as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        self.node.source_location()
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        // Only the press survives a redraw, not the callback or its captures.
        let press = window.with_element_state(id.unwrap(), |old: Option<Rc<Press>>, _| {
            let press = old.unwrap_or_default();
            (press.clone(), press)
        });
        if cx.has_active_drag() {
            press.down.set(false);
        }
        let down = press.clone();
        self.node
            .interactivity()
            .on_mouse_down(MouseButton::Left, move |_, _, _| {
                down.down.set(true);
            });
        let up = press.clone();
        let callback = self.callback.clone();
        // The Div does hit testing, clipping, visibility and bubble ordering.
        self.node.interactivity().on_any_mouse_up(move |_, _, cx| {
            if up.released.take() {
                callback.emit((), cx);
            }
        });
        let (layout, state) = self.node.request_layout(None, inspector, window, cx);
        (layout, (state, press))
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.node
            .prepaint(None, inspector, bounds, &mut state.0, window, cx)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        inspector: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        // Consume pending downs even on release outside or when a descendant
        // stops propagation. Never invalidate a window just for bookkeeping.
        let press = state.1.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase.capture() {
                press
                    .released
                    .set(press.down.take() && !cx.has_active_drag());
            }
        });
        self.node
            .paint(None, inspector, bounds, &mut state.0, prepaint, window, cx);
    }
}
