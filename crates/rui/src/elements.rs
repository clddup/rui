//! Built-ins implement the same Props + render protocol as application components.
//! Interaction and accessibility belong here. Layout belongs to the caller.
use crate::runtime::{Scope, View, listener};
use gpui::{MouseButton, Role, div, prelude::*};
use gpui_base::A11yDisabledExt as _;

rui_contract::builtins!(crate::define_controls);
pub use container as text;

pub fn container(scope: &mut Scope<'_>, props: container::Props) -> View {
    let node = props.style.apply(div()).children(props.children);
    match props.on_click {
        Some(cb) => node
            .id(scope.click_id(0))
            .on_click(listener(cb))
            .into_any_element(),
        None => node.into_any_element(),
    }
}

pub fn button(scope: &mut Scope<'_>, props: button::Props) -> View {
    let disabled = props.disabled.unwrap_or(false);
    let node = props
        .style
        .apply(div())
        .children(props.children)
        .id(scope.click_id(0))
        .role(Role::Button)
        .when_some(props.label, |node, label| node.aria_label(label));
    // Leave the focused button in the traversal order if its own action
    // disables it. GPUI synthesizes a single click for Enter/Space on release.
    let node = match props.on_click {
        Some(cb) if !disabled => node.tab_index(0).on_click(listener(cb)),
        Some(_) => node.tab_index(0).tab_stop(false),
        None => node,
    };
    node.when(disabled, |node| {
        node.capture_any_mouse_down(|event, window, cx| {
            if event.button == MouseButton::Left {
                window.prevent_default();
                cx.stop_propagation();
            }
        })
    })
    .a11y_disabled(disabled)
    .into_any_element()
}

pub fn input(scope: &mut Scope<'_>, props: input::Props) -> View {
    scope.input::<gpui_base::input::InputMode>(0, props)
}

pub fn textarea(scope: &mut Scope<'_>, props: textarea::Props) -> View {
    let textarea::Props {
        style,
        value,
        label,
        placeholder,
        disabled,
        readonly,
        on_input,
        on_submit,
    } = props;
    scope.input::<gpui_base::input::TextareaMode>(
        0,
        input::Props {
            style,
            value,
            label,
            placeholder,
            disabled,
            readonly,
            on_input,
            on_submit,
        },
    )
}

pub fn scroll(scope: &mut Scope<'_>, props: scroll::Props) -> View {
    props
        .style
        .apply(div())
        .children(props.children)
        .id(scope.click_id(0))
        .overflow_y_scroll()
        .into_any_element()
}
