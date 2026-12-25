//! Windows client caption. Native non-client hit testing keeps Snap Layouts,
//! system-menu, drag, double-click and close-guard behavior in the platform.
use crate::{Glyph, Theme};
use rui::{
    Children,
    native::{
        Scope, View,
        gpui::{WindowControlArea, div, prelude::*, px, rgb},
    },
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    #[builder(default)]
    pub leading: Children,
    #[builder(default)]
    pub children: Children,
    #[builder(default)]
    pub actions: Children,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    use WindowControlArea::{Close, Drag, Max, Min};
    let t = Theme::current();
    let maximized = scope.with_context(|window, _| window.is_maximized());
    let buttons = [
        (Min, Glyph::MINUS),
        (
            Max,
            if maximized {
                Glyph::RESTORE
            } else {
                Glyph::MAXIMIZE
            },
        ),
        (Close, Glyph::CLOSE),
    ];
    let controls = buttons
        .into_iter()
        .enumerate()
        .map(|(index, (area, glyph))| {
            let close = matches!(area, Close);
            div()
                .id(scope.click_id(index))
                .debug_selector(|| format!("caption-control-{index}"))
                .flex()
                .w(px(46.))
                .flex_shrink_0()
                .h_full()
                .items_center()
                .justify_center()
                .window_control_area(area)
                .text_color(rgb(t.ink))
                .hover(move |s| {
                    if close {
                        s.bg(rgb(0xc42b1c)).text_color(rgb(0xffffff))
                    } else {
                        s.bg(rgb(t.subtle_hover))
                    }
                })
                .child(glyph.inherited(14.))
        });

    // Give up action space before shrinking the caption buttons. Even if
    // the bar itself is narrower than all three, keep Close at its right edge.
    let buttons = div()
        .flex()
        .h(px(32.))
        .justify_end()
        .child(
            div()
                .flex()
                .h_full()
                .min_w_0()
                .overflow_hidden()
                .children(props.actions),
        )
        .children(controls);

    // Equal flex sides center the middle slot while there is room. Leave
    // the right side's intrinsic minimum intact, capped at the bar width.
    // Clip each slot separately so oversized children cannot steal clicks.
    div()
        .flex()
        .w_full()
        .h(px(48.))
        .flex_shrink_0()
        .overflow_hidden()
        .items_center()
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .overflow_hidden()
                .window_control_area(Drag)
                .children(props.leading),
        )
        .child(
            div()
                .flex()
                .h_full()
                .items_center()
                .min_w_0()
                .overflow_hidden()
                .children(props.children),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .max_w_full()
                .h_full()
                .child(div().h_full().flex_1().window_control_area(Drag))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w_0()
                        .max_w_full()
                        .child(buttons)
                        .child(div().flex_1().w_full().window_control_area(Drag)),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests;
