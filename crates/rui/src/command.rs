use crate::{Callback, Command};
use gpui::{Div, KeyDownEvent, Modifiers, prelude::*};

pub(crate) fn from_key(event: &KeyDownEvent) -> Option<Command> {
    let key = &event.keystroke;
    let shift = key.modifiers.shift;
    let required = Modifiers {
        platform: cfg!(target_os = "macos"),
        control: !cfg!(target_os = "macos"),
        shift,
        ..Modifiers::none()
    };
    if event.is_held || event.prefer_character_input || key.modifiers != required {
        return None;
    }
    match (key.key.as_str(), shift) {
        ("n", false) => Some(Command::New),
        ("o", false) => Some(Command::Open),
        ("s", false) => Some(Command::Save),
        ("s" | "S", true) => Some(Command::SaveAs),
        _ => None,
    }
}

pub(crate) fn blocked(window: &gpui::Window, cx: &gpui::App) -> bool {
    crate::dialogs::is_pending(window, cx) || gpui_base::active_focus_trap(window, cx).is_some()
}

pub(crate) fn bind(
    scope: &mut crate::runtime::Scope,
    mut node: Div,
    enabled: &'static [Command],
    handler: Callback<Command>,
) -> Div {
    use crate::window::menu;
    if scope.with_context(|_, cx| cx.has_global::<menu::Installed>()) {
        if scope.is_root_element() {
            // A menu command needs a dispatch path before the first Tab. The
            // fallback is not itself a Tab stop and never replaces a real focus.
            let handle = scope.native_state(0, |_, cx| cx.focus_handle().tab_stop(false));
            node = scope.with_context(|window, cx| {
                let handle = handle.read(cx).clone();
                if window.focused(cx).is_none() && !blocked(window, cx) {
                    window.focus(&handle, cx);
                }
                node.track_focus(&handle)
            });
        }
        node = menu::bind(node, enabled, &handler);
    }
    node.on_key_down(move |event, window, cx| {
        if let Some(command) = from_key(event)
            && enabled.contains(&command)
            && !window.default_prevented()
            && !blocked(window, cx)
        {
            window.prevent_default();
            cx.stop_propagation();
            handler.emit(command, cx);
        }
    })
}
