//! Single-line text with a stable accessibility identity. Visual truncation
//! must not truncate the value exposed by GPUI's Text element.
use rui::native::{
    Scope, View,
    gpui::{self, div, prelude::*},
};

pub struct Props {
    pub text: String,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let line = div().min_w_0().truncate();
    if props.text.trim().is_empty() {
        return line.into_any_element();
    }
    line.child(gpui::text!(id = scope.click_id(0), props.text))
        .into_any_element()
}
