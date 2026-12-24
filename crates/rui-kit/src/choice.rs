//! Shared single-selection contract for radio groups and tab lists.
use crate::theme;
use rui::{
    Callback, Children,
    native::{
        View,
        gpui::{MouseButton, SharedString, div, prelude::*, px, rgb},
    },
};
use std::collections::HashSet;

pub(crate) fn inert<T: Styled + InteractiveElement>(node: T, color: u32) -> T {
    node.text_color(rgb(color))
        .cursor_not_allowed()
        .capture_any_mouse_down(|event, window, cx| {
            if event.button == MouseButton::Left {
                window.prevent_default();
                cx.stop_propagation();
            }
        })
}

/// Keep disabled controls from turning a click into activation of their parent.
pub(crate) fn control<T: Styled + InteractiveElement>(node: T, disabled: bool) -> T {
    let colors = theme::Theme::current();
    let node = theme::control(node).flex().items_center().gap(px(8.));
    if disabled {
        inert(node, colors.disabled)
    } else {
        node.text_color(rgb(colors.ink))
            .cursor_pointer()
            .focus_visible(theme::ring)
            .hover(|style| style.bg(rgb(colors.subtle)))
    }
}

/// Inline choices size to the first line of their label, not a button row.
/// Keep focus and activation on the whole label without painting it on hover.
pub(crate) fn labelled<T: Styled + InteractiveElement>(node: T, disabled: bool) -> T {
    let colors = theme::Theme::current();
    let node = node
        .flex()
        .items_start()
        .gap(px(8.))
        .text_size(px(14.))
        .flex_shrink_0();
    if disabled {
        inert(node, colors.disabled)
    } else {
        node.text_color(rgb(colors.ink))
            .cursor_pointer()
            .focus_visible(theme::ring)
    }
}

/// An option's ID, not its label or index, identifies the same item after reordering.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub label: String,
    pub disabled: bool,
}

impl Choice {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Controlled single selection. An unmatched value means no item is selected.
#[derive(Clone)]
pub struct Props {
    pub label: String,
    pub items: Vec<Choice>,
    pub value: String,
    pub on_change: Callback<String>,
}

pub(crate) struct Item {
    pub key: SharedString,
    pub choice: Choice,
    pub selected: bool,
    pub position: usize,
    pub total: usize,
    pub on_change: Callback<String>,
}

pub(crate) fn validate(label: &str, items: &[Choice]) -> Result<(), String> {
    let mut keys = HashSet::with_capacity(items.len());
    for item in items {
        if !keys.insert(&item.id) {
            return Err(format!("Rui: duplicate choice ID {:?} in {label}", item.id));
        }
    }
    Ok(())
}

pub(crate) fn next_enabled(items: &[Choice], start: usize, forward: bool) -> Option<usize> {
    let len = items.len();
    (1..=len)
        .map(|step| (start + if forward { step } else { len - step }) % len)
        .find(|&index| !items[index].disabled)
}

impl Props {
    pub(crate) fn children(self, group: &SharedString, render: impl Fn(Item) -> View) -> Children {
        let total = self.items.len();
        if let Err(message) = validate(&self.label, &self.items) {
            eprintln!("{message}");
            let mut error = Children::default();
            error.push(div().child(message).into_any_element());
            return error;
        }
        let mut children = Children::with_capacity(total);
        for (index, choice) in self.items.into_iter().enumerate() {
            let item = Item {
                key: format!("{group}/choice/{}:{}", choice.id.len(), choice.id).into(),
                selected: self.value == choice.id,
                choice,
                position: index + 1,
                total,
                on_change: self.on_change.clone(),
            };
            children.push(render(item));
        }
        children
    }
}
