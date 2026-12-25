//! Controlled checkbox. Clicking the label also toggles the control.
use crate::Theme;
use gpui_base::{Checkbox, CheckboxState};
use rui::{
    Callback,
    motion::{Spring, spring},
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
    let filled = state != CheckboxState::Unchecked;
    // Keep only the last glyph while fading out, never the logical checked state.
    let glyph = scope.native_state(0, |_, _| std::cell::Cell::new(false));
    let id = scope.motion_id(0);
    let (mixed, alpha) = scope.with_context(|window, cx| {
        if filled {
            glyph.read(cx).set(props.indeterminate);
        }
        let alpha = spring(
            id,
            if filled { 1.0_f32 } else { 0. },
            Spring::new(std::time::Duration::from_millis(180)).with_travel(!props.disabled),
            window,
            cx,
        );
        (glyph.read(cx).get(), alpha.clamp(0., 1.))
    });
    let mark = super::indicator(filled, props.disabled)
        .rounded(px(colors.radius.min(4.)))
        .when(alpha > 0., |mark| {
            let glyph = if mixed {
                crate::Glyph::MINUS
            } else {
                crate::Glyph::CHECK
            };
            mark.child(
                div()
                    .opacity(alpha)
                    .text_color(rgb(colors.on_accent))
                    .child(glyph.inherited(14.)),
            )
        });
    let checkbox = Checkbox::new(scope.click_id(0))
        .accessibility_label(props.label.clone())
        .state(state)
        .disabled(props.disabled)
        .on_change(move |state, _, _, cx| {
            props.on_change.emit(state == CheckboxState::Checked, cx)
        });
    // Center the 16px indicator on the first 14px × 1.25 line, including
    // when the label wraps. Leave subpixel alignment to the renderer.
    crate::choice::labelled(checkbox, props.disabled)
        .child(mark.mt(px((14. * 1.25 - 16.) / 2.)))
        .child(
            div()
                .min_w_0()
                .line_height(px(14. * 1.25))
                .child(props.label),
        )
        .into_any_element()
}
