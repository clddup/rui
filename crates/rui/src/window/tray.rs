//! One optional application status item. Each backend owns its platform resources.
use super::{
    Lifecycle, MenuItem, Pending, desktop,
    menu::{self, Kind},
};
use gpui::{AnyWindowHandle, App, AsyncApp, Context, Window};
use std::io;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos::Item;
#[cfg(target_os = "macos")]
pub(super) use macos::preview_icon;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::Item;
#[cfg(all(target_os = "linux", feature = "linux-tray"))]
mod linux;
#[cfg(all(target_os = "linux", feature = "linux-tray"))]
use linux::Item;
#[cfg(test)]
mod tests;
#[cfg(any(windows, test))]
mod updates;

/// Local backend state, not a guarantee that the OS is showing an icon.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
#[non_exhaustive]
pub enum TrayStatus {
    NotInstalled,
    Connecting,
    NoBus,
    NoWatcher,
    NoHost,
    Unavailable,
    Ready,
}

/// A text or image status item. No application menu is required.
#[derive(Clone)]
pub struct Tray {
    title: String,
    icon: Option<Vec<u8>>,
    template: bool,
    tooltip: Option<String>,
    items: Vec<MenuItem>,
}

impl Tray {
    /// Whether a backend was compiled in. Check `status` for runtime availability.
    pub const fn supported() -> bool {
        cfg!(any(
            target_os = "macos",
            windows,
            all(target_os = "linux", feature = "linux-tray")
        ))
    }

    /// Wayland cannot reliably hide and restore all application windows.
    pub const fn supports_hiding() -> bool {
        cfg!(any(target_os = "macos", windows))
    }

    pub fn status<S: 'static, R: Into<crate::Task<S>>>(
        apply: impl FnOnce(&mut S, TrayStatus) -> R + 'static,
    ) -> crate::Task<S> {
        crate::Task::foreground(|cx| std::future::ready(status(cx)), apply)
    }

    pub fn new(title: impl Into<String>) -> Self {
        let tray = Self {
            title: title.into(),
            icon: None,
            template: false,
            tooltip: None,
            items: Vec::new(),
        };
        if Self::supports_hiding() {
            tray.labels("Show", "Hide", "Quit")
        } else {
            tray.menu([
                MenuItem::show("Show"),
                MenuItem::separator(),
                MenuItem::quit("Quit"),
            ])
        }
    }

    /// Use a square image (PNG recommended). An empty title displays just the icon.
    pub fn icon(mut self, bytes: impl AsRef<[u8]>) -> Self {
        self.icon = Some(bytes.as_ref().to_vec());
        self
    }

    /// Let macOS tint a monochrome alpha mask to match the menu bar.
    pub fn template(mut self, value: bool) -> Self {
        self.template = value;
        self
    }
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    /// Replace the menu with localized Show, Hide and guarded Quit actions.
    pub fn labels(
        self,
        show: impl Into<String>,
        hide: impl Into<String>,
        quit: impl Into<String>,
    ) -> Self {
        self.menu([
            MenuItem::show(show),
            MenuItem::hide(hide),
            MenuItem::separator(),
            MenuItem::quit(quit),
        ])
    }

    pub fn menu(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.items = items.into_iter().collect();
        self
    }

    /// Replace a running tray from a component event. The application owns an
    /// enqueued request even if the component goes away before the reply.
    /// On Linux success means local acceptance, not D-Bus delivery.
    pub fn update<S: 'static>(
        self,
        apply: impl FnOnce(&mut S, io::Result<()>) + 'static,
    ) -> crate::Task<S> {
        crate::Task::foreground(move |cx| self.request(cx, false), apply)
    }

    pub(super) fn request(
        self,
        cx: &mut App,
        pending_hide: bool,
    ) -> impl Future<Output = io::Result<()>> + use<> {
        #[cfg(windows)]
        {
            let result = self
                .validate_update(cx, pending_hide)
                .and_then(|()| windows::enqueue(cx, self));
            async move { updates::receive(result?).await }
        }
        #[cfg(not(windows))]
        std::future::ready(self.replace(cx, pending_hide))
    }

    fn validate_content(&self, handler: bool, persistent: bool) -> io::Result<()> {
        if (!self.title.is_empty() || self.icon.is_none()) && !menu::valid_label(&self.title)
            || self.icon.as_ref().is_some_and(Vec::is_empty)
            || self
                .tooltip
                .as_deref()
                .is_some_and(|s| !menu::valid_label(s))
            || self.items.is_empty()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid tray title, image, tooltip or menu",
            ));
        }
        menu::validate(&self.items, true, handler)?;
        if persistent && !self.recoverable() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a resident or hide-on-close tray needs enabled Show and Quit items",
            ));
        }
        Ok(())
    }

    pub(super) fn validate(&self, handler: bool, persistent: bool) -> io::Result<()> {
        self.validate_content(handler, persistent)?;
        if !Self::supported()
            || (!Self::supports_hiding() && (persistent || contains_hide(&self.items)))
        {
            return Err(io::ErrorKind::Unsupported.into());
        }
        if cfg!(windows) && contains_hide(&self.items) && !self.recoverable() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Windows Hide needs enabled Show and Quit items",
            ));
        }
        #[cfg(target_os = "macos")]
        macos::main_thread()?;
        Ok(())
    }

    fn recoverable(&self) -> bool {
        reachable(&self.items, |kind| matches!(kind, Kind::Show))
            && reachable(&self.items, |kind| matches!(kind, Kind::Quit))
    }

    #[cfg(any(
        target_os = "macos",
        windows,
        all(target_os = "linux", feature = "linux-tray")
    ))]
    pub(super) fn install(
        self,
        cx: &mut App,
        hide_last: bool,
        resident: Option<Factory>,
    ) -> io::Result<()> {
        let item = Item::new(self, cx.to_async())?;
        cx.set_global(Tracking {
            last: None,
            item: Some(item),
            hide_last,
            resident,
        });
        cx.on_app_quit(|cx| {
            drop(cx.remove_global::<Tracking>());
            async {}
        })
        .detach();
        Ok(())
    }

    #[cfg(not(any(
        target_os = "macos",
        windows,
        all(target_os = "linux", feature = "linux-tray")
    )))]
    pub(super) fn install(self, _: &mut App, _: bool, _: Option<Factory>) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn validate_update(&self, cx: &App, pending_hide: bool) -> io::Result<()> {
        let current = cx
            .try_global::<Tracking>()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no tray installed"))?;
        let needs_recovery =
            current.hide_last || current.resident.is_some() || (cfg!(windows) && pending_hide);
        #[cfg(windows)]
        let needs_recovery =
            needs_recovery || cx.global::<Lifecycle>().hide_requested || windows::has_hidden(cx);
        self.validate(desktop::has_handler(cx), needs_recovery)
    }

    pub(super) fn replace(self, cx: &mut App, pending_hide: bool) -> io::Result<()> {
        self.validate_update(cx, pending_hide)?;
        #[cfg(any(
            target_os = "macos",
            windows,
            all(target_os = "linux", feature = "linux-tray")
        ))]
        {
            let app = cx.to_async();
            let state = cx.global_mut::<Tracking>();
            state
                .item
                .as_mut()
                .ok_or(io::ErrorKind::NotFound)?
                .replace(self, app)
        }
        #[cfg(not(any(
            target_os = "macos",
            windows,
            all(target_os = "linux", feature = "linux-tray")
        )))]
        Err(io::ErrorKind::Unsupported.into())
    }
}

fn reachable(items: &[MenuItem], wanted: fn(&Kind) -> bool) -> bool {
    items.iter().any(|item| {
        !item.disabled
            && match &item.kind {
                Kind::Submenu(children) => reachable(children, wanted),
                kind => wanted(kind),
            }
    })
}

pub(super) type Factory = Box<dyn Fn() -> Pending>;

#[derive(Default)]
pub(super) struct Tracking {
    pub(super) last: Option<AnyWindowHandle>,
    pub(super) hide_last: bool,
    pub(super) resident: Option<Factory>,
    #[cfg(any(
        target_os = "macos",
        windows,
        all(target_os = "linux", feature = "linux-tray")
    ))]
    item: Option<Item>,
}
impl gpui::Global for Tracking {}

fn contains_hide(items: &[MenuItem]) -> bool {
    items.iter().any(|item| match &item.kind {
        Kind::Hide => true,
        Kind::Submenu(children) => contains_hide(children),
        _ => false,
    })
}

pub(super) fn status(cx: &App) -> TrayStatus {
    #[cfg(any(
        target_os = "macos",
        windows,
        all(target_os = "linux", feature = "linux-tray")
    ))]
    let Some(item) = cx.try_global::<Tracking>().and_then(|t| t.item.as_ref()) else {
        return TrayStatus::NotInstalled;
    };
    #[cfg(windows)]
    return if item.available() {
        TrayStatus::Ready
    } else {
        TrayStatus::Unavailable
    };
    #[cfg(all(target_os = "linux", feature = "linux-tray"))]
    return item.status();
    #[cfg(target_os = "macos")]
    {
        let _ = item;
        TrayStatus::Ready
    }
    #[cfg(not(any(
        target_os = "macos",
        windows,
        all(target_os = "linux", feature = "linux-tray")
    )))]
    {
        let _ = cx;
        TrayStatus::NotInstalled
    }
}

pub(super) fn can_hide(cx: &App) -> bool {
    #[cfg(windows)]
    return cx
        .try_global::<Tracking>()
        .and_then(|t| t.item.as_ref())
        .is_some_and(Item::can_hide);
    #[cfg(not(windows))]
    {
        let _ = cx;
        Tray::supports_hiding()
    }
}

#[cfg(any(windows, test))]
pub(super) fn unavailable(cx: &mut App) {
    // Stop intercepting close *before* requesting restoration. A pending open
    // takes priority over the resident factory and will reveal its own window.
    let state = cx.global_mut::<Tracking>();
    state.hide_last = false;
    let factory = state.resident.take();
    let life = cx.global_mut::<Lifecycle>();
    let hidden = std::mem::take(&mut life.hide_requested);
    if life.quit_requested || !life.started {
        return;
    }
    #[cfg(windows)]
    let hidden = hidden || windows::has_hidden(cx);
    if let Some(target) = restore_target(cx) {
        if hidden {
            reveal(cx, target);
        }
    } else if cx.global::<Lifecycle>().pending == 0 {
        if let Some(make) = factory {
            desktop::open(cx, make());
        } else {
            Lifecycle::check_exit(cx);
        }
    }
}

#[cfg(any(
    target_os = "macos",
    windows,
    all(target_os = "linux", feature = "linux-tray")
))]
fn dispatch(cx: &mut App, kind: Kind) {
    match kind {
        Kind::Show => show(cx),
        Kind::Hide => hide(cx),
        Kind::Quit => Lifecycle::request_quit(cx),
        Kind::Action(id) => desktop::dispatch(cx, &id),
        _ => (),
    }
}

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
    if !can_hide(cx) {
        return;
    }
    cx.global_mut::<Lifecycle>().hide_requested = true;
    if cx.has_global::<Tracking>()
        && let Some(active) = cx.active_window()
    {
        cx.global_mut::<Tracking>().last = Some(active);
    }
    #[cfg(windows)]
    windows::hide(cx);
    #[cfg(target_os = "macos")]
    cx.hide();
}

pub(super) fn restore_target(cx: &App) -> Option<AnyWindowHandle> {
    let windows = cx.windows();
    let live = |handle: &AnyWindowHandle| windows.contains(handle);
    cx.try_global::<Tracking>()
        .and_then(|state| state.last)
        .filter(live)
        .or_else(|| cx.window_stack()?.into_iter().find(live))
        .or_else(|| windows.first().copied())
}

pub(super) fn reveal(cx: &mut App, window: AnyWindowHandle) {
    cx.global_mut::<Lifecycle>().hide_requested = false;
    #[cfg(target_os = "macos")]
    if let Some(item) = cx.try_global::<Tracking>().and_then(|t| t.item.as_ref()) {
        item.unhide();
    }
    #[cfg(windows)]
    windows::reveal(cx, window);
    #[cfg(not(windows))]
    {
        cx.activate(true);
        let _ = window.update(cx, |_, w, _| w.activate_window());
    }
}

pub(super) fn reopen(cx: &mut App) {
    if cx.has_global::<Tracking>() {
        post(&cx.to_async(), show);
    }
}

pub(super) fn show(cx: &mut App) {
    let state = cx.global::<Lifecycle>();
    if !state.started || state.quit_requested {
        return;
    }
    if let Some(target) = restore_target(cx) {
        reveal(cx, target);
    } else if state.pending != 0 {
        cx.global_mut::<Lifecycle>().hide_requested = false;
    } else if let Some(make) = cx
        .try_global::<Tracking>()
        .and_then(|t| t.resident.as_ref())
    {
        desktop::open(cx, make());
    }
}

pub(super) fn post(app: &AsyncApp, action: impl FnOnce(&mut App) + 'static) {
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
