//! Built-ins implement the same Props + render protocol as application components.
//! Interaction and accessibility belong here. Layout belongs to the caller.
use crate::Image;
use crate::runtime::{Scope, View};
use gpui::{MouseButton, Role, div, prelude::*};
use gpui_base::A11yDisabledExt as _;

pub(crate) mod click;
pub(crate) mod media;
use media::{icon, image};

rui_contract::builtins!(crate::define_controls);
pub use container as text;

pub fn container(scope: &mut Scope<'_>, props: container::Props) -> View {
    // A native transform can add focus, hover, active or drag behavior.
    let plain = props.on_click.is_some()
        && props.commands.is_none()
        && props.on_command.is_none()
        && props.on_drop_files.is_none()
        && !props.style.has_native_transform()
        && !scope.is_a11y_active();
    let (mut node, presentation) = props.style.apply_in(scope, 0, div());
    let plain = plain
        && node.style().overflow.x != Some(gpui::Overflow::Scroll)
        && node.style().overflow.y != Some(gpui::Overflow::Scroll);
    let node = node.children(props.children.into_views());
    let node = match (props.commands, props.on_command) {
        (Some(enabled), Some(handler)) => crate::command::bind(scope, node, enabled, handler),
        _ => node,
    };
    let node = node.when_some(props.on_drop_files, |node, handler| {
        node.can_drop(|value, window, cx| {
            value
                .downcast_ref::<gpui::ExternalPaths>()
                .is_some_and(|paths| {
                    !paths.paths().is_empty()
                        && paths
                            .paths()
                            .iter()
                            .all(|path| !path.as_os_str().is_empty())
                        && !crate::command::blocked(window, cx)
                })
        })
        .when_some(props.drag_over_color, |node, color| {
            node.drag_over::<gpui::ExternalPaths>(move |style, _, _, _| style.bg(gpui::rgb(color)))
        })
        .on_drop(move |paths: &gpui::ExternalPaths, _, cx| {
            handler.emit(paths.paths().to_vec(), cx);
        })
    });
    match props.on_click {
        Some(cb) if plain => presentation.wrap(click::plain(
            scope.click_id(0).into(),
            node,
            scope.pointer,
            cb,
        )),
        Some(cb) => presentation.wrap(click::native(node.id(scope.click_id(0)), scope.pointer, cb)),
        None => presentation.wrap(node),
    }
}

pub fn button(scope: &mut Scope<'_>, props: button::Props) -> View {
    let disabled = props.disabled.unwrap_or(false);
    let (node, states, presentation) =
        props
            .style
            .button_in(scope, props.on_click.is_some(), disabled);
    let node = node
        .children(props.children.into_views())
        .id(scope.click_id(0))
        .role(Role::Button)
        .when_some(props.label, |node, label| node.aria_label(label));
    let node = match states {
        Some(states) if props.on_click.is_some() || disabled => {
            states.install(scope, node, disabled)
        }
        _ => node,
    };
    // Leave the focused button in the traversal order if its own action
    // disables it. GPUI synthesizes a single click for Enter/Space on release.
    let node = match props.on_click {
        Some(cb) if !disabled => {
            return presentation.wrap(click::native(
                node.tab_index(0).a11y_disabled(false),
                scope.pointer,
                cb,
            ));
        }
        Some(_) => node.tab_index(0).tab_stop(false),
        None => node,
    };
    presentation.wrap(
        node.when(disabled, |node| {
            node.capture_any_mouse_down(|event, window, cx| {
                if event.button == MouseButton::Left {
                    window.prevent_default();
                    cx.stop_propagation();
                }
            })
        })
        .a11y_disabled(disabled),
    )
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
        placeholder_color,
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
            placeholder_color,
            disabled,
            readonly,
            on_input,
            on_submit,
        },
    )
}

pub fn scroll(scope: &mut Scope<'_>, props: scroll::Props) -> View {
    let (node, presentation) = props.style.apply_in(scope, 0, div());
    presentation.wrap(
        node.children(props.children.into_views())
            .id(scope.click_id(0))
            .overflow_y_scroll(),
    )
}
