use crate::Theme;
use rui::native::{
    Scope, View,
    gpui::{div, prelude::*, px, rgb},
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    #[builder(default = 16.)]
    pub height: f32,
    #[builder(default, setter(into))]
    pub width: Option<f32>,
}

pub fn render(_: &mut Scope<'_>, props: Props) -> View {
    let colors = Theme::current();
    let height = if props.height.is_finite() {
        props.height.clamp(1., 4096.)
    } else {
        16.
    };
    div()
        .w_full()
        .max_w_full()
        .h(px(height))
        .rounded(px(colors.radius))
        .flex_shrink_0()
        .when_some(props.width.filter(|w| w.is_finite()), |node, width| {
            node.w(px(width.clamp(1., 4096.)))
        })
        .bg(rgb(colors.edge))
        .into_any_element()
}
