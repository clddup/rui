//! Determinate progress, expressed as a percentage (0–100).
use crate::Theme;
use gpui_base::Progress;
use rui::native::{
    Scope, View,
    gpui::{div, prelude::*, px, relative, rgb},
};

#[derive(Clone)]
pub struct Props {
    pub label: String,
    pub value: f32,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let colors = Theme::current();
    let percent = if props.value.is_nan() {
        0.
    } else {
        props.value.clamp(0., 100.)
    };
    Progress::new(scope.click_id(0))
        .accessibility_label(props.label)
        .value(percent)
        .w_full()
        .h(px(8.))
        .flex_shrink_0()
        .rounded_full()
        .bg(rgb(colors.edge))
        .child(
            div()
                .h_full()
                .w(relative(percent / 100.))
                .rounded_full()
                .bg(rgb(colors.accent)),
        )
        .into_any_element()
}
