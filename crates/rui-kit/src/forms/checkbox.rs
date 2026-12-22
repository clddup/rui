//! Controlled checkbox. Clicking the label also toggles the control.
use crate::Theme;
use gpui_base::{Checkbox, CheckboxState};
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{div, prelude::*, px, rgb},
    },
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub checked: bool,
    /// Overrides `checked`. Activation requests `true`; the parent supplies both flags.
    #[builder(default)]
    pub indeterminate: bool,
    #[builder(default)]
    pub disabled: bool,
    pub on_change: Callback<bool>,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let colors = Theme::current();
    let state = if props.indeterminate {
        CheckboxState::Indeterminate
    } else if props.checked {
        CheckboxState::Checked
    } else {
        CheckboxState::Unchecked
    };
    let mark = super::indicator(state != CheckboxState::Unchecked, props.disabled)
        .rounded(px(colors.radius.min(4.)));
    let mark = match state {
        CheckboxState::Unchecked => mark,
        CheckboxState::Checked => mark
            .text_color(rgb(colors.on_accent))
            .text_size(px(12.))
            .child("✓"),
        CheckboxState::Indeterminate => {
            mark.child(div().w(px(10.)).h(px(2.)).bg(rgb(colors.on_accent)))
        }
    };
    let checkbox = Checkbox::new(scope.click_id(0))
        .accessibility_label(props.label.clone())
        .state(state)
        .disabled(props.disabled)
        .on_change(move |state, _, _, cx| {
            props.on_change.emit(state == CheckboxState::Checked, cx)
        });
    crate::choice::control(checkbox, props.disabled)
        .child(mark)
        .child(props.label)
        .into_any_element()
}
