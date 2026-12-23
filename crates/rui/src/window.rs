pub(crate) mod menu;
mod state;
mod tray;
pub use menu::{Menu, MenuItem};
pub use state::WindowState;
pub use tray::Tray;

use crate::{
    Task,
    runtime::{Component, Root},
};
use gpui::{
    App, AppContext, Bounds, TitlebarOptions, WindowBounds, WindowOptions, point, px, size,
};
use std::{cell::Cell, io, rc::Rc};

/// A shared veto for normal GPUI window close requests, not process exit.
/// By default closing is allowed. Pass a clone to the root component to
/// update the decision without reinstalling the handler on each render.
#[derive(Clone, Debug, Default)]
pub struct CloseGuard(Rc<Cell<bool>>);

impl CloseGuard {
    pub fn set_blocked(&self, blocked: bool) {
        self.0.set(blocked);
    }

    /// Install once when embedding a Rui root in a native GPUI window.
    pub fn install(&self, window: &gpui::Window, cx: &App) {
        let blocked = self.0.clone();
        window.on_window_should_close(cx, move |_, _| !blocked.get());
    }
}

enum Titlebar {
    Native,
    Transparent(Option<(f32, f32)>),
}

/// Options for one desktop window. Sizes are logical pixels.
pub struct Window {
    title: String,
    titlebar: Titlebar,
    size: (f32, f32),
    min_size: Option<(f32, f32)>,
    close_guard: Option<CloseGuard>,
}

impl Window {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            titlebar: Titlebar::Native,
            size: (800., 600.),
            min_size: None,
            close_guard: None,
        }
    }

    pub fn size(mut self, width: f32, height: f32) -> Self {
        self.size = (width, height);
        self
    }

    pub fn min_size(mut self, width: f32, height: f32) -> Self {
        self.min_size = Some((width, height));
        self
    }

    /// Extend content under the macOS titlebar, keeping native buttons and dragging.
    /// `None` keeps the system button position; `(x, y)` offsets the first button
    /// from the top left in finite, nonnegative logical pixels. Opening a window
    /// with this option on other platforms returns `Unsupported`.
    pub fn transparent_titlebar(mut self, traffic_light_position: Option<(f32, f32)>) -> Self {
        self.titlebar = Titlebar::Transparent(traffic_light_position);
        self
    }

    /// Install the shared guard when opening this window.
    pub fn close_guard(mut self, guard: CloseGuard) -> Self {
        self.close_guard = Some(guard);
        self
    }

    fn options(&self, cx: &App) -> WindowOptions {
        let bounds = Bounds::centered(None, size(px(self.size.0), px(self.size.1)), cx);
        let titlebar = match self.titlebar {
            Titlebar::Native => TitlebarOptions::default(),
            Titlebar::Transparent(position) => TitlebarOptions {
                appears_transparent: true,
                traffic_light_position: position.map(|(x, y)| point(px(x), px(y))),
                ..Default::default()
            },
        };
        WindowOptions {
            // `None` would drop the macOS closable style, not just the titlebar background.
            titlebar: Some(titlebar),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: self.min_size.map(|(w, h)| size(px(w), px(h))),
            ..Default::default()
        }
    }

    fn configure(&self, window: &mut gpui::Window, cx: &mut App) {
        window.set_window_title(&self.title);
        if let Some(guard) = &self.close_guard {
            guard.install(window, cx);
            if cx.has_global::<menu::Installed>() || cx.has_global::<tray::Tracking>() {
                cx.global_mut::<Lifecycle>()
                    .guards
                    .insert(window.window_handle().window_id(), guard.clone());
            }
        }
    }

    /// Open a new, independent window from an event. Only the result is
    /// discarded if the requesting component unmounts before completion.
    pub fn open<P: Default + 'static, S: 'static>(
        self,
        component: Component<P>,
        apply: impl FnOnce(&mut S, io::Result<WindowHandle>) + 'static,
    ) -> Task<S> {
        Pending::new(self, Root::new(component)).task(apply)
    }

    /// Like [`Self::open`], cloning the supplied root props for each render.
    pub fn open_with<P: Clone + 'static, S: 'static>(
        self,
        component: Component<P>,
        props: P,
        apply: impl FnOnce(&mut S, io::Result<WindowHandle>) + 'static,
    ) -> Task<S> {
        Pending::new(self, Root::with_props(component, props)).task(apply)
    }

    /// Start the event loop with a generated component such as `App::render`.
    ///
    /// Panics on errors returned by [`Self::try_run`].
    pub fn run<P: Default + 'static>(self, component: Component<P>) {
        self.try_run(component).expect("Rui failed to launch");
    }

    /// Invalid or unsupported window options return immediately, before starting GPUI.
    /// Native open failures are printed before requesting shutdown; the result
    /// reaches the caller only on platforms whose event loop returns instead
    /// of terminating the process.
    pub fn try_run<P: Default + 'static>(self, component: Component<P>) -> io::Result<()> {
        Application::new().window(self, component).try_run()
    }

    /// Like [`Self::try_run`], but clone the supplied root props for each render.
    pub fn try_run_with<P: Clone + 'static>(
        self,
        component: Component<P>,
        props: P,
    ) -> io::Result<()> {
        Application::new()
            .window_with(self, component, props)
            .try_run()
    }

    fn validate(&self) -> io::Result<()> {
        validate("size", self.size)?;
        if let Some(min_size) = self.min_size {
            validate("min_size", min_size)?;
        }
        if let Titlebar::Transparent(position) = self.titlebar {
            if let Some((x, y)) = position
                && (!x.is_finite() || !y.is_finite() || x < 0. || y < 0.)
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "traffic light position must be nonnegative and finite",
                ));
            }
            if !cfg!(target_os = "macos") {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    "transparent titlebars require macOS",
                ));
            }
        }
        Ok(())
    }
}

fn missing() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "window not found")
}

/// A non-owning reference to one Rui window. Dropping it does not close the window.
#[derive(Clone, Debug)]
pub struct WindowHandle {
    raw: gpui::WindowHandle<gpui_base::Root>,
    app_id: Rc<()>,
    guard: Option<CloseGuard>,
}

impl WindowHandle {
    /// Request activation, or report `NotFound` if the window has closed.
    pub fn focus<S: 'static>(
        &self,
        apply: impl FnOnce(&mut S, io::Result<()>) + 'static,
    ) -> Task<S> {
        self.request(
            |window, _| {
                window.activate_window();
                Ok(())
            },
            apply,
        )
    }

    /// Request closure. A blocked [`CloseGuard`] returns `PermissionDenied`;
    /// an already closed window returns `NotFound`.
    pub fn close<S: 'static>(
        &self,
        apply: impl FnOnce(&mut S, io::Result<()>) + 'static,
    ) -> Task<S> {
        self.request(
            |window, guard| {
                // GPUI's remove_window bypasses the platform's should-close callback.
                if guard.is_some_and(|guard| guard.0.get()) {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "window close blocked",
                    ));
                }
                window.remove_window();
                Ok(())
            },
            apply,
        )
    }

    fn request<S: 'static, T: 'static, R: Into<Task<S>>>(
        &self,
        action: impl FnOnce(&mut gpui::Window, Option<&CloseGuard>) -> io::Result<T> + 'static,
        apply: impl FnOnce(&mut S, io::Result<T>) -> R + 'static,
    ) -> Task<S> {
        let handle = self.clone();
        Task::foreground(
            move |cx| {
                let cx = cx.to_async();
                async move {
                    cx.update(|cx| {
                        // GPUI IDs are local to an App and can coincide in another host.
                        if !cx
                            .try_global::<Lifecycle>()
                            .is_some_and(|state| Rc::ptr_eq(&state.app_id, &handle.app_id))
                        {
                            return Err(missing());
                        }
                        handle
                            .raw
                            .update(cx, |_, window, _| action(window, handle.guard.as_ref()))
                            .map_err(|_| missing())?
                    })
                }
            },
            apply,
        )
    }
}

type Opening = gpui::Task<gpui::Result<gpui::WindowHandle<gpui_base::Root>>>;
type Startup = Rc<Cell<Option<io::Result<()>>>>;
type OpenWindow = Box<dyn FnOnce(Window, &mut App) -> Opening>;

struct Pending {
    window: Window,
    open: OpenWindow,
}

impl Pending {
    fn new<P: 'static>(window: Window, root: Root<P>) -> Self {
        Self {
            window,
            open: Box::new(move |settings, cx| {
                cx.open_window(settings.options(cx), move |window, cx| {
                    settings.configure(window, cx);
                    cx.new(|cx| {
                        tray::observe(window, cx);
                        root.attach(window, cx)
                    })
                })
            }),
        }
    }

    fn begin(self, cx: &mut App) -> impl Future<Output = io::Result<WindowHandle>> + use<> {
        let guard = self.window.close_guard.clone();
        let app_id = cx.default_global::<Lifecycle>().app_id.clone();
        let opening = self
            .window
            .validate()
            .map(|()| (self.open)(self.window, cx));
        async move {
            let raw = opening?
                .await
                .map_err(|error| io::Error::other(format!("cannot open window: {error:#}")))?;
            Ok(WindowHandle { raw, app_id, guard })
        }
    }

    fn task<S: 'static>(
        self,
        apply: impl FnOnce(&mut S, io::Result<WindowHandle>) + 'static,
    ) -> Task<S> {
        Task::foreground(move |cx| self.reserve(cx), apply)
    }

    fn reserve(self, cx: &mut App) -> impl Future<Output = io::Result<WindowHandle>> + use<> {
        // Reserve synchronously, even if the event closes the last window
        // before the foreground executor gets its first poll.
        cx.default_global::<Lifecycle>().pending += 1;
        let reservation = Reservation(cx.to_async());
        let opening = self.begin(cx);
        async move {
            let _reservation = reservation;
            opening.await
        }
    }
}

#[derive(Default)]
struct Lifecycle {
    app_id: Rc<()>,
    started: bool,
    pending: usize,
    quit_requested: bool,
    guards: std::collections::HashMap<gpui::WindowId, CloseGuard>,
}

impl gpui::Global for Lifecycle {}

impl Lifecycle {
    fn blocked(&self, window: &gpui::AnyWindowHandle) -> bool {
        self.guards
            .get(&window.window_id())
            .is_some_and(|guard| guard.0.get())
    }

    fn request_quit(cx: &mut App) {
        let state = cx.global::<Lifecycle>();
        if !state.started || state.pending != 0 || state.quit_requested {
            return;
        }
        if let Some(blocked) = cx.windows().into_iter().find(|w| state.blocked(w)) {
            // An action can run while GPUI has the active window borrowed.
            cx.defer(move |cx| {
                let state = cx.global::<Self>();
                if !state.quit_requested && state.blocked(&blocked) {
                    tray::reveal(cx, blocked);
                }
            });
            return;
        }
        cx.global_mut::<Lifecycle>().quit_requested = true;
        cx.quit();
    }

    fn check_exit(cx: &mut App) {
        let state = cx.global::<Self>();
        if state.started && !state.quit_requested && state.pending == 0 && cx.windows().is_empty() {
            cx.global_mut::<Self>().quit_requested = true;
            cx.quit();
        }
    }
}

struct Reservation(gpui::AsyncApp);

impl Drop for Reservation {
    fn drop(&mut self) {
        // Cancellation may drop the future inside another App update. Re-enter
        // only on the next foreground turn, including on validation/native errors.
        self.0
            .spawn(async |cx| {
                cx.update(|cx| {
                    cx.global_mut::<Lifecycle>().pending -= 1;
                    Lifecycle::check_exit(cx);
                });
            })
            .detach();
    }
}

/// One application event loop, with independently typed startup windows.
#[derive(Default)]
pub struct Application {
    windows: Vec<Pending>,
    assets: crate::Assets,
    menus: Vec<Menu>,
    tray: Option<Tray>,
}

impl Application {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace the native application menu. Check `Menu::supported` before opting in.
    pub fn menus(mut self, menus: impl IntoIterator<Item = Menu>) -> Self {
        self.menus = menus.into_iter().collect();
        self
    }

    /// Install one application status item. Hiding preserves windows; closing
    /// the last window still exits after outstanding opens have settled.
    pub fn tray(mut self, tray: Tray) -> Self {
        self.tray = Some(tray);
        self
    }

    pub fn assets(mut self, assets: crate::Assets) -> Self {
        self.assets = assets;
        self
    }

    pub fn window<P: Default + 'static>(self, window: Window, component: Component<P>) -> Self {
        self.enqueue(window, Root::new(component))
    }

    pub fn window_with<P: Clone + 'static>(
        self,
        window: Window,
        component: Component<P>,
        props: P,
    ) -> Self {
        self.enqueue(window, Root::with_props(component, props))
    }

    fn enqueue<P: 'static>(mut self, window: Window, root: Root<P>) -> Self {
        self.windows.push(Pending::new(window, root));
        self
    }

    pub fn try_run(self) -> io::Result<()> {
        if self.windows.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "at least one window is required",
            ));
        }
        if !self.menus.is_empty() && !Menu::supported() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "native menus are unavailable",
            ));
        }
        if let Some(tray) = &self.tray {
            tray.validate()?;
        }
        for pending in &self.windows {
            pending.window.validate()?;
        }
        let result = Rc::new(Cell::new(None));
        let startup = result.clone();
        let application = gpui_platform::application().with_assets(self.assets);
        if self.tray.is_some() {
            application.on_reopen(tray::reopen);
        }
        application.run(move |cx| {
            gpui_base::init(cx);
            if let Some(tray) = self.tray
                && let Err(error) = tray.install(cx)
            {
                eprintln!("Rui: {error}");
                startup.set(Some(Err(error)));
                cx.quit();
                return;
            }
            menu::install(cx, self.menus);
            start(cx, self.windows, startup);
        });
        result.take().unwrap_or_else(|| {
            Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "GPUI exited during startup",
            ))
        })
    }
}

fn validate(name: &str, (width, height): (f32, f32)) -> io::Result<()> {
    if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("window {name} must be positive and finite, got {width} × {height}"),
        ));
    }
    Ok(())
}

fn start(cx: &mut App, windows: Vec<Pending>, startup: Startup) {
    // GPUI otherwise quits on last close by default outside macOS, even
    // when another window is about to mount.
    cx.set_quit_mode(gpui::QuitMode::Explicit);
    cx.set_global(Lifecycle::default());
    cx.on_window_closed(|cx, id| {
        cx.global_mut::<Lifecycle>().guards.remove(&id);
        Lifecycle::check_exit(cx);
    })
    .detach();
    cx.spawn(async move |cx| {
        for pending in windows {
            let opening = cx.update(|cx| pending.begin(cx));
            if let Err(error) = opening.await {
                eprintln!("Rui: {error}");
                startup.set(Some(Err(error)));
                cx.update(|cx| cx.quit());
                return;
            }
        }
        // Do not quit between asynchronous opens if an earlier window was closed.
        startup.set(Some(Ok(())));
        cx.update(|cx| {
            cx.global_mut::<Lifecycle>().started = true;
            Lifecycle::check_exit(cx);
            if !cx.windows().is_empty() {
                cx.activate(true);
            }
        });
    })
    .detach();
}

#[cfg(test)]
mod interaction;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_request_observes_changes_after_install() {
        let guard = CloseGuard::default();
        let options = Window::new("test").close_guard(guard.clone());
        let mut app = gpui::TestAppContext::single();
        let (_, cx) = app.add_window_view(|window, cx| {
            options.configure(window, cx);
            gpui::EmptyView
        });
        assert!(cx.simulate_close());
        guard.set_blocked(true);
        assert!(!cx.simulate_close());
        guard.set_blocked(false);
        assert!(cx.simulate_close());
    }

    #[test]
    fn titlebar_options_keep_native_controls_and_dragging() {
        let app = gpui::TestAppContext::single();
        app.update(|cx| {
            for (window, transparent, position) in [
                (Window::new("native"), false, None),
                (
                    Window::new("overlay").transparent_titlebar(None),
                    true,
                    None,
                ),
                (
                    Window::new("custom").transparent_titlebar(Some((0., 9.5))),
                    true,
                    Some(point(px(0.), px(9.5))),
                ),
            ] {
                if transparent && !cfg!(target_os = "macos") {
                    assert_eq!(
                        window.validate().unwrap_err().kind(),
                        io::ErrorKind::Unsupported
                    );
                } else {
                    window.validate().unwrap();
                }
                let options = window.options(cx);
                assert!(options.is_movable && options.is_minimizable && options.is_resizable);
                assert!(!options.app_owns_titlebar_drag);
                let titlebar = options.titlebar.unwrap();
                assert_eq!(titlebar.appears_transparent, transparent);
                assert_eq!(titlebar.traffic_light_position, position);
            }
        });
    }

    #[test]
    fn invalid_traffic_light_origins_fail_before_launch() {
        for invalid in [-1., f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for position in [(invalid, 0.), (0., invalid)] {
                let error = Window::new("invalid")
                    .transparent_titlebar(Some(position))
                    .try_run(|_, ()| unreachable!())
                    .unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            }
        }
    }

    #[test]
    fn explicit_root_props_require_clone_but_not_default() {
        #[derive(Clone)]
        struct Props;

        let error = Window::new("test")
            .size(0., 1.)
            .try_run_with(|_, Props| unreachable!(), Props)
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn invalid_dimensions_fail_before_launch() {
        for value in [0., -1., f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for window in [
                Window::new("test").size(value, 1.),
                Window::new("test").size(1., value),
                Window::new("test").min_size(value, 1.),
                Window::new("test").min_size(1., value),
            ] {
                let error = window.try_run(|_, ()| unreachable!()).unwrap_err();
                assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
            }
        }
    }

    #[test]
    fn successful_open_reports_started_after_mount() {
        use gpui::IntoElement;
        let app = gpui::TestAppContext::single();
        let result = Rc::new(Cell::new(None));
        app.update(|cx| {
            gpui_base::init(cx);
            let application = Application::new()
                .window(Window::new("one"), |_, ()| gpui::div().into_any_element())
                .window_with(
                    Window::new("two"),
                    |_, label: String| label.into_any_element(),
                    String::from("second"),
                );
            start(cx, application.windows, result.clone());
            assert!(result.take().is_none());
        });
        app.run_until_parked();
        result.take().unwrap().unwrap();
        app.update(|cx| assert_eq!(cx.windows().len(), 2));
    }

    #[test]
    fn all_options_are_validated_before_starting() {
        assert_eq!(
            Application::new().try_run().unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let error = Application::new()
            .window(Window::new("one"), |_, ()| unreachable!())
            .window(Window::new("two").min_size(10., 0.), |_, ()| unreachable!())
            .try_run()
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    }

    #[test]
    fn failed_open_reports_native_cause() {
        let app = gpui::TestAppContext::single();
        let result = Rc::new(Cell::new(None));
        app.update(|cx| {
            let error = io::Error::other("no display");
            use gpui::IntoElement;
            gpui_base::init(cx);
            let mut app = Application::new()
                .window(Window::new("one"), |_, ()| gpui::div().into_any_element());
            app.windows.push(Pending {
                window: Window::new("two"),
                open: Box::new(move |_, _| gpui::Task::ready(Err(error.into()))),
            });
            start(cx, app.windows, result.clone());
        });
        app.run_until_parked();
        assert!(
            result
                .take()
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("no display")
        );
    }
}
