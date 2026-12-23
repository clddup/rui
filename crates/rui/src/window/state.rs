use super::{Window, WindowHandle, missing};
use crate::Task;
use std::{future::ready, io};

/// A point-in-time observation, not a subscription. Viewport dimensions
/// are logical pixels; multiply by `scale_factor` for device pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct WindowState {
    pub width: f32,
    pub height: f32,
    pub scale_factor: f32,
    pub active: bool,
    pub fullscreen: bool,
    pub maximized: bool,
}

impl WindowState {
    fn read(window: &gpui::Window) -> Self {
        let size = window.viewport_size();
        Self {
            width: size.width.into(),
            height: size.height.into(),
            scale_factor: window.scale_factor(),
            active: window.is_window_active(),
            fullscreen: window.is_fullscreen(),
            maximized: window.is_maximized(),
        }
    }
}

fn rename(window: &mut gpui::Window, title: &str) -> io::Result<()> {
    if title.contains('\0') {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid window title",
        ));
    }
    window.set_window_title(title);
    Ok(())
}

// Keep the two targeting modes in sync for GPUI's fire-and-forget requests.
macro_rules! native_request {
    ($name:ident, $method:ident, $description:literal) => {
        impl Window {
            #[doc = $description]
            /// Targets the component's own window. Success means submitted, not completed.
            pub fn $name<S: 'static, R: Into<Task<S>>>(
                apply: impl FnOnce(&mut S, io::Result<()>) -> R + 'static,
            ) -> Task<S> {
                Task::in_window(
                    missing(),
                    |window, _| {
                        window.$method();
                        ready(Ok(()))
                    },
                    apply,
                )
            }
        }

        impl WindowHandle {
            #[doc = $description]
            /// Targets this window, or returns `NotFound` if closed.
            /// Success means submitted, not completed.
            pub fn $name<S: 'static, R: Into<Task<S>>>(
                &self,
                apply: impl FnOnce(&mut S, io::Result<()>) -> R + 'static,
            ) -> Task<S> {
                self.request(
                    |window, _| {
                        window.$method();
                        Ok(())
                    },
                    apply,
                )
            }
        }
    };
}

native_request!(minimize, minimize_window, "Request minimization.");
native_request!(
    zoom,
    zoom_window,
    "Request native zoom. On Windows this only maximizes."
);
native_request!(
    toggle_fullscreen,
    toggle_fullscreen,
    "Request a fullscreen toggle."
);

impl Window {
    /// Request a title change on the component's own window, even if it lost focus.
    pub fn set_title<S: 'static, R: Into<Task<S>>>(
        title: impl Into<String>,
        apply: impl FnOnce(&mut S, io::Result<()>) -> R + 'static,
    ) -> Task<S> {
        let title = title.into();
        Task::in_window(
            missing(),
            move |window, _| ready(rename(window, &title)),
            apply,
        )
    }

    /// Read the component's own window, not whichever one currently has focus.
    pub fn snapshot<S: 'static, R: Into<Task<S>>>(
        apply: impl FnOnce(&mut S, io::Result<WindowState>) -> R + 'static,
    ) -> Task<S> {
        Task::in_window(
            missing(),
            |window, _| ready(Ok(WindowState::read(window))),
            apply,
        )
    }
}

impl WindowHandle {
    /// Request a title change on this specific window.
    pub fn set_title<S: 'static, R: Into<Task<S>>>(
        &self,
        title: impl Into<String>,
        apply: impl FnOnce(&mut S, io::Result<()>) -> R + 'static,
    ) -> Task<S> {
        let title = title.into();
        self.request(move |window, _| rename(window, &title), apply)
    }

    /// Read this specific window, or return `NotFound` if it has closed.
    pub fn snapshot<S: 'static, R: Into<Task<S>>>(
        &self,
        apply: impl FnOnce(&mut S, io::Result<WindowState>) -> R + 'static,
    ) -> Task<S> {
        self.request(|window, _| Ok(WindowState::read(window)), apply)
    }
}
