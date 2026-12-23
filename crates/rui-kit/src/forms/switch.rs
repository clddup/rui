//! Controlled on/off switch with a labelled hit target.
use crate::Theme;
use gpui_base::Switch;
use rui::{
    Callback,
    motion::{Spring, spring},
    native::{
        Scope, View,
        gpui::{div, prelude::*, px, rgb},
    },
};
use std::time::Duration;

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
    let id = scope.click_id(0);
    // Retarget the same spring on reversal. The model, not a click, owns the
    // destination. Even when disabled, visit the spring to settle its state.
    let offset = scope.with_context(|window, cx| {
        spring(
            (id.clone(), "thumb"),
            px(if props.checked { 16. } else { 0. }),
            Spring::new(Duration::from_millis(280))
                .with_damping(0.85)
                .with_epsilon(0.1)
                .with_travel(!props.disabled),
            window,
            cx,
        )
    });
    let mut color = rgb(if props.checked {
        colors.accent
    } else {
        colors.switch
    });
    if props.disabled {
        color.a = 0.5;
    }
    let track = div()
        .flex()
        .items_center()
        .flex_shrink_0()
        .w(px(36.))
        .h(px(20.))
        .border_1()
        .border_color(rui::native::gpui::transparent_black())
        .p(px(1.))
        .when(colors.radius > 0., |node| node.rounded_full())
        .bg(color)
        .child(
            div()
                .relative()
                .left(offset)
                .size(px(16.))
                .when(colors.radius > 0., |node| node.rounded_full())
                .bg(rgb(colors.switch_thumb)),
        );
    let switch = Switch::new(id)
        .accessibility_label(props.label.clone())
        .checked(props.checked)
        .disabled(props.disabled)
        .on_change(move |checked, _, _, cx| props.on_change.emit(checked, cx));
    crate::choice::labelled(switch, props.disabled)
        .child(track)
        .child(div().min_w_0().line_height(px(20.)).child(props.label))
        .into_any_element()
}
