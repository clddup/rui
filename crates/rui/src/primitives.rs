//! Reusable interaction and layout primitives. Import these like any other
//! component; none of them knows the names or palette of Rui Kit.
#[doc(hidden)]
pub mod surface;
pub use surface as Surface;
pub use surface::{Semantics, readable as Readable, tween as Tween, tween::Channel};
mod routing;
pub use routing::{
    Button as PointerButton, KeyEvent, Modifiers, PointerEvent, PointerPhase, Routing,
};
mod gesture;
pub use gesture::{Gesture, Phase};
mod focus;
pub use focus::{Axis, Focus, FocusGroup};
mod numeric;
pub use numeric::Range;
mod editor;
pub use editor::{EditorContent, EditorHandle, EditorStatus, field as TextEditor};
mod modal;
pub use modal::layer as Modal;

mod choice;
pub use choice::{Choice, Selection, next_enabled, validate_choices};
#[doc(hidden)]
pub mod region;
pub use region as Region;
pub use region::{Adjustment, DragPoint, Layout, MountEffect};
#[doc(hidden)]
pub mod layer;
mod overlay;
pub use layer::{self as Layer, Corner, Trigger};
#[doc(hidden)]
pub mod scroll;
pub use overlay::{
    Origin, dwell as Dwell, floating as Floating, popover as Popover, portal as Portal,
};
pub use scroll as Scroll;
pub use scroll::{ScrollRef, VisibleRange};

/// Mount a typed part inside a .rui template. The surrounding keyed loop,
/// not the data value, determines the lifetime of each rendered instance.
#[doc(hidden)]
pub mod outlet {
    use crate::{
        Part,
        native::{Scope, View},
    };
    pub struct Props<T> {
        pub part: Part<T>,
        pub data: T,
    }
    pub fn render<T>(scope: &mut Scope<'_>, p: Props<T>) -> View {
        p.part.build(scope, 0, p.data)
    }
}
pub use outlet as Outlet;

pub(crate) fn ring(style: gpui::StyleRefinement, color: u32) -> gpui::StyleRefinement {
    use gpui::{BoxShadow, Styled, px, rgb};
    style.shadow(vec![
        BoxShadow::new(px(0.), px(0.), rgb(color).into()).spread_radius(px(2.)),
    ])
}

// Children may be constructed but never inserted. Bind window state only when
// the slot is used by its parent, not when the template constructs its props.
fn mounted<F>(mount: F) -> gpui::AnyElement
where
    F: FnOnce(&mut gpui::Window, &mut gpui::App) -> gpui::AnyElement + 'static,
{
    use gpui::IntoElement as _;
    struct Mounted<F>(F);
    impl<F> gpui::IntoElement for Mounted<F>
    where
        F: FnOnce(&mut gpui::Window, &mut gpui::App) -> gpui::AnyElement + 'static,
    {
        type Element = gpui::ViewElement<Self>;
        fn into_element(self) -> Self::Element {
            gpui::ViewElement::new(self)
        }
    }
    impl<F> gpui::RenderOnce for Mounted<F>
    where
        F: FnOnce(&mut gpui::Window, &mut gpui::App) -> gpui::AnyElement + 'static,
    {
        fn render(self, w: &mut gpui::Window, cx: &mut gpui::App) -> impl gpui::IntoElement {
            (self.0)(w, cx)
        }
    }
    crate::store::require_render();
    Mounted(mount).into_any_element()
}
