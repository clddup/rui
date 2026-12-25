//! Desktop runtime for applications compiled with `rui-build`.
use gpui::App;
use std::rc::Rc;

mod assets;
mod bindings;
pub use assets::Assets;
mod command;
pub use rui_contract::Command;
mod context;
pub use context::{context, provide, provide_eq};
mod controls;
pub mod icon;
pub use icon as Icon;
mod image;
pub use image::Image;
mod live;
mod projection;
pub use projection::Memo;
mod runtime;
mod store;
pub use store::Store;
mod style;
mod styles;
mod task;
mod window;
pub use styles::Styles;
pub use window::{
    AppIdentity, Application, CloseGuard, Desktop, GlobalShortcut, LoginStatus, Menu, MenuItem,
    Notification, ShortcutHandle, Tray, TrayStatus, Window, WindowHandle, WindowState,
};
pub mod clipboard;
pub mod dialogs;
pub mod elements;
pub mod motion;
pub use task::{Task, Update};

#[doc(hidden)]
pub mod __private {
    #[cfg(feature = "binding-probe")]
    pub use crate::bindings::binding_probe;
    pub use crate::bindings::{BindingPlan, FieldRef, TextBinding, record_read};
    #[cfg(feature = "binding-probe")]
    pub use crate::projection::take_notifications as take_projection_notifications;
    #[cfg(feature = "binding-probe")]
    pub use crate::runtime::take_boundary_paints;
    pub mod styled {
        pub use crate::style::{absolute, length, lines, weight};
        pub use gpui::{Styled, rgb};
    }
    pub use crate::live::live;
    pub use crate::runtime::{Root, Scope, View, bind, text};
    pub use crate::styles::{Rule, Utilities, Utility};
    pub use crate::{__rui_builder_props as builder_props, __rui_literal_props as literal_props};
    pub use gpui_base::init;
    pub use rui_style as style;
    pub use typed_builder;

    pub const fn check_build_version(version: Option<&str>) {
        let Some(version) = version else {
            panic!(
                "missing Rui build version: call rui_build::build() with the matching Rui toolchain"
            );
        };
        let runtime = env!("CARGO_PKG_VERSION").as_bytes();
        let build = version.as_bytes();
        let mut i = 0;
        while i < runtime.len() && i < build.len() && runtime[i] == build[i] {
            i += 1;
        }
        assert!(
            i == runtime.len() && i == build.len(),
            concat!(
                "Rui version mismatch: use rui, rui-build and rui-kit from the same release (expected ",
                env!("CARGO_PKG_VERSION"),
                ")"
            )
        );
    }
}

// An opt-in component exports the builder macro alongside the type named Props.
// Both paths evaluate expressions once, in template order, before entering the child.
#[doc(hidden)]
#[macro_export]
macro_rules! __rui_literal_props {
    ($props:expr) => {
        $props
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __rui_builder_props {
    ($ty:ident { $($name:ident: $value:expr),* $(,)? }) => {
        $ty::builder()$(.$name($value))*.finish_props()
    };
}

/// GPUI adapter API for authors of native controls, not required by templates.
pub mod native {
    /// Opt-in construction protocol for native component modules with defaults.
    pub use crate::__rui_builder_props as builder_props;
    pub use crate::define_controls;
    pub use crate::runtime::{Factory, Root, Scope, View, root_factory};
    pub use gpui;
    pub use gpui_base::init;
    pub use rui_style::{InlineColor, InlineProperty};
    pub use typed_builder;

    /// Build a UI-thread handler for a native control. Capture weak entities when
    /// storing a callback in the entity it updates; request redraws explicitly.
    pub fn callback<T>(handler: impl Fn(T, &mut gpui::App) + 'static) -> crate::Callback<T> {
        crate::Callback(std::rc::Rc::new(handler))
    }
}

/// Declare the generated component modules in the consuming crate.
#[macro_export]
macro_rules! components {
    () => {
        const _: () =
            $crate::__private::check_build_version(::core::option_env!("RUI_BUILD_VERSION"));
        include!(concat!(env!("OUT_DIR"), "/rui/components.generated.rs"));
    };
}

type Handler<T> = dyn Fn(T, &mut App);
/// A typed handler. Cloning a handle never clones the payload.
/// Template event bindings hold a weak reference to the declaring instance.
pub struct Callback<T = ()>(Rc<Handler<T>>);

impl<T> Callback<T> {
    /// Create a standalone handler, for example for root props. Unlike a template
    /// binding, it has no weak owner and does not request a redraw. Captures
    /// live until the last handle, including any queued by [Self::send], drops.
    pub fn new(handler: impl Fn(T) + 'static) -> Self {
        Self(Rc::new(move |value, _| handler(value)))
    }

    /// Dispatch on the UI thread. Template bindings ignore unmounted owners.
    pub fn emit(&self, value: T, cx: &mut App) {
        (self.0)(value, cx);
    }
}

impl<T> Clone for Callback<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

#[test]
fn standalone_callback_moves_payloads_and_keeps_queued_captures_alive() {
    use gpui::{AppContext, TestAppContext};
    use std::cell::RefCell;

    struct Payload(u8);
    let received = Rc::new(RefCell::new(Vec::new()));
    let events = received.clone();
    let callback = Callback::new(move |value: Payload| events.borrow_mut().push(value.0));
    let app = TestAppContext::single();
    app.update(|cx| {
        callback.emit(Payload(1), cx);
        let send = callback.send(Payload(2));
        drop(callback);
        cx.new(|cx| {
            let mut instance = task::Instance::new((), None);
            send.start(&mut instance, cx);
            instance
        });
        assert_eq!(*received.borrow(), [1]);
    });
    assert_eq!(*received.borrow(), [1, 2]);
    assert_eq!(Rc::strong_count(&received), 1);
}

/// Owned content passed to a component's default or named slot.
#[derive(Default)]
pub struct Children(smallvec::SmallVec<[gpui::AnyElement; 1]>);

impl Children {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Self(smallvec::SmallVec::with_capacity(capacity))
    }
    pub fn push(&mut self, view: native::View) {
        self.0.push(view);
    }

    /// Pass slot content to a native GPUI parent without materializing a
    /// temporary Vec for a single child.
    pub fn into_views(self) -> impl IntoIterator<Item = native::View> {
        self.0
    }

    // Generated slots and keyed loops already own their output. Transfer
    // it wholesale unless there are siblings or a larger reservation.
    #[doc(hidden)]
    pub fn __append(&mut self, other: Self) {
        if self.is_empty() && self.0.capacity() <= other.0.capacity() {
            *self = other;
        } else {
            self.0.extend(other.0);
        }
    }
}

impl Extend<native::View> for Children {
    fn extend<I: IntoIterator<Item = native::View>>(&mut self, nodes: I) {
        self.0.extend(nodes);
    }
}

impl IntoIterator for Children {
    type Item = native::View;
    type IntoIter = std::vec::IntoIter<Self::Item>;
    fn into_iter(self) -> Self::IntoIter {
        // Existing native consumers may rely on the concrete Vec iterator.
        self.0.into_vec().into_iter()
    }
}
