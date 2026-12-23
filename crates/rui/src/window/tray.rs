//! A status item is an additional way to reach live windows, not a new quit policy.
use super::Lifecycle;
use gpui::{AnyWindowHandle, App, AsyncApp, Context, Window};
use std::io;

#[cfg(target_os = "macos")]
mod macos;

/// Text status item with Show, Hide and guarded Quit actions.
/// Currently available on macOS. No application menu is required.
pub struct Tray {
    title: String,
    show: String,
    hide: String,
    quit: String,
}

impl Tray {
    /// Whether this build includes a native status item backend.
    pub const fn supported() -> bool {
        cfg!(target_os = "macos")
    }

    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            show: "Show".into(),
            hide: "Hide".into(),
            quit: "Quit".into(),
        }
    }

    /// Localize the three actions independently of the status bar title.
    pub fn labels(
        mut self,
        show: impl Into<String>,
        hide: impl Into<String>,
        quit: impl Into<String>,
    ) -> Self {
        self.show = show.into();
        self.hide = hide.into();
        self.quit = quit.into();
        self
    }

    pub(super) fn validate(&self) -> io::Result<()> {
        if [&self.title, &self.show, &self.hide, &self.quit]
            .iter()
            .any(|s| s.trim().is_empty() || s.chars().any(char::is_control))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "tray title and labels must be nonempty single lines without control characters",
            ));
        }
        #[cfg(target_os = "macos")]
        return macos::main_thread().map(|_| ());
        #[cfg(not(target_os = "macos"))]
        Err(io::ErrorKind::Unsupported.into())
    }

    #[cfg(target_os = "macos")]
    pub(super) fn install(self, cx: &mut App) -> io::Result<()> {
        let item = macos::Item::new(self, cx.to_async())?;
        cx.set_global(Tracking {
            last: None,
            item: Some(item),
        });
        cx.on_app_quit(|cx| {
            // macOS can terminate the process without returning from run().
            drop(cx.remove_global::<Tracking>());
            async {}
        })
        .detach();
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    pub(super) fn install(self, _: &mut App) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[derive(Default)]
pub(super) struct Tracking {
    pub(super) last: Option<AnyWindowHandle>,
    #[cfg(target_os = "macos")]
    item: Option<macos::Item>,
}
impl gpui::Global for Tracking {}

pub(super) fn observe(window: &mut Window, cx: &mut Context<gpui_base::Root>) {
    if !cx.has_global::<Tracking>() {
        return;
    }
    cx.observe_window_activation(window, |_, w, cx| {
        if w.is_window_active() && cx.has_global::<Tracking>() {
            cx.global_mut::<Tracking>().last = Some(w.window_handle());
        }
    })
    .detach();
}

pub(super) fn hide(cx: &mut App) {
    if cx.has_global::<Tracking>()
        && let Some(active) = cx.active_window()
    {
        cx.global_mut::<Tracking>().last = Some(active);
    }
    cx.hide();
}

pub(super) fn restore_target(cx: &App) -> Option<AnyWindowHandle> {
    let windows = cx.windows();
    let live = |handle: &AnyWindowHandle| windows.contains(handle);
    cx.global::<Tracking>()
        .last
        .filter(live)
        .or_else(|| cx.window_stack()?.into_iter().find(live))
        .or_else(|| windows.first().copied())
}

pub(super) fn reveal(cx: &mut App, window: AnyWindowHandle) {
    #[cfg(target_os = "macos")]
    if let Some(item) = cx.try_global::<Tracking>().and_then(|t| t.item.as_ref()) {
        item.unhide();
    }
    cx.activate(true);
    let _ = window.update(cx, |_, w, _| w.activate_window());
}

pub(super) fn reopen(cx: &mut App) {
    if cx.has_global::<Tracking>() {
        post(&cx.to_async(), show);
    }
}

fn show(cx: &mut App) {
    if let Some(target) = restore_target(cx) {
        reveal(cx, target);
    }
}

pub(super) fn post(app: &AsyncApp, action: fn(&mut App)) {
    // AppKit may invoke a selector while GPUI is already borrowed. Also check
    // the owner at delivery: shutdown may have removed it in the meantime.
    app.spawn(async move |cx| {
        cx.update(|cx| {
            if cx.has_global::<Tracking>()
                && cx
                    .try_global::<Lifecycle>()
                    .is_some_and(|s| s.started && !s.quit_requested)
            {
                action(cx);
            }
        });
    })
    .detach();
}
