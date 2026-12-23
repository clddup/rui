pub mod date_picker;
pub mod dialog;
mod menu;
pub use menu::{context as ContextMenu, dropdown as DropdownMenu};
pub mod popover;
pub mod select;
pub mod tooltip;

pub use dialog as Dialog;
pub use popover as Popover;
pub use select as Select;
pub use tooltip as Tooltip;

use crate::{Theme, choice};
use rui::{
    Children,
    native::{
        Scope,
        gpui::{Div, div, prelude::*, px, rgb},
    },
};

fn trigger(
    scope: &Scope<'_>,
    label: String,
    content: Children,
    disabled: bool,
) -> gpui_base::Button {
    let colors = Theme::current();
    choice::control(gpui_base::Button::new(scope.click_id(1)), disabled)
        .accessibility_label(label)
        .disabled(disabled)
        .px(px(10.))
        .border_1()
        .border_color(rgb(colors.edge))
        .styles(|styles| styles.selected(|style| style.bg(rgb(colors.subtle))))
        .children(content)
}

fn surface(colors: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .bg(rgb(colors.surface))
        .text_color(rgb(colors.ink))
        .border_1()
        .border_color(rgb(colors.outline))
        .rounded(px(colors.radius_lg))
        .shadow_md()
}
