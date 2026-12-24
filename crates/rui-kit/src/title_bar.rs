//! Windows client caption. Native non-client hit testing keeps Snap Layouts,
//! system-menu, drag, double-click and close-guard behavior in the platform.
use crate::Theme;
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
        (Min, "\u{e921}"),
        (Max, if maximized { "\u{e923}" } else { "\u{e922}" }),
        (Close, "\u{e8bb}"),
    ];
    // Keep the center independent of the logo and number of actions. Only
    // mark empty space and the leading artwork as draggable, never the editor.
    div()
        .flex()
        .w_full()
        .h(px(48.))
        .flex_shrink_0()
        .items_center()
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .items_center()
                .window_control_area(Drag)
                .children(props.leading),
        )
        .children(props.children)
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(div().h_full().flex_1().window_control_area(Drag))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div().flex().h(px(32.)).children(props.actions).children(
                                buttons
                                    .into_iter()
                                    .enumerate()
                                    .map(|(index, (area, glyph))| {
                                        let close = index == 2;
                                        div()
                                            .id(scope.click_id(index))
                                            .flex()
                                            .w(px(46.))
                                            .h_full()
                                            .items_center()
                                            .justify_center()
                                            .window_control_area(area)
                                            .font_family("Segoe MDL2 Assets")
                                            .text_size(px(10.))
                                            .text_color(rgb(t.ink))
                                            .hover(move |s| {
                                                if close {
                                                    s.bg(rgb(0xc42b1c)).text_color(rgb(0xffffff))
                                                } else {
                                                    s.bg(rgb(t.subtle_hover))
                                                }
                                            })
                                            .child(glyph)
                                    }),
                            ),
                        )
                        .child(div().flex_1().w_full().window_control_area(Drag)),
                ),
        )
        .into_any_element()
}
