//! Explicit OS-wide shortcuts. The application owns dispatch, not the focused view.
use super::{Lifecycle, desktop, menu};
use crate::Task;
use async_channel::Sender;
use gpui::{App, Keystroke, OperatingSystem};
use std::{
    cell::RefCell,
    io,
    rc::{Rc, Weak},
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

/// A request for a single global shortcut. This does not install a keyboard listener.
pub struct GlobalShortcut {
    trigger: String,
    action: String,
    description: String,
}

impl GlobalShortcut {
    /// GPUI notation, e.g. `ctrl-alt-k`. The action goes to `Application::on_action`.
    pub fn new(trigger: impl Into<String>, action: impl Into<String>) -> Self {
        let action = action.into();
        Self {
            trigger: trigger.into(),
            description: action.clone(),
            action,
        }
    }

    /// Text shown by a desktop portal when requesting consent.
    pub fn description(mut self, value: impl Into<String>) -> Self {
        self.description = value.into();
        self
    }

    /// Request registration from an explicit user action. Keep the returned handle
    /// alive; losing the component before the result arrives releases the shortcut.
    pub fn register<S: 'static, R: Into<Task<S>>>(
        self,
        apply: impl FnOnce(&mut S, io::Result<ShortcutHandle>) -> R + 'static,
    ) -> Task<S> {
        Task::scoped_foreground(
            move |cx| {
                let request = self.reserve(cx);
                let app = cx.to_async();
                async move {
                    let binding = request?;
                    let (tx, rx) = async_channel::bounded(32);
                    let lease = platform_register(&binding.key, &self, tx, &app).await?;
                    app.update(|cx| binding.attach(cx, lease, rx))
                }
            },
            apply,
        )
    }

    fn parse(&self, os: OperatingSystem) -> io::Result<Keystroke> {
        let invalid = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected an action, description and a modified letter, digit or space, e.g. ctrl-alt-k",
            )
        };
        if !menu::valid_label(&self.action)
            || !menu::valid_label(&self.description)
            || self.trigger.contains('>')
        {
            return Err(invalid());
        }
        let key = Keystroke::parse_with_os(&self.trigger, os).map_err(|_| invalid())?;
        let m = key.modifiers;
        let primary = if os == OperatingSystem::Mac {
            m.platform
        } else {
            m.control
        };
        // Never shadow the document commands (including Save As) or bare typing.
        if m.function
            || !(m.control || m.alt || m.platform)
            || (primary
                && !m.alt
                && !(m.control && m.platform)
                && matches!(key.key.as_str(), "n" | "o" | "s"))
            || !(key.key == "space"
                || (key.key.len() == 1 && key.key.as_bytes()[0].is_ascii_alphanumeric()))
        {
            return Err(invalid());
        }
        Ok(key)
    }

    fn reserve(&self, cx: &mut App) -> io::Result<Rc<Binding>> {
        if !desktop::has_handler(cx) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "global shortcuts require on_action",
            ));
        }
        if !running(cx) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let os = cx.platform_info().os;
        let key = self.parse(os)?;
        if !cx.has_global::<Registry>() {
            cx.set_global(Registry::default());
            cx.on_app_quit(|cx| {
                for binding in cx
                    .remove_global::<Registry>()
                    .0
                    .into_iter()
                    .filter_map(|r| r.upgrade())
                {
                    binding.release();
                }
                async {}
            })
            .detach();
        }
        let registry = &mut cx.global_mut::<Registry>().0;
        registry.retain(|entry| entry.strong_count() != 0);
        if registry
            .iter()
            .filter_map(Weak::upgrade)
            .any(|r| r.key == key && !r.released.get())
        {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let binding = Rc::new(Binding {
            label: RefCell::new(key.unparse(os)),
            key,
            action: self.action.clone(),
            released: Default::default(),
            lease: RefCell::new(None),
        });
        registry.push(Rc::downgrade(&binding));
        Ok(binding)
    }
}

/// A UI-thread registration. Dropping the handle also unregisters it.
#[must_use = "keep the handle alive while the global shortcut should work"]
pub struct ShortcutHandle(Rc<Binding>);

impl ShortcutHandle {
    /// The portal may assign a different key or change the binding later.
    pub fn trigger(&self) -> String {
        self.0.label.borrow().clone()
    }
    pub fn is_active(&self) -> bool {
        !self.0.released.get()
    }
    pub fn unregister(self) {
        self.0.release();
    }
}
impl Drop for ShortcutHandle {
    fn drop(&mut self) {
        self.0.release();
    }
}

#[derive(Default)]
struct Registry(Vec<Weak<Binding>>);
impl gpui::Global for Registry {}

struct Binding {
    key: Keystroke,
    action: String,
    label: RefCell<String>,
    released: std::cell::Cell<bool>,
    lease: RefCell<Option<Lease>>,
}

struct Lease {
    label: Option<String>,
    cleanup: Option<Box<dyn FnOnce()>>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(cleanup) = self.cleanup.take() {
            cleanup();
        }
    }
}

enum Event {
    Pressed,
    #[cfg(any(target_os = "linux", test))]
    Changed(String),
}

fn running(cx: &App) -> bool {
    cx.try_global::<Lifecycle>()
        .is_some_and(|s| s.started && !s.quit_requested)
}

impl Binding {
    fn release(&self) {
        self.released.set(true);
        self.lease.borrow_mut().take();
    }

    fn attach(
        self: Rc<Self>,
        cx: &mut App,
        mut lease: Lease,
        rx: async_channel::Receiver<Event>,
    ) -> io::Result<ShortcutHandle> {
        if !running(cx) || self.released.get() {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if let Some(label) = lease.label.take() {
            self.label.replace(label);
        }
        self.lease.replace(Some(lease));
        // A distinct channel per lease prevents late events from reaching a new
        // registration, including when it uses the same shortcut and action.
        let weak = Rc::downgrade(&self);
        cx.spawn(async move |cx| {
            while let Ok(event) = rx.recv().await {
                let Some(owner) = weak.upgrade().filter(|r| !r.released.get()) else {
                    return;
                };
                match event {
                    Event::Pressed => cx.update(|cx| desktop::dispatch(cx, &owner.action)),
                    #[cfg(any(target_os = "linux", test))]
                    Event::Changed(label) => {
                        owner.label.replace(label);
                    }
                }
            }
            if let Some(owner) = weak.upgrade() {
                owner.release();
            }
        })
        .detach();
        Ok(ShortcutHandle(self))
    }
}

async fn platform_register(
    key: &Keystroke,
    _request: &GlobalShortcut,
    tx: Sender<Event>,
    _app: &gpui::AsyncApp,
) -> io::Result<Lease> {
    #[cfg(target_os = "macos")]
    return macos::register(key, tx);
    #[cfg(windows)]
    return windows::register(key, tx);
    #[cfg(target_os = "linux")]
    return linux::register(key, _request, tx, _app).await;
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    {
        let _ = (key, tx);
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests;
