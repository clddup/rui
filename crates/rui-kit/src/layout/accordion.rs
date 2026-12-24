//! A named group of controlled sections. The owner decides which may open together.
use crate::{Arrow, Theme, choice};
use gpui_base::{Accordion, AccordionHeader, AccordionItem, AccordionPanel, AccordionTrigger};
use rui::{
    Callback, Children,
    native::{
        Scope, View,
        gpui::{div, prelude::*, px, rgb},
    },
};

pub struct Props {
    pub label: String,
    pub children: Children,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    Accordion::new(scope.click_id(0))
        .aria_label(props.label)
        .flex()
        .flex_col()
        .min_w_0()
        .gap(px(4.))
        .children(props.children)
        .into_any_element()
}

pub mod item {
    use super::*;

    #[doc(hidden)]
    pub use rui::native::builder_props as Props;

    #[derive(rui::native::typed_builder::TypedBuilder)]
    #[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
    pub struct Props {
        pub label: String,
        pub open: bool,
        pub on_open_change: Callback<bool>,
        pub children: Children,
        /// Locks only the header. The owner still controls panel visibility.
        #[builder(default)]
        pub disabled: bool,
    }

    pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
        let colors = Theme::current();
        let arrow = if props.open {
            Arrow::Down
        } else {
            Arrow::Right
        };
        let trigger = choice::control(AccordionTrigger::new(scope.click_id(0)), props.disabled)
            .aria_label(props.label.clone())
            .tab_index(0)
            .tab_stop(!props.disabled)
            .px(px(10.))
            .w_full()
            .child(arrow.control(props.disabled))
            .child(div().min_w_0().truncate().child(props.label))
            .on_change(move |open, _, _, cx| {
                cx.stop_propagation();
                props.on_open_change.emit(open, cx);
            });
        let header = AccordionHeader::new(trigger).id(scope.click_id(1));
        let panel = AccordionPanel::new()
            .id(scope.click_id(2))
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(10.))
            .bg(rgb(colors.panel))
            .rounded(px(colors.radius_lg))
            .text_color(rgb(colors.ink))
            .children(props.children);
        AccordionItem::new()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .open(props.open)
            .disabled(props.disabled)
            .header(header)
            .panel(panel)
            .into_any_element()
    }
}
