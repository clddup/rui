//! Shared definitions for native menus. Only document commands need a focus path.
use super::{Lifecycle, desktop, tray};
use crate::{Callback, Command};
use gpui::{Action, App, Div, InteractiveElement, Window, WindowId};
use std::{collections::HashMap, io};

gpui::actions!(rui, [New, Open, Save, SaveAs, Hide, Quit, Show]);

#[derive(Clone, PartialEq, Action)]
#[action(no_json, no_register)]
struct Invoke {
    id: String,
}

#[derive(Clone, PartialEq, Action)]
#[action(no_json, no_register)]
struct Disabled;

/// A native desktop menu. The first menu is the application menu on macOS.
#[derive(Clone)]
pub struct Menu {
    pub(super) label: String,
    pub(super) items: Vec<MenuItem>,
}

impl Menu {
    pub const fn supported() -> bool {
        cfg!(target_os = "macos")
    }

    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            items: Vec::new(),
        }
    }

    pub fn items(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    fn native(self, disabled: bool) -> gpui::Menu {
        gpui::Menu::new(self.label)
            .disabled(disabled)
            .items(self.items.into_iter().map(|item| item.native(disabled)))
    }
}

#[derive(Clone)]
pub(super) enum Kind {
    Command(Command),
    Action(String),
    Show,
    Hide,
    Quit,
    Separator,
    Submenu(Vec<MenuItem>),
}

/// An item may be cloned for the menu bar, Dock and tray. Tray actions must
/// not depend on a focused window, so `command` is not accepted there.
#[derive(Clone)]
pub struct MenuItem {
    pub(super) label: String,
    pub(super) kind: Kind,
    pub(super) checked: bool,
    pub(super) disabled: bool,
}

impl MenuItem {
    fn new(label: impl Into<String>, kind: Kind) -> Self {
        Self {
            label: label.into(),
            kind,
            checked: false,
            disabled: false,
        }
    }
    pub fn command(label: impl Into<String>, command: Command) -> Self {
        Self::new(label, Kind::Command(command))
    }
    /// Dispatch a business ID to `Application::on_action`, even with no active window.
    pub fn action(label: impl Into<String>, id: impl Into<String>) -> Self {
        Self::new(label, Kind::Action(id.into()))
    }
    pub fn separator() -> Self {
        Self::new("", Kind::Separator)
    }
    pub fn submenu(menu: Menu) -> Self {
        Self::new(menu.label, Kind::Submenu(menu.items))
    }
    pub fn show(label: impl Into<String>) -> Self {
        Self::new(label, Kind::Show)
    }
    pub fn hide(label: impl Into<String>) -> Self {
        Self::new(label, Kind::Hide)
    }
    /// Quit only if startup and pending opens have finished and all guards allow it.
    pub fn quit(label: impl Into<String>) -> Self {
        Self::new(label, Kind::Quit)
    }
    pub fn checked(mut self, value: bool) -> Self {
        self.checked = value;
        self
    }
    pub fn disabled(mut self, value: bool) -> Self {
        self.disabled = value;
        self
    }

    fn native(self, parent_disabled: bool) -> gpui::MenuItem {
        let disabled = self.disabled || parent_disabled;
        let action: Box<dyn Action> = match self.kind {
            Kind::Separator => return gpui::MenuItem::separator(),
            Kind::Submenu(items) => {
                return gpui::MenuItem::submenu(
                    Menu {
                        label: self.label,
                        items,
                    }
                    .native(disabled),
                );
            }
            // AppKit revalidates by action type and can override setEnabled(false).
            // Never attach a live handler to an explicitly disabled item.
            _ if disabled => Box::new(Disabled),
            Kind::Command(cmd) => action(cmd).boxed_clone(),
            Kind::Action(id) => Box::new(Invoke { id }),
            Kind::Show => Box::new(Show),
            Kind::Hide => Box::new(Hide),
            Kind::Quit => Box::new(Quit),
        };
        gpui::MenuItem::Action {
            name: self.label.into(),
            action,
            os_action: None,
            checked: self.checked,
            disabled,
        }
    }
}

pub(super) fn valid_label(s: &str) -> bool {
    !s.trim().is_empty() && !s.chars().any(char::is_control)
}

pub(super) fn validate(items: &[MenuItem], tray: bool, handler: bool) -> io::Result<()> {
    for item in items {
        let error = match &item.kind {
            Kind::Separator => continue,
            _ if !valid_label(&item.label) => "expected a nonempty single-line menu label",
            Kind::Command(_) if tray => {
                "tray menus require application actions, not focused commands"
            }
            Kind::Action(id) if !valid_label(id) => "expected a nonempty single-line action ID",
            Kind::Action(_) if !handler => "MenuItem::action requires Application::on_action",
            Kind::Submenu(children) => {
                validate(children, tray, handler)?;
                continue;
            }
            _ => continue,
        };
        return Err(io::Error::new(io::ErrorKind::InvalidInput, error));
    }
    Ok(())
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

pub(crate) fn install(cx: &mut App, menus: Vec<Menu>, dock: Vec<MenuItem>) {
    if menus.is_empty() && dock.is_empty() {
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
    cx.on_action(|_: &Show, cx| cx.defer(tray::show));
    cx.on_action(|action: &Invoke, cx| desktop::dispatch(cx, &action.id));
    if !menus.is_empty() {
        cx.set_menus(menus.into_iter().map(|menu| menu.native(false)));
    }
    if !dock.is_empty() {
        cx.set_dock_menu(dock.into_iter().map(|item| item.native(false)).collect());
    }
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
