//! Shared field surface for the native composite controls. The core owns the
//! editor lifetime, model reconciliation, IME and document command guards.
use crate::{Theme, theme};
use gpui_base::input::InputState;
use rui::{
    Callback, Styles,
    elements::input,
    native::{
        Scope, View,
        gpui::{Entity, div, prelude::*, px},
    },
};

pub(super) struct Editor {
    pub label: String,
    pub value: String,
    pub placeholder: Option<String>,
    pub disabled: bool,
    pub readonly: bool,
    pub edit: Callback<String>,
    pub submit: Callback,
    pub blur: Callback,
}

impl Editor {
    pub fn mount(self, scope: &mut Scope<'_>) -> (View, Option<Entity<InputState>>) {
        let props = input::Props {
            style: Styles::default().native(|node| {
                node.w_full()
                    .min_w_0()
                    .h(px(24.))
                    .px(px(8.))
                    .text_size(px(14.))
            }),
            label: Some(self.label),
            value: self.value,
            placeholder: self.placeholder,
            placeholder_color: Some(super::placeholder_color(self.disabled)),
            disabled: Some(self.disabled),
            readonly: Some(self.readonly),
            on_input: self.edit,
            on_submit: Some(self.submit),
        };
        scope.single_line_editor(0, props, self.blur)
    }
}

pub(super) fn frame(disabled: bool, focused: bool) -> rui::native::gpui::Div {
    let node = theme::control(div())
        .flex()
        .items_center()
        .w_full()
        .min_w_0()
        .overflow_hidden();
    if disabled {
        super::inert(node)
    } else {
        let ring = Theme::current().ring_color;
        super::field(node).when(focused, |node| {
            node.border_color(rui::native::gpui::rgb(ring))
        })
    }
}
