//! Application actions remain usable when there is no focused document.
use super::{Lifecycle, Pending, Tray, Window, tray};
use crate::runtime::{Component, Root};
use gpui::App;
use std::{io, rc::Rc};

pub(super) type Handler = Rc<dyn Fn(&str, &mut Desktop<'_>)>;
struct Actions(Handler);
impl gpui::Global for Actions {}

pub(super) fn install(cx: &mut App, handler: Handler) {
    cx.set_global(Actions(handler));
}

pub(super) fn has_handler(cx: &App) -> bool {
    cx.has_global::<Actions>()
}

pub(super) fn dispatch(cx: &mut App, id: &str) {
    if let Some(actions) = cx.try_global::<Actions>() {
        let handler = actions.0.clone();
        with_desktop(cx, |desktop| handler(id, desktop));
    }
}

pub(super) fn with_desktop(cx: &mut App, invoke: impl FnOnce(&mut Desktop<'_>)) {
    if cx
        .try_global::<Lifecycle>()
        .is_some_and(|s| s.started && !s.quit_requested)
    {
        let mut desktop = Desktop { cx, visible: None };
        invoke(&mut desktop);
        // The menu may still borrow the focused window. Apply only the final
        // intent after dispatch, so show followed by hide won't create a root.
        if let Some(visible) = desktop.visible {
            cx.defer(move |cx| {
                if visible {
                    tray::show(cx);
                } else if !cx.global::<Lifecycle>().quit_requested {
                    tray::hide(cx);
                }
            });
        }
    }
}

/// Short-lived application context passed to [`super::Application::on_action`].
/// All operations use the same lifecycle and close guards as the native menus.
pub struct Desktop<'a> {
    cx: &'a mut App,
    visible: Option<bool>,
}

impl Desktop<'_> {
    /// Reveal a live window, or recreate the configured resident window.
    pub fn show(&mut self) {
        self.visible = Some(true);
    }

    /// Best-effort hide. Use `try_hide` to detect a missing restore path.
    pub fn hide(&mut self) {
        let _ = self.try_hide();
    }

    pub fn try_hide(&mut self) -> io::Result<()> {
        if !Tray::supports_hiding() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        if !tray::can_hide(self.cx) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        self.visible = Some(false);
        Ok(())
    }

    pub fn tray_status(&self) -> super::TrayStatus {
        tray::status(self.cx)
    }

    pub fn request_quit(&mut self) {
        Lifecycle::request_quit(self.cx);
    }

    /// Submit to GPUI. Success does not imply that the OS displayed the notification.
    pub fn notify(&mut self, notification: super::Notification) -> io::Result<()> {
        notification.submit(self.cx)
    }

    /// Ask the platform to withdraw a notification, where supported.
    pub fn dismiss_notification(&mut self, tag: &str) -> io::Result<()> {
        super::notification::dismiss(self.cx, tag)
    }

    /// Report the backend result while the app is running. On Windows, wait for
    /// the Win32 worker's reply without blocking the UI. On Linux success means
    /// local acceptance; a newer request may supersede it before D-Bus delivery.
    pub fn request_tray(
        &mut self,
        tray: Tray,
        completion: impl FnOnce(io::Result<()>, &mut Desktop<'_>) + 'static,
    ) {
        let pending = tray.request(self.cx, self.visible == Some(false));
        self.cx
            .spawn(async move |cx| {
                let result = pending.await;
                cx.update(|cx| with_desktop(cx, |desktop| completion(result, desktop)));
            })
            .detach();
    }

    /// Synchronous compatibility API. On Windows this may block for up to two
    /// seconds, or return WouldBlock if a request is pending. Prefer [Self::request_tray].
    pub fn set_tray(&mut self, tray: Tray) -> io::Result<()> {
        tray.replace(self.cx, self.visible == Some(false))
    }

    /// Schedule a window from an application action, e.g. Preferences.
    pub fn open<P: Default + Clone + 'static>(&mut self, window: Window, component: Component<P>) {
        self.visible = None;
        open(self.cx, Pending::new(window, Root::new(component)));
    }

    pub fn open_with<P: Clone + 'static>(
        &mut self,
        window: Window,
        component: Component<P>,
        props: P,
    ) {
        self.visible = None;
        open(
            self.cx,
            Pending::new(window, Root::with_props(component, props)),
        );
    }
}

pub(super) fn open(cx: &mut App, pending: Pending) {
    if cx.global::<Lifecycle>().quit_requested {
        return;
    }
    cx.global_mut::<Lifecycle>().hide_requested = false;
    let opening = pending.reserve(cx);
    cx.spawn(async move |cx| match opening.await {
        Ok(window) => cx.update(|cx| {
            let state = cx.global::<Lifecycle>();
            if state.quit_requested {
                return;
            }
            // Native window creation may have brought the app forward again.
            if state.hide_requested {
                tray::hide(cx);
            } else {
                tray::reveal(cx, window.raw.into());
            }
        }),
        Err(e) => eprintln!("Rui: {e}"),
    })
    .detach();
}
