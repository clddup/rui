//! Controlled on/off switch with a labelled hit target.
use crate::Theme;
use gpui_base::Switch;
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{div, prelude::*, px, rgb},
    },
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

/// Controlled binary choice. The parent supplies the next `checked` value.
#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub checked: bool,
    #[builder(default)]
    pub disabled: bool,
    pub on_change: Callback<bool>,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let colors = Theme::current();
    let color = match (props.checked, props.disabled) {
        (false, _) => colors.switch,
        (true, true) => colors.disabled,
        (true, false) => colors.accent,
    };
    let track = div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .w(px(36.))
        .h(px(20.))
        .px(px(2.))
        .when(colors.radius > 0., |node| node.rounded_full())
        .bg(rgb(color))
        .when(props.checked, |track| track.justify_end())
        .child(
            div()
                .size(px(16.))
                .when(colors.radius > 0., |node| node.rounded_full())
                .bg(rgb(if props.checked {
                    colors.switch_thumb
                } else {
                    colors.surface
                })),
        );
    let switch = Switch::new(scope.click_id(0))
        .accessibility_label(props.label.clone())
        .checked(props.checked)
        .disabled(props.disabled)
        .on_change(move |checked, _, _, cx| props.on_change.emit(checked, cx));
    crate::choice::control(switch, props.disabled)
        .child(track)
        .child(props.label)
        .into_any_element()
}
