//! One window-local notification. The owner controls its lifetime.
use crate::{Theme, choice};
use gpui_base::{Button, Positioner, Toast};
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{Anchor, Bounds, deferred, div, prelude::*, px, rgb},
    },
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub open: bool,
    pub message: String,
    pub on_dismiss: Callback,
    #[builder(default = "关闭通知".into())]
    pub dismiss_label: String,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let root = div().id(scope.click_id(0)).absolute().size_0();
    if !props.open {
        return root.into_any_element();
    }
    let bounds = scope.with_context(|w, _| Bounds::new(Default::default(), w.viewport_size()));
    let colors = Theme::current();
    let close = choice::control(Button::new("dismiss"), false)
        .accessibility_label(props.dismiss_label)
        .size(px(24.))
        .justify_center()
        .child(crate::Glyph::CLOSE.inherited(14.))
        .capture_any_mouse_down(|_, window, _| window.prevent_default())
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            props.on_dismiss.emit((), cx);
        });
    let notice = Toast::new("notification")
        .aria_label(props.message.clone())
        .flex()
        .items_center()
        .gap(px(12.))
        .pl(px(14.))
        .pr(px(8.))
        .py(px(8.))
        .w((bounds.size.width - px(32.)).clamp(px(1.), px(344.)))
        .bg(rgb(colors.surface))
        .text_color(rgb(colors.ink))
        .text_size(px(14.))
        .rounded(px(colors.radius_lg))
        .shadow_md()
        .border_1()
        .border_color(rgb(colors.outline))
        .child(div().flex_1().min_w_0().child(props.message))
        .child(close);
    let position = Positioner::corner(Anchor::BottomRight, bounds.bottom_right())
        .boundary(bounds)
        .margin(px(16.))
        .occlude()
        .child(notice);
    root.child(
        deferred(position).with_priority(gpui_base::layer_priority(gpui_base::POPUP_PRIORITY - 1)),
    )
    .into_any_element()
}
