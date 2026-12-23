//! A controlled non-modal surface. The trigger slot is the button's content.
use crate::Theme;
use rui::{
    Callback, Children,
    native::{
        Scope, View,
        gpui::{Bounds, prelude::*, px},
    },
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub trigger: Children,
    pub children: Children,
    pub open: bool,
    pub on_open_change: Callback<bool>,
    #[builder(default)]
    pub disabled: bool,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let colors = Theme::current();
    let id = scope.click_id(0);
    let trigger = super::trigger(scope, props.label, props.trigger, props.disabled)
        .aria_expanded(props.open && !props.disabled)
        // Expose Click to accessibility clients (GPUI sends down + up).
        // Popover already handles mouse down and the keyboard Confirm action.
        .on_click(|_, _, cx| cx.stop_propagation());
    let viewport = scope.with_context(|window, _| window.viewport_size());
    let body = super::surface(colors)
        .id(scope.click_id(2))
        .max_w((viewport.width - px(16.)).max(px(1.)))
        .max_h((viewport.height - px(16.)).max(px(1.)))
        .overflow_y_scroll()
        .gap(px(8.))
        .p(px(12.))
        .children(props.children);
    gpui_base::Popover::new(id)
        .trigger(trigger)
        .open(props.open && !props.disabled)
        .boundary(Bounds::new(Default::default(), viewport))
        .offset(px(4.))
        .on_open_change(move |open, _, cx| {
            if !props.disabled {
                props.on_open_change.emit(*open, cx);
            }
        })
        .content(move |_, _, _| body)
        .into_any_element()
}
