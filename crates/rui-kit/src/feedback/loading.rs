use crate::{Theme, actions};
use rui::native::{
    Scope, View,
    gpui::{div, prelude::*, px, rgb},
};

#[derive(Clone)]
pub struct Props {
    pub label: String,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    gpui_base::Progress::new(scope.click_id(0))
        .indeterminate(true)
        .accessibility_label(props.label.clone())
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .text_color(rgb(Theme::current().muted))
        .child(
            div()
                .relative()
                .size(px(16.))
                .flex_none()
                .child(actions::activity(div())),
        )
        .child(props.label)
        .into_any_element()
}
