//! Text-only hint. The trigger belongs to this frame; the delayed view does not.
use crate::Theme;
use rui::{
    Children,
    native::{
        Scope, View,
        gpui::{Context, Render, Role, Window, div, prelude::*, px, rgb},
    },
};
use std::time::Duration;

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub text: String,
    pub children: Children,
    #[builder(default = 500)]
    pub delay_ms: u32,
    #[builder(default)]
    pub disabled: bool,
}

struct Hint {
    text: String,
    colors: Theme,
}

impl Render for Hint {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("hint")
            .role(Role::Tooltip)
            .aria_label(self.text.clone())
            .max_w((window.viewport_size().width - px(16.)).clamp(px(1.), px(320.)))
            .px(px(8.))
            .py(px(5.))
            .text_size(px(12.))
            .bg(rgb(self.colors.ink))
            .text_color(rgb(self.colors.surface))
            .rounded(px(self.colors.radius))
            .shadow_sm()
            .child(self.text.clone())
    }
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let colors = Theme::current();
    let node = div().id(scope.click_id(0)).flex().children(props.children);
    if props.disabled || props.text.trim().is_empty() {
        return node.into_any_element();
    }
    // GPUI holds the view across frames (also while the delay is pending).
    // Keep that view current without putting the trigger's Children in state.
    let hint = scope.native_state(0, |_, _| Hint {
        text: props.text.clone(),
        colors,
    });
    scope.with_context(|_, cx| {
        hint.update(cx, |hint, cx| {
            if hint.text != props.text || hint.colors != colors {
                *hint = Hint {
                    text: props.text,
                    colors,
                };
                cx.notify();
            }
        });
    });
    node.tooltip_show_delay(Duration::from_millis(props.delay_ms.into()))
        .tooltip(move |_, _| hint.clone().into())
        .into_any_element()
}
