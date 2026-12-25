//! One-based, controlled page navigation. Zero pages has no destinations.
use crate::{Glyph, Theme, choice};
use gpui_base::{Button, Pagination, PaginationItem, PaginationState};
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
    pub page: usize,
    pub pages: usize,
    pub on_change: Callback<usize>,
    #[builder(default)]
    pub disabled: bool,
}

fn button(
    state: &PaginationState,
    id: String,
    content: impl FnOnce(bool) -> View,
    label: String,
    page: Option<usize>,
) -> Button {
    let colors = Theme::current();
    let disabled = state.is_disabled() || page.is_none();
    let current = page == Some(state.current_page());
    let state = state.clone();
    choice::control(Button::new(id), disabled)
        .disabled(disabled)
        .min_w(px(28.))
        .h(px(28.))
        .px(px(6.))
        .accessibility_label(label)
        .when(current, |node| {
            node.aria_selected(true)
                .border_1()
                .border_color(rgb(colors.outline))
                .bg(rgb(colors.subtle))
        })
        .justify_center()
        .child(content(disabled))
        .when_some(page, |node, page| {
            node.on_click(move |_, w, cx| {
                cx.stop_propagation();
                state.request_page(page, w, cx);
            })
        })
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    if props.pages == 0 {
        return div().size_0().into_any_element();
    }
    let state = PaginationState::new(props.page, props.pages)
        .disabled(props.disabled)
        .on_change(move |page, _, cx| props.on_change.emit(page, cx));
    let mut node = Pagination::new(scope.click_id(0), state.clone())
        .accessibility_label(props.label)
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(4.))
        .text_color(rgb(Theme::current().muted))
        .child(button(
            &state,
            "prev".into(),
            |disabled| Glyph::LEFT.control(disabled).into_any_element(),
            "上一页".into(),
            state.previous_page(),
        ));
    let items = if props.pages == 1 {
        vec![PaginationItem::Page(1)]
    } else {
        state.items()
    };
    for item in items {
        node = match item {
            PaginationItem::Page(page) => node.child(button(
                &state,
                page.to_string(),
                |_| page.to_string().into_any_element(),
                format!("第 {page} 页"),
                Some(page),
            )),
            PaginationItem::Ellipsis(_) => node.child(Glyph::ELLIPSIS.inherited(14.)),
        };
    }
    node.child(button(
        &state,
        "next".into(),
        |disabled| Glyph::RIGHT.control(disabled).into_any_element(),
        "下一页".into(),
        state.next_page(),
    ))
    .into_any_element()
}
