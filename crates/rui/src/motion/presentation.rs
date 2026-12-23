use gpui::{
    AnyElement, App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, IntoElement,
    LayoutId, Pixels, Point, Window,
};

/// Final translation of a styled subtree. Wrap after installing interaction handlers.
#[must_use = "call wrap on the final element to apply its translation"]
pub struct Presentation(pub(super) Point<Pixels>);

impl Presentation {
    pub fn wrap(self, element: impl IntoElement) -> AnyElement {
        let child = element.into_any_element();
        if self.0 == Point::default() {
            return child;
        }
        Translated {
            child,
            offset: self.0,
        }
        .into_any_element()
    }
}

// Reuse the child's layout ID: no wrapper box, additional flex item or change
// to native insets. GPUI resolves paint bounds and hitboxes during prepaint.
struct Translated {
    child: AnyElement,
    offset: Point<Pixels>,
}

impl Element for Translated {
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
        window.with_element_offset(self.offset, |window| self.child.prepaint(window, cx));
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
        self.child.paint(window, cx);
    }
}
