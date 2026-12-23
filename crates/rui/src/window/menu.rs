//! Application menus reuse the focused command path; they never simulate keys.
use super::{Lifecycle, tray};
use crate::{Callback, Command};
use gpui::{Action, App, Div, InteractiveElement, Window, WindowId};
use std::collections::HashMap;

gpui::actions!(rui, [New, Open, Save, SaveAs, Hide, Quit]);

/// A native desktop menu. The first menu is the application menu on macOS.
pub struct Menu(gpui::Menu);

impl Menu {
    /// Only opt in on backends with a native application menu implementation.
    pub const fn supported() -> bool {
        cfg!(target_os = "macos")
    }

    pub fn new(label: impl Into<String>) -> Self {
        Self(gpui::Menu::new(label.into()))
    }

    pub fn items(self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        Self(self.0.items(items.into_iter().map(|item| item.0)))
    }
}

/// A native command, application action, separator, or nested menu.
pub struct MenuItem(gpui::MenuItem);

impl MenuItem {
    pub fn command(label: impl Into<String>, command: Command) -> Self {
        Self(gpui::MenuItem::Action {
            name: label.into().into(),
            action: action(command).boxed_clone(),
            os_action: None,
            checked: false,
            disabled: false,
        })
    }

    pub fn separator() -> Self {
        Self(gpui::MenuItem::separator())
    }

    pub fn submenu(menu: Menu) -> Self {
        Self(gpui::MenuItem::submenu(menu.0))
    }

    /// Hide the application without closing any of its windows.
    pub fn hide(label: impl Into<String>) -> Self {
        Self(gpui::MenuItem::action(label.into(), Hide))
    }

    /// Quit only if startup and pending opens have finished and all guards allow it.
    pub fn quit(label: impl Into<String>) -> Self {
        Self(gpui::MenuItem::action(label.into(), Quit))
    }
}

// Availability is checked by Action type, not payload. One parameterized action
// would incorrectly enable Save whenever any other command is available.
pub(crate) fn action(command: Command) -> &'static dyn Action {
    match command {
        Command::New => &New,
        Command::Open => &Open,
        Command::Save => &Save,
        Command::SaveAs => &SaveAs,
        _ => &gpui::NoAction,
    }
}

type Composition = Box<dyn Fn(&Window, &App) -> bool>;

#[derive(Default)]
pub(crate) struct Installed {
    editors: HashMap<WindowId, Composition>,
}
impl gpui::Global for Installed {}

pub(crate) fn install(cx: &mut App, menus: Vec<Menu>) {
    if menus.is_empty() {
        return;
    }
    cx.set_global(Installed::default());
    cx.on_window_closed(|cx, id| {
        let installed = cx.global_mut::<Installed>();
        installed.editors.remove(&id);
    })
    .detach();
    cx.on_action(|_: &Hide, cx| tray::hide(cx));
    cx.on_action(|_: &Quit, cx| Lifecycle::request_quit(cx));
    cx.set_menus(menus.into_iter().map(|menu| menu.0));
}

pub(crate) fn focused_editor(window: &Window, cx: &mut App, composing: Composition) {
    cx.global_mut::<Installed>()
        .editors
        .insert(window.window_handle().window_id(), composing);
}

pub(crate) fn bind(mut node: Div, enabled: &[Command], handler: &Callback<Command>) -> Div {
    for &command in enabled {
        let handler = handler.clone();
        node = node.on_boxed_action(action(command), move |_, window, cx| {
            if crate::command::blocked(window, cx)
                || cx
                    .global::<Installed>()
                    .editors
                    .get(&window.window_handle().window_id())
                    .is_some_and(|check| check(window, cx))
            {
                return;
            }
            handler.emit(command, cx);
        });
    }
    node
}

#[cfg(test)]
mod tests;
