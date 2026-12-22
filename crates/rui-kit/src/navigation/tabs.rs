//! Horizontal tab list. Arrows move focus; activation requests a change.
pub use crate::choice::Props;
use crate::{Theme, choice::Item};
use gpui_base::{Tab, Tabs};
use rui::native::{
    Scope, View,
    gpui::{prelude::*, px, rgb},
};

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let group = scope.click_id(0);
    let colors = Theme::current();
    Tabs::new(group.clone())
        .bg(rgb(colors.tab_bar))
        .rounded(px(colors.radius))
        .aria_label(props.label.clone())
        .flex()
        .flex_row()
        .gap(px(4.))
        .flex_shrink_0()
        .children(props.children(&group, tab))
        .into_any_element()
}

fn tab(item: Item) -> View {
    let colors = Theme::current();
    let choice = item.choice;
    let tab = Tab::new(item.key)
        .accessibility_label(choice.label.clone())
        .set_position(item.position, item.total)
        .selected(item.selected)
        .disabled(choice.disabled)
        .on_click(move |_, _, cx| {
            if !item.selected {
                item.on_change.emit(choice.id.clone(), cx);
            }
        });
    crate::choice::control(tab, choice.disabled)
        .px(px(12.))
        .text_color(rgb(if choice.disabled {
            colors.disabled
        } else if item.selected {
            colors.tab_active_foreground
        } else {
            colors.tab_foreground
        }))
        .when(item.selected, |node| {
            node.bg(rgb(colors.tab_active))
                .border_b_2()
                .border_color(rgb(if choice.disabled {
                    colors.disabled
                } else {
                    colors.accent
                }))
        })
        .child(choice.label)
        .into_any_element()
}
