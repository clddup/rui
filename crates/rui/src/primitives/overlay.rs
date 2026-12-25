use crate::{
    Callback, Children,
    native::{Scope, View},
};
use gpui::{Anchor, Bounds, deferred, div, point, prelude::*, px};
use gpui_base::Positioner;

/// Viewport-relative floating content without a focus trap. Unlike Modal,
/// dismissal and accessible controls are supplied by the caller.
pub mod portal {
    use super::*;
    pub struct Props {
        pub x: f32,
        pub y: f32,
        pub children: Children,
    }
    pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
        let viewport = scope.with_context(|w, _| w.viewport_size());
        let layer = Positioner::corner(Anchor::TopLeft, point(px(p.x), px(p.y)))
            .boundary(Bounds::new(Default::default(), viewport))
            .occlude()
            .child(div().children(p.children));
        div()
            .absolute()
            .size_0()
            .id(scope.click_id(0))
            .child(
                deferred(layer).with_priority(gpui_base::layer_priority(gpui_base::POPUP_PRIORITY)),
            )
            .into_any_element()
    }
}

/// Controlled, anchored non-modal overlay. The trigger accepts visual
/// content only; the host supplies keyboard semantics and an accessible name.
pub mod popover {
    use super::*;
    pub use crate::native::builder_props as Props;
    #[derive(typed_builder::TypedBuilder)]
    #[builder(build_method(name=finish_props))]
    pub struct Props {
        pub label: String,
        pub open: bool,
        #[builder(default)]
        pub disabled: bool,
        #[builder(default, setter(into))]
        pub ring_color: Option<u32>,
        pub trigger: Children,
        pub children: Children,
        pub on_open_change: Callback<bool>,
    }

    pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
        let open = p.open && !p.disabled;
        let viewport = scope.with_context(|w, _| w.viewport_size());
        let trigger = gpui_base::Button::new(scope.click_id(1))
            .when_some(p.ring_color, |node, color| {
                node.focus_visible(|s| super::super::ring(s, color))
            })
            .accessibility_label(p.label)
            .disabled(p.disabled)
            .aria_expanded(open)
            .on_click(|_, _, cx| cx.stop_propagation())
            .children(p.trigger);
        let body = div()
            .id(scope.click_id(2))
            .max_w((viewport.width - px(16.)).max(px(1.)))
            .max_h((viewport.height - px(16.)).max(px(1.)))
            .overflow_y_scroll()
            .children(p.children);
        gpui_base::Popover::new(scope.click_id(0))
            .trigger(trigger)
            .open(open)
            .boundary(Bounds::new(Default::default(), viewport))
            .offset(px(4.))
            .on_open_change(move |open, _, cx| {
                if !p.disabled {
                    p.on_open_change.emit(*open, cx);
                }
            })
            .content(move |_, _, _| body)
            .into_any_element()
    }
}

/// Pick an origin for window-local floating content, in logical pixels.
#[derive(Clone, Copy)]
pub enum Origin {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Point(f32, f32),
    Pointer(f32, f32),
}

pub mod floating {
    use super::*;
    pub struct Props {
        pub origin: Origin,
        pub margin: f32,
        pub max_width: f32,
        pub stretch: bool,
        pub occlude: bool,
        pub children: Children,
    }

    pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
        let (bounds, mouse) = scope.with_context(|w, _| {
            (
                Bounds::new(Default::default(), w.viewport_size()),
                w.mouse_position(),
            )
        });
        let (corner, at) = match p.origin {
            Origin::TopLeft => (Anchor::TopLeft, bounds.origin),
            Origin::BottomRight => (Anchor::BottomRight, bounds.bottom_right()),
            Origin::TopRight => (Anchor::TopRight, bounds.top_right()),
            Origin::BottomLeft => (Anchor::BottomLeft, bounds.bottom_left()),
            Origin::Point(x, y) => (Anchor::TopLeft, point(px(x), px(y))),
            Origin::Pointer(x, y) => (Anchor::TopLeft, mouse + point(px(x), px(y))),
        };
        let margin = px(p.margin.max(0.));
        let width = (bounds.size.width - margin * 2.).clamp(px(1.), px(p.max_width.max(1.)));
        let content = div()
            .max_w(width)
            .when(p.stretch, |n| n.w(width))
            .children(p.children);
        let layer = Positioner::corner(corner, at)
            .boundary(bounds)
            .margin(margin)
            .when(p.occlude, |n| n.occlude())
            .child(content);
        div()
            .absolute()
            .size_0()
            .id(scope.click_id(0))
            .child(
                deferred(layer)
                    .with_priority(gpui_base::layer_priority(gpui_base::POPUP_PRIORITY - 1)),
            )
            .into_any_element()
    }
}

/// Start a cancellable dwell timer on pointer entry. Never retain a Children
/// value across frames; only the timer and visibility belong to the mount.
pub mod dwell {
    use super::*;
    #[derive(Default)]
    struct Session {
        pending: Option<gpui::Task<()>>,
        visible: bool,
    }
    pub struct Props {
        pub delay_ms: u32,
        pub disabled: bool,
        pub children: Children,
        pub active: Children,
    }
    pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
        let node = div().id(scope.click_id(0)).flex().children(p.children);
        if p.disabled {
            return node.into_any_element();
        }
        let id = scope.click_id(1);
        super::super::mounted(move |w, cx| {
            let session = w.use_keyed_state(id, cx, |_, _| Session::default());
            let visible = session.read(cx).visible;
            let weak = session.downgrade();
            node.when(visible, |n| n.children(p.active))
                .on_hover(move |inside, _, cx| {
                    let _ = weak.update(cx, |s, cx| {
                        s.pending = None;
                        if *inside {
                            let timer = cx
                                .background_executor()
                                .timer(std::time::Duration::from_millis(p.delay_ms.into()));
                            s.pending = Some(cx.spawn(async move |weak, cx| {
                                timer.await;
                                let _ = weak.update(cx, |s, cx| {
                                    s.visible = true;
                                    cx.notify();
                                });
                            }));
                        } else if std::mem::take(&mut s.visible) {
                            cx.notify();
                        }
                    });
                })
                .into_any_element()
        })
    }
}
