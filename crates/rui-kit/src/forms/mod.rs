pub mod checkbox;
pub mod combobox;
mod editor;
pub mod number_input;
mod numeric;
pub mod radio_group;
pub mod slider;
pub mod switch;

use crate::{Theme, theme};
use rui::native::gpui::{Div, div, prelude::*, px, rgb};

// A named GPUI text element exposes its complete value to accessibility.
// Unlike the single-line Kit Label, it inherits wrapping from its parent.
pub(crate) mod field_text {
    use rui::native::{
        Scope, View,
        gpui::{self, IntoElement},
    };

    pub struct Props {
        pub text: String,
    }

    pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
        gpui::text!(id = scope.click_id(0), props.text).into_any_element()
    }
}

pub(crate) fn field_class(disabled: bool, invalid: bool) -> &'static str {
    if disabled {
        "kit-inert"
    } else if invalid {
        "kit-invalid"
    } else {
        "kit-field"
    }
}

pub(crate) fn placeholder_color(disabled: bool) -> u32 {
    let theme = Theme::current();
    if disabled {
        theme.disabled
    } else {
        theme.muted
    }
}

pub(crate) fn field(node: Div) -> Div {
    let colors = Theme::current();
    node.bg(rgb(colors.surface))
        .text_color(rgb(colors.ink))
        .border_1()
        .border_color(rgb(colors.input_border))
        .focus(|style| theme::ring(style).border_color(rgb(colors.ring_color)))
        .hover(|style| style.border_color(rgb(colors.ring_color)))
}

pub(crate) fn invalid(node: Div) -> Div {
    let t = Theme::current();
    node.bg(rgb(t.surface))
        .text_color(rgb(t.ink))
        .border_1()
        .border_color(rgb(t.danger))
        .focus(theme::ring)
}

pub(crate) fn inert(node: Div) -> Div {
    let t = Theme::current();
    node.bg(rgb(t.disabled_surface))
        .text_color(rgb(t.disabled))
        .border_1()
        .border_color(rgb(t.outline))
        .cursor_not_allowed()
}

fn indicator(checked: bool, disabled: bool) -> Div {
    let colors = Theme::current();
    let color = if disabled {
        colors.disabled
    } else {
        colors.accent
    };
    div()
        .size(px(16.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(colors.radius * 0.5))
        .border_1()
        .border_color(rgb(if checked { color } else { colors.muted }))
        .bg(rgb(if checked { color } else { colors.surface }))
}
