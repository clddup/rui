use crate::Theme;
use rui::native::{
    Scope, View,
    gpui::{div, prelude::*, px, rgb},
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(Default, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    #[builder(default)]
    pub vertical: bool,
}

/// A decorative hairline. Only interactive splitters belong in the tab order.
pub fn render(_: &mut Scope<'_>, props: Props) -> View {
    let line = div().flex_shrink_0().bg(rgb(Theme::current().edge));
    if props.vertical {
        line.h_full().w(px(1.))
    } else {
        line.w_full().h(px(1.))
    }
    .into_any_element()
}
