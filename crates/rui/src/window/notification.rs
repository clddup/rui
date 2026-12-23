//! Best-effort system notifications. No service is registered by default.
use super::{Application, Desktop, Lifecycle, desktop, menu::valid_label};
use crate::Task;
use gpui::{App, SystemNotification, SystemNotificationAction};
use std::{io, rc::Rc};

/// Package identity for opt-in desktop services. See [`crate::app_identity!`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppIdentity {
    pub identifier: &'static str,
    pub name: &'static str,
}
pub(super) struct Service {
    pub(super) identity: AppIdentity,
    responses: bool,
    #[cfg(target_os = "macos")]
    missing_bundle: bool,
}
impl gpui::Global for Service {}

impl Service {
    fn ensure_available(&self) -> io::Result<()> {
        #[cfg(target_os = "macos")]
        if self.missing_bundle {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "macOS notifications require a bundle identifier; run `cargo rui bundle` and open the resulting .app",
            ));
        }
        Ok(())
    }
}

/// Read the calling package's identity, not the framework's configuration.
#[macro_export]
macro_rules! app_identity {
    () => {{
        const {
            $crate::__private::check_build_version(::core::option_env!("RUI_BUILD_VERSION"));
            let identifier = ::core::env!("RUI_APP_IDENTIFIER");
            assert!(!identifier.is_empty(), "set app.identifier in Rui.toml");
            $crate::AppIdentity {
                identifier,
                name: ::core::env!("RUI_APP_NAME"),
            }
        }
    }};
}

pub(super) type Handler = Rc<dyn Fn(&str, Option<&str>, &mut Desktop<'_>)>;

impl Application {
    /// Opt into OS notifications. Use `rui::app_identity!()` for the identity from Rui.toml.
    pub fn notifications(mut self, identity: AppIdentity) -> Self {
        self.notifications = Some(identity);
        self
    }

    /// Handle notification activation while the app is running. A body click has
    /// no action ID. Treat both strings as external input, not trusted commands.
    pub fn on_notification(
        mut self,
        handler: impl Fn(&str, Option<&str>, &mut Desktop<'_>) + 'static,
    ) -> Self {
        self.response = Some(Rc::new(handler));
        self
    }

    pub(super) fn validate_notifications(&self) -> io::Result<()> {
        if let Some(id) = self.notifications {
            if !rui_contract::valid_identifier(id.identifier)
                || id.identifier.len() > 128
                || !valid_label(id.name)
            {
                return Err(invalid(
                    "expected an application name and reverse-DNS notification ID of at most 128 bytes",
                ));
            }
        } else if self.response.is_some() {
            return Err(invalid(
                "on_notification requires Application::notifications",
            ));
        }
        Ok(())
    }
}

pub(super) fn install(cx: &mut App, identity: AppIdentity, handler: Option<Handler>) {
    cx.set_app_identity(identity.identifier, identity.name);
    cx.set_global(Service {
        identity,
        responses: handler.is_some(),
        // GPUI silently drops commands without an NSBundle identity. Its test
        // platform records commands in memory and does not need an app bundle.
        #[cfg(target_os = "macos")]
        missing_bundle: !cx.is_test()
            && objc2_foundation::NSBundle::mainBundle()
                .bundleIdentifier()
                .is_none_or(|id| id.is_empty()),
    });
    if let Some(handler) = handler {
        cx.on_system_notification_response(move |event, cx| {
            if !running(cx) {
                return;
            }
            // Platform callbacks borrow the app outside App::update. Enter a
            // foreground turn so deferred window/quit effects are flushed.
            let handler = handler.clone();
            cx.spawn(async move |cx| {
                cx.update(|cx| {
                    desktop::with_desktop(cx, |desk| {
                        handler(&event.tag, event.action_id.as_deref(), desk)
                    });
                })
            })
            .detach();
        });
    }
}

fn running(cx: &App) -> bool {
    cx.try_global::<Lifecycle>()
        .is_some_and(|s| s.started && !s.quit_requested)
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn check(cx: &App, tag: &str) -> io::Result<()> {
    if !valid_label(tag) {
        return Err(invalid("expected a nonempty single-line notification tag"));
    }
    if !cx.has_global::<Service>() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "enable Application::notifications first",
        ));
    }
    if !running(cx) {
        return Err(io::ErrorKind::NotConnected.into());
    }
    Ok(())
}

/// A tagged OS notification. Successful submission is not a delivery receipt.
#[derive(Clone)]
pub struct Notification(SystemNotification);

impl Notification {
    pub fn new(tag: impl Into<String>, title: impl Into<String>) -> Self {
        Self(SystemNotification {
            tag: tag.into().into(),
            title: title.into().into(),
            body: "".into(),
            actions: Vec::new(),
        })
    }

    pub fn body(mut self, text: impl Into<String>) -> Self {
        self.0.body = text.into().into();
        self
    }

    /// Add a button, where supported. Keep labels and IDs stable across posts.
    pub fn action(mut self, label: impl Into<String>, id: impl Into<String>) -> Self {
        self.0.actions.push(SystemNotificationAction {
            label: label.into().into(),
            id: id.into().into(),
        });
        self
    }

    pub(super) fn submit(self, cx: &App) -> io::Result<()> {
        let note = self.0;
        check(cx, &note.tag)?;
        if !valid_label(&note.title)
            || note
                .body
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        {
            return Err(invalid("invalid notification title or body"));
        }
        if !note.actions.is_empty() && !cx.global::<Service>().responses {
            return Err(invalid("notification buttons require on_notification"));
        }
        if note.actions.len() > 4
            || note.actions.iter().enumerate().any(|(i, action)| {
                !valid_label(&action.label)
                    || !valid_label(&action.id)
                    || note.actions[..i].iter().any(|other| other.id == action.id)
            })
        {
            return Err(invalid(
                "expected at most four single-line buttons with distinct IDs",
            ));
        }
        cx.global::<Service>().ensure_available()?;
        cx.show_system_notification(note);
        Ok(())
    }

    /// Return this task from a component event to submit the notification.
    pub fn show<S: 'static, R: Into<Task<S>>>(
        self,
        apply: impl FnOnce(&mut S, io::Result<()>) -> R + 'static,
    ) -> Task<S> {
        Task::foreground(move |cx| std::future::ready(self.submit(cx)), apply)
    }

    /// Ask to withdraw a notification. Not all platforms can retract it.
    pub fn dismiss<S: 'static, R: Into<Task<S>>>(
        tag: impl Into<String>,
        apply: impl FnOnce(&mut S, io::Result<()>) -> R + 'static,
    ) -> Task<S> {
        let tag = tag.into();
        Task::foreground(move |cx| std::future::ready(dismiss(cx, &tag)), apply)
    }
}

#[cfg(test)]
mod tests;

pub(super) fn dismiss(cx: &App, tag: &str) -> io::Result<()> {
    check(cx, tag)?;
    cx.global::<Service>().ensure_available()?;
    cx.dismiss_system_notification(tag).detach();
    Ok(())
}
