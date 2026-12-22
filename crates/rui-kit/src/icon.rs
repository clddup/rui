//! Monochrome SVG from the application asset source, never an external path.
use crate::Theme;
use rui::native::{
    Scope, View,
    gpui::{Role, div, prelude::*, px, rgb, svg},
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub path: String,
    #[builder(default = 16.)]
    pub size: f32,
    #[builder(default, setter(into))]
    pub color: Option<u32>,
    #[builder(default)]
    pub label: String,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let size = if props.size.is_finite() {
        props.size.clamp(1., 1024.)
    } else {
        16.
    };
    let color = props.color.unwrap_or_else(|| Theme::current().ink);
    let node = div()
        .size(px(size))
        .flex_shrink_0()
        .child(svg().path(props.path).size_full().text_color(rgb(color)));
    if props.label.trim().is_empty() {
        node.into_any_element()
    } else {
        node.id(scope.click_id(0))
            .role(Role::Image)
            .aria_label(props.label)
            .into_any_element()
    }
}
