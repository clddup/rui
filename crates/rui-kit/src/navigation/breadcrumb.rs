//! The last segment represents the current location, not a destination.
use crate::{Choice, Theme, choice};
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{Role, div, prelude::*, px, rgb},
    },
};

#[derive(Clone)]
pub struct Props {
    pub label: String,
    pub items: Vec<Choice>,
    pub on_select: Callback<String>,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let colors = Theme::current();
    if let Err(message) = choice::validate(&props.label, &props.items) {
        return div()
            .text_color(rgb(colors.danger))
            .child(message)
            .into_any_element();
    }
    let count = props.items.len();
    let mut node = div()
        .id(scope.click_id(0))
        .role(Role::Navigation)
        .aria_label(props.label)
        .flex()
        .items_center()
        .gap(px(4.))
        .min_w_0()
        .text_size(px(14.))
        .text_color(rgb(colors.muted));
    for (index, item) in props.items.into_iter().enumerate() {
        if index > 0 {
            node = node.child(crate::Glyph::RIGHT.render(colors.muted));
        }
        let label = div().min_w_0().truncate().child(item.label.clone());
        if index + 1 == count {
            node = node.child(
                label
                    .id(item.id)
                    .role(Role::Label)
                    .aria_label(item.label)
                    .text_color(rgb(colors.ink)),
            );
        } else {
            let change = props.on_select.clone();
            node = node.child(
                choice::control(gpui_base::Button::new(item.id.clone()), item.disabled)
                    .disabled(item.disabled)
                    .accessibility_label(item.label)
                    .h(px(26.))
                    .px(px(5.))
                    .min_w_0()
                    .flex_shrink(1.)
                    .child(label)
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        change.emit(item.id.clone(), cx);
                    }),
            );
        }
    }
    node.into_any_element()
}
