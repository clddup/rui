//! Single selection. Arrow keys select the next enabled choice.
pub use crate::choice::Props;
use crate::{Theme, choice::Item};
use gpui_base::{Radio, RadioGroup};
use rui::native::{
    Scope, View,
    gpui::{div, prelude::*, px, rgb},
};

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let group = scope.click_id(0);
    RadioGroup::new(group.clone())
        .aria_label(props.label.clone())
        .flex()
        .flex_col()
        .flex_shrink_0()
        .children(props.children(&group, radio))
        .into_any_element()
}

fn radio(item: Item) -> View {
    let choice = item.choice;
    let mark = super::indicator(item.selected, choice.disabled)
        .rounded_full()
        .when(item.selected, |node| {
            node.child(
                div()
                    .size(px(6.))
                    .rounded_full()
                    .bg(rgb(Theme::current().on_accent)),
            )
        });
    let radio = Radio::new(item.key)
        .accessibility_label(choice.label.clone())
        .set_position(item.position, item.total)
        .checked(item.selected)
        .disabled(choice.disabled)
        .on_change(move |checked, _, _, cx| {
            if checked {
                item.on_change.emit(choice.id.clone(), cx);
            }
        });
    crate::choice::control(radio, choice.disabled)
        .child(mark)
        .child(choice.label)
        .into_any_element()
}
