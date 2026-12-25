//! Implementation contract with rui-build, not part of the application API.
#[path = "mount.rs"]
mod mount;
use crate::elements::click::{Pointer, PointerSession};
use crate::{Callback, Children, Task, task::Instance};
#[path = "input.rs"]
mod input;
#[path = "lazy.rs"]
mod lazy;
#[path = "retained.rs"]
mod retained;
pub use lazy::LazyScope;
#[cfg(feature = "binding-probe")]
pub use retained::take_boundary_paints;
pub type View = AnyElement;
use gpui::{AnyElement, App, Context, Entity, SharedString, WeakEntity, Window, prelude::*};

use std::{cell::Cell, collections::HashMap, fmt, rc::Rc};

pub type Component<P> = fn(&mut Scope<'_>, P) -> AnyElement;

// Keep short paths out of a temporary String. Only internal strings and
// integers are formatted here: overlong paths can be formatted again safely.
fn element_key(args: fmt::Arguments<'_>) -> SharedString {
    use std::io::Write;
    let mut bytes = [0; 64];
    let mut out = bytes.as_mut_slice();
    if out.write_fmt(args).is_err() {
        return fmt::format(args).into();
    }
    let left = out.len();
    SharedString::from(std::str::from_utf8(&bytes[..bytes.len() - left]).expect("formatted UTF-8"))
}

// Generated each blocks borrow the key expression exactly once, before moving
// the item. Method resolution selects the by-value implementations below for
// built-ins and auto-borrows the wrapper for all other ToString keys.
pub struct RowKey<'a, T: ?Sized>(pub &'a T);

pub trait EncodeRowKey {
    type Key: AsRef<str>;
    fn encode(self) -> Self::Key;
}

impl<T: ToString + ?Sized> EncodeRowKey for &RowKey<'_, T> {
    type Key = String;
    fn encode(self) -> String {
        self.0.to_string()
    }
}

macro_rules! integer_row_keys {
    ($($ty:ty),*) => {$(
        impl EncodeRowKey for RowKey<'_, $ty> {
            type Key = SharedString;
            fn encode(self) -> SharedString {
                element_key(format_args!("{}", self.0))
            }
        }
    )*};
}

integer_row_keys!(
    usize, isize, u8, i8, u16, i16, u32, i32, u64, i64, u128, i128
);

impl EncodeRowKey for RowKey<'_, str> {
    type Key = SharedString;
    fn encode(self) -> SharedString {
        SharedString::new(self.0)
    }
}

impl EncodeRowKey for RowKey<'_, SharedString> {
    type Key = SharedString;
    fn encode(self) -> SharedString {
        self.0.clone()
    }
}

impl<'a, T: ?Sized + 'a> EncodeRowKey for RowKey<'_, &'a T>
where
    RowKey<'a, T>: EncodeRowKey<Key = SharedString>,
{
    type Key = SharedString;
    fn encode(self) -> SharedString {
        RowKey(*self.0).encode()
    }
}

impl EncodeRowKey for RowKey<'_, String> {
    type Key = SharedString;
    fn encode(self) -> SharedString {
        SharedString::new(self.0)
    }
}

/// Cloneable handle to an explicitly per-render root input factory.
pub struct Factory<P> {
    render: Component<P>,
    make: Rc<dyn Fn() -> P>,
}

impl<P> Clone for Factory<P> {
    fn clone(&self) -> Self {
        Self {
            render: self.render,
            make: self.make.clone(),
        }
    }
}

/// Use with `window_with` or `Root::mount_with` for non-Clone inputs.
/// The factory runs on every render. Capture persistent sources outside it.
pub fn root_factory<P: 'static>(
    render: Component<P>,
    make: impl Fn() -> P + 'static,
) -> (Component<Factory<P>>, Factory<P>) {
    (
        |scope, f| (f.render)(scope, (f.make)()),
        Factory {
            render,
            make: Rc::new(make),
        },
    )
}

/// A Rui component hosted in a GPUI window.
pub struct Root<P> {
    pub(crate) watch: Option<crate::store::Watch>,
    pointer: PointerSession,
    component: Component<P>,
    props: Box<dyn Fn() -> P>,
    path: String,
    hover: HashMap<String, Hover>,
}

impl<P: 'static> Root<P> {
    pub fn new(component: Component<P>) -> Self
    where
        P: Default + Clone,
    {
        Self {
            watch: None,
            pointer: Default::default(),
            component,
            path: String::with_capacity(64),
            hover: HashMap::new(),
            props: {
                let initial = std::cell::OnceCell::new();
                Box::new(move || initial.get_or_init(P::default).clone())
            },
        }
    }

    /// Host an explicit root input, cloned on every render.
    pub fn with_props(component: Component<P>, props: P) -> Self
    where
        P: Clone,
    {
        Self {
            watch: None,
            pointer: Default::default(),
            component,
            path: String::with_capacity(64),
            hover: HashMap::new(),
            props: Box::new(move || props.clone()),
        }
    }

    /// Use the same focus traversal and key bindings in test and application windows.
    pub fn mount(
        component: Component<P>,
        window: &mut Window,
        cx: &mut Context<gpui_base::Root>,
    ) -> gpui_base::Root
    where
        P: Default + Clone,
    {
        Self::new(component).attach(window, cx)
    }

    /// Mount a component with explicit root props, cloned for each render.
    pub fn mount_with(
        component: Component<P>,
        props: P,
        window: &mut Window,
        cx: &mut Context<gpui_base::Root>,
    ) -> gpui_base::Root
    where
        P: Clone,
    {
        Self::with_props(component, props).attach(window, cx)
    }

    pub(crate) fn attach(
        self,
        window: &mut Window,
        cx: &mut Context<gpui_base::Root>,
    ) -> gpui_base::Root {
        #[cfg(rui_live)]
        crate::live::preview::watch(cx);
        crate::primitives::layer::init(cx);
        let root = cx.new(|_| self);
        gpui_base::Root::new(root, window, cx)
    }
}

impl<P: 'static> Render for Root<P> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.path.clear();
        self.path.push_str("rui");
        let props = crate::context::root(|| crate::store::untracked(&self.props));
        let epoch = Rc::<crate::store::BuildEpoch>::default();
        let (view, reads) = crate::store::capture_in(&epoch, &self.watch, || {
            crate::context::root(|| {
                crate::live::render(cx, |cx| {
                    (self.component)(
                        &mut Scope {
                            window,
                            cx,
                            path: &mut self.path,
                            hover: &mut self.hover,
                            epoch: &epoch,
                            mounts: None,
                            pointer: self.pointer.handle(),
                            root: true,
                            inside_boundary: false,
                            in_slot: false,
                        },
                        props,
                    )
                })
            })
        });
        // Don't keep a pathological user key alive for the window lifetime.
        if self.path.capacity() > 1024 {
            self.path.shrink_to(64);
        }
        reads.install(self, window, cx, |root| &mut root.watch);
        self.hover
            .retain(|_, entry| std::mem::take(&mut entry.seen));
        self.pointer.wrap(view, epoch, window, cx)
    }
}

// GPUI remembers the last on_hover value for the button's lifetime, even
// when styles temporarily remove its listener. Mirror that lifetime without
// changing element IDs (which would lose focus and pending mouse presses).
#[derive(Default)]
struct Hover {
    inside: Rc<Cell<bool>>,
    seen: bool,
}

/// Sibling components can share a type, but never a path. GPUI assigns IDs
/// during element layout, after our template call stack has already unwound.
pub struct Scope<'a> {
    mounts: Option<&'a mut mount::MountSet>,
    pub(crate) pointer: &'a Pointer,
    epoch: &'a Rc<crate::store::BuildEpoch>,
    window: &'a mut Window,
    cx: &'a mut App,
    path: &'a mut String,
    hover: &'a mut HashMap<String, Hover>,
    // Slot content is built in its declaring scope, not in its visual parent.
    // Call path depth therefore cannot identify the root command container.
    root: bool,
    // A GPUI replay relocates only its own ranges, not those of a nested
    // cached view. Keep a single replay owner for each painted subtree.
    inside_boundary: bool,
    // A slot receiver can discard its Children without unmounting the
    // declaring component. Descendants must be visited even on those frames.
    in_slot: bool,
}

impl Scope<'_> {
    // Reborrow instead of a closure: slot expressions retain Rust control flow.
    #[doc(hidden)]
    pub fn slot_scope(&mut self) -> Scope<'_> {
        Scope {
            epoch: self.epoch,
            mounts: self.mounts.as_deref_mut(),
            pointer: self.pointer,
            window: self.window,
            cx: self.cx,
            path: self.path,
            hover: self.hover,
            root: self.root,
            inside_boundary: self.inside_boundary,
            in_slot: true,
        }
    }

    pub(crate) fn inside_boundary(&self) -> bool {
        self.inside_boundary
    }

    pub(crate) fn button_hover(&mut self, animated: bool) -> Option<Rc<Cell<bool>>> {
        let entry = match self.hover.get_mut(self.path.as_str()) {
            Some(entry) if animated || entry.inside.get() => entry,
            None if animated => self.hover.entry(self.path.to_owned()).or_default(),
            _ => return None,
        };
        entry.seen = true;
        Some(entry.inside.clone())
    }

    /// A native control's local entity. Use a distinct, stable site for each
    /// slot within this control. The enclosing component and row key are implicit.
    /// The window retains the entity only across consecutive renders of this slot.
    pub fn native_state<T: 'static>(
        &mut self,
        site: usize,
        init: impl FnOnce(&mut Window, &mut Context<T>) -> T,
    ) -> Entity<T> {
        let id = element_key(format_args!("{}/native/{site}", self.path));
        self.keyed(id, init)
    }

    /// Read or synchronize local state during a real build. This uses the
    /// same slot as native_state. Synchronization is skipped on replay, does
    /// not notify, and must depend only on declared inputs and this slot.
    /// Notify the entity for changes made outside rendering.
    pub fn native_slot<T: 'static, R>(
        &mut self,
        site: usize,
        init: impl FnOnce(&mut Window, &mut Context<T>) -> T,
        sync: impl FnOnce(&mut T) -> R,
    ) -> (Entity<T>, R) {
        let entity = self.native_state(site, init);
        let result = entity.update(self.cx, |value, _| sync(value));
        (entity, result)
    }

    /// Unlike arbitrary window access, scale participates in cache validity.
    pub fn scale_factor(&self) -> f32 {
        self.window.scale_factor()
    }

    /// Reuse a native view whose outer layout does not require measuring its
    /// children. Use a distinct site, just as for [Self::native_state].
    ///
    /// Synchronize **all** inputs every render, including event targets. Return
    /// true if the painted result may differ. The uncached view must request
    /// the same size as `layout`. Resolve context and Store reads in the caller,
    /// not in the deferred native render. Cached listeners must look up current
    /// callbacks through a weak owner rather than capture a previous frame.
    pub fn retained<T: gpui::Render + 'static>(
        &mut self,
        site: usize,
        layout: gpui::StyleRefinement,
        init: impl FnOnce(&mut Window, &mut Context<T>) -> T,
        sync: impl FnOnce(&mut T) -> bool,
    ) -> View {
        let (view, changed) = self.native_slot(site, init, sync);
        if changed || self.inside_boundary {
            // Show new inputs in this frame; notifying here would enqueue another.
            view.into_any_element()
        } else {
            gpui_base::cached_unless_a11y(view.into(), layout, self.window)
        }
    }

    /// Borrow the current GPUI contexts to construct a native control.
    /// This marks the enclosing boundary for real builds: window dependencies
    /// cannot be inferred. Prefer native_slot for local data synchronization.
    /// Do not emit callbacks into the rendering owner here: dispatch from
    /// event handlers instead, after the owner's mutable borrow has ended.
    pub fn with_context<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        if self.inside_boundary {
            crate::store::require_render();
        }
        f(self.window, self.cx)
    }

    pub(crate) fn is_a11y_active(&self) -> bool {
        self.window.is_a11y_active()
    }

    pub(crate) fn owner(&self) -> gpui::EntityId {
        self.window.current_view()
    }

    pub(crate) fn app(&mut self) -> &mut App {
        self.cx
    }

    /// Construct nested content, including children passed through slots.
    pub fn child<P>(&mut self, site: usize, component: Component<P>, props: P) -> AnyElement {
        self.invoke(site, component, props, false)
    }

    // A part can be replaced at a fixed site. Keep unlike templates from
    // inheriting each other's nested editors, focus handles or State slots.
    pub(crate) fn part<P, F: Fn(&mut Scope<'_>, P) -> AnyElement + 'static>(
        &mut self,
        site: usize,
        template: (std::any::TypeId, &'static str),
        component: &F,
        props: P,
    ) -> AnyElement {
        self.nested(format_args!("/part/{site}/{template:?}"), false, |scope| {
            component(scope, props)
        })
    }

    /// Delegate the entire returned view to one component, preserving its
    /// eligibility for initial menu focus. Use `child` for nested content.
    pub fn returned<P>(&mut self, site: usize, component: Component<P>, props: P) -> AnyElement {
        self.invoke(site, component, props, self.root)
    }

    fn invoke<P>(
        &mut self,
        site: usize,
        component: Component<P>,
        props: P,
        root: bool,
    ) -> AnyElement {
        self.nested(format_args!("/{site}"), root, |scope| {
            component(scope, props)
        })
    }

    // Borrow one scratch path for the render traversal. Only IDs that outlive
    // construction need an owned copy. Unwind safely if a component catches a
    // panic from one of its children and continues rendering siblings.
    fn nested<R>(
        &mut self,
        suffix: fmt::Arguments<'_>,
        root: bool,
        render: impl FnOnce(&mut Scope<'_>) -> R,
    ) -> R {
        struct Restore<'a>(&'a mut String, usize);
        impl Drop for Restore<'_> {
            fn drop(&mut self) {
                self.0.truncate(self.1);
            }
        }
        let len = self.path.len();
        let restore = Restore(self.path, len);
        fmt::write(restore.0, suffix).expect("writing to a String cannot fail");
        render(&mut Scope {
            epoch: self.epoch,
            mounts: self.mounts.as_deref_mut(),
            pointer: self.pointer,
            hover: self.hover,
            window: self.window,
            cx: self.cx,
            path: restore.0,
            inside_boundary: self.inside_boundary,
            in_slot: self.in_slot,
            root,
        })
    }

    pub(crate) fn is_root_element(&self) -> bool {
        self.root
    }

    /// Stable within this component and keyed row. Use a distinct site per native animation.
    pub fn motion_id(&self, site: usize) -> SharedString {
        element_key(format_args!("{}/motion/{site}", self.path))
    }

    /// Sample on every render, including while hidden. Only build content when
    /// `should_render()` is true. The caller owns input and focus during exit.
    pub fn presence(
        &mut self,
        site: usize,
        show: bool,
        policy: crate::motion::Transition,
    ) -> crate::motion::PresenceSample {
        crate::store::require_render();
        crate::motion::Presence::new(self.motion_id(site), show)
            .transition(policy)
            .sample(self.window, self.cx)
    }

    /// Run a single keyed block in its parent's child buffer, without a row list.
    #[doc(hidden)]
    pub fn with_key(&mut self, site: usize, key: &str, render: impl FnOnce(&mut Scope<'_>)) {
        self.nested(
            format_args!("/key/{site}/{}:{key}", key.len()),
            false,
            render,
        );
    }

    pub fn click_id(&self, site: usize) -> SharedString {
        element_key(format_args!("{}/click/{site}", self.path))
    }

    /// Validate all keys before mounting even the first row. A bad response
    /// should not panic the whole app or let two rows edit the same state.
    #[doc(hidden)]
    pub fn rows<T, K: AsRef<str>>(
        &mut self,
        site: usize,
        items: impl Iterator<Item = (K, T)>,
        mut render: impl FnMut(&mut Scope<'_>, T, &mut Children),
    ) -> Children {
        let items: Vec<_> = items.collect();
        let mut keys = std::collections::HashSet::with_capacity(items.len());
        for (key, _) in &items {
            if !keys.insert(key.as_ref()) {
                let message = format!("Rui: duplicate key in each block at {}/{site}", self.path);
                eprintln!("{message}");
                let mut error = Children::default();
                error.push(gpui::div().child(message).into_any_element());
                return error;
            }
        }
        drop(keys);
        let mut nodes = Children::with_capacity(items.len());
        for (key, item) in items {
            let key = key.as_ref();
            // Length-prefix user keys: '/', ':' and nested paths remain unambiguous.
            self.nested(
                format_args!("/each/{site}/{}:{key}", key.len()),
                false,
                |scope| render(scope, item, &mut nodes),
            );
        }
        nodes
    }

    #[doc(hidden)]
    pub fn with_state<P, S: 'static>(
        &mut self,
        props: P,
        init: fn(&P) -> S,
        render: impl FnOnce(&S, P, &mut Scope<'_>, WeakEntity<Instance<S>>) -> AnyElement,
    ) -> AnyElement {
        self.with_instance(props, init, |instance, props, scope, owner| {
            instance.publication = crate::task::Publication::Plain;
            render(&instance.state, props, scope, owner)
        })
    }

    pub(crate) fn with_instance<P, S: 'static>(
        &mut self,
        props: P,
        init: fn(&P) -> S,
        render: impl FnOnce(&mut Instance<S>, P, &mut Scope<'_>, WeakEntity<Instance<S>>) -> AnyElement,
    ) -> AnyElement {
        // use_keyed_state observes the entity on behalf of the current root.
        // Props and slot content are never retained in this state.
        let entity = self.keyed(SharedString::from(self.path.as_str()), |window, _| {
            Instance::new(init(&props), Some(window.window_handle()))
        });
        entity.update(self.cx, |instance, cx| {
            let owner = cx.weak_entity();
            render(
                instance,
                props,
                &mut Scope {
                    epoch: self.epoch,
                    mounts: self.mounts.as_deref_mut(),
                    pointer: self.pointer,
                    hover: self.hover,
                    window: self.window,
                    cx,
                    path: self.path,
                    root: self.root,
                    inside_boundary: self.inside_boundary,
                    in_slot: self.in_slot,
                },
                owner,
            )
        })
    }
}

fn dispatch<S: 'static, R: Into<Task<S>>>(
    owner: &WeakEntity<Instance<S>>,
    cx: &mut App,
    handler: impl FnOnce(&mut S) -> R,
) {
    // An event already in flight may outlive an unmounted owner.
    let _ = owner.update(cx, |instance, cx| instance.dispatch(cx, handler));
}

// Captures come from the render frame. The final payload comes from the
// control at dispatch time. () and (T,) distinguish even a unit payload.
pub trait IntoHandler<S, Captures, Args> {
    type Payload;
    fn bind(self, owner: WeakEntity<Instance<S>>, captures: Captures) -> Callback<Self::Payload>;
}

macro_rules! handlers {
    (@all [$($bound:tt)*]) => { handlers!($($bound)*); };
    (@all [$($bound:tt)*] $next:ident:$n:tt $(, $rest:ident:$i:tt)*) => {
        handlers!($($bound)*);
        handlers!(@all [$($bound)* $next:$n,] $($rest:$i),*);
    };
    ($($ty:ident : $index:tt),* $(,)?) => {
        impl<S: 'static, F, R, $($ty: Clone + 'static,)*> IntoHandler<S, ($($ty,)*), ()> for F
        where F: Fn(&mut S, $($ty,)*) -> R + 'static, R: Into<Task<S>> {
            type Payload = ();
            fn bind(self, owner: WeakEntity<Instance<S>>, _args: ($($ty,)*)) -> Callback {
                Callback(Rc::new(move |(), cx| dispatch(&owner, cx, |state| {
                    self(state, $(_args.$index.clone(),)*)
                })))
            }
        }
        impl<S: 'static, F, R, T, $($ty: Clone + 'static,)*> IntoHandler<S, ($($ty,)*), (T,)> for F
        where F: Fn(&mut S, $($ty,)* T) -> R + 'static, R: Into<Task<S>> {
            type Payload = T;
            fn bind(self, owner: WeakEntity<Instance<S>>, _args: ($($ty,)*)) -> Callback<T> {
                Callback(Rc::new(move |value, cx| dispatch(&owner, cx, |state| {
                    self(state, $(_args.$index.clone(),)* value)
                })))
            }
        }
    };
}
handlers!(@all [] A:0, B:1, C:2, D:3, E:4, G:5, H:6, I:7);

pub fn bind<S, C, A, F: IntoHandler<S, C, A>>(
    owner: &WeakEntity<Instance<S>>,
    handler: F,
    captures: C,
) -> Callback<F::Payload> {
    handler.bind(owner.clone(), captures)
}

#[cfg(test)]
pub(crate) fn listener(callback: Callback) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) {
    move |_, _, cx| callback.emit((), cx)
}

pub fn text(value: impl Into<SharedString>) -> View {
    value.into().into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outer_replay_cannot_leave_stale_native_paint_indices() {
        use gpui::{StyleRefinement, canvas, div, px};
        struct Inner;
        impl Render for Inner {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                canvas(
                    |_, _, _| (),
                    |_, (), w, _| {
                        PAINTS.update(|n| n + 1);
                        w.paint_layer(|_| ());
                    },
                )
                .size_full()
            }
        }
        thread_local! {
            static BUILDS: Cell<usize> = const { Cell::new(0) };
            static PAINTS: Cell<usize> = const { Cell::new(0) };
        }
        fn outer(scope: &mut Scope, _: usize) -> View {
            BUILDS.update(|n| n + 1);
            scope.retained(
                0,
                StyleRefinement::default().size_full(),
                |_, _| Inner,
                |_| false,
            )
        }
        fn host(scope: &mut Scope, stage: Rc<Cell<usize>>) -> View {
            div()
                .flex()
                .flex_col()
                .size_full()
                .child(
                    div()
                        .size(px(16.))
                        .when(stage.get() > 0, |d| d.bg(gpui::rgb(0x00ffaa))),
                )
                .child(scope.retained_component(80., outer, stage.get() / 2))
                .into_any_element()
        }
        let mut app = gpui::TestAppContext::single();
        let stage = Rc::new(Cell::new(0));
        let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(host, stage.clone(), w, cx));
        cx.run_until_parked();
        let mut refresh = |n| {
            stage.set(n);
            BUILDS.set(0);
            PAINTS.set(0);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
            BUILDS.get()
        };
        refresh(0);
        // Add a quad before the replayed parent without moving any bounds.
        assert_eq!(refresh(1), 0);
        assert_eq!(PAINTS.get(), 0);
        // A stale inner range now points at the quad and only half a layer.
        assert_eq!(refresh(2), 1);
        assert_eq!(PAINTS.get(), 1);
    }

    #[derive(Default)]
    struct Host {
        hide_first: bool,
        slots: [Option<WeakEntity<u32>>; 2],
    }

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut scope = Scope {
                epoch: &Default::default(),
                mounts: None,
                pointer: &Default::default(),
                window,
                cx,
                path: &mut "host".to_owned(),
                hover: &mut Default::default(),
                root: false,
                inside_boundary: false,
                in_slot: false,
            };
            for site in usize::from(self.hide_first)..2 {
                let slot = scope.native_state(site, |_, _| 0);
                self.slots[site] = Some(slot.downgrade());
                scope.with_context(|_, cx| slot.update(cx, |count, _| *count += 1));
            }
            gpui::div()
        }
    }

    #[test]
    fn inline_row_keys_match_textual_identity_and_fallback_runs_once() {
        struct Custom(Cell<usize>);
        impl std::fmt::Display for Custom {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.update(|n| n + 1);
                write!(f, "项/:{}", "长".repeat(60))
            }
        }
        let key = Custom(Cell::new(0));
        let encoded: String = RowKey(&key).encode();
        assert_eq!(key.0.get(), 1);
        assert_eq!(encoded, format!("项/:{}", "长".repeat(60)));
        let borrowed: SharedString = RowKey(&encoded.as_str()).encode();
        assert_eq!(borrowed.as_str(), encoded);
        let owned: SharedString = RowKey(&encoded).encode();
        assert_eq!(owned, borrowed);
        let nested: SharedString = RowKey(&&i128::MIN).encode();
        assert_eq!(nested.as_str(), i128::MIN.to_string());
        assert_eq!(RowKey(&u128::MAX).encode().as_str(), u128::MAX.to_string());
        assert_eq!(RowKey(&42u8).encode(), RowKey(&"42").encode());
    }

    #[test]
    fn element_keys_never_truncate_or_split_unicode() {
        for size in [63, 64, 65, 256] {
            let path = "a".repeat(size - "/click/0".len());
            let key = element_key(format_args!("{path}/click/{}", 0));
            assert_eq!(key.as_str(), format!("{path}/click/0"));
        }
        let head = "a".repeat(63);
        for suffix in ["中文/:", "中🦀/:"] {
            let key = element_key(format_args!("{head}{suffix}/input/{}", usize::MAX));
            assert_eq!(key.as_str(), format!("{head}{suffix}/input/{}", usize::MAX));
        }
    }

    #[test]
    fn slots_keep_one_child_inline_and_transfer_owned_row_buffers() {
        use gpui::{Div, div};
        let mut app = gpui::TestAppContext::single();
        let (_, cx) = app.add_window_view(|_, _| Host::default());
        cx.update(|_, _| {
            let mut slot = Children::with_capacity(1);
            assert!(slot.is_empty());
            slot.push(div().into_any_element());
            let mut parent = Children::with_capacity(1);
            parent.__append(slot);
            assert!(!parent.0.spilled());
            let mut views = parent.into_views().into_iter();
            assert!(views.next().unwrap().downcast_mut::<Div>().is_some());
            assert!(views.next().is_none());

            let mut rows = Children::with_capacity(3);
            let buffer = rows.0.as_ptr();
            let mut first = Children::default();
            first.push(text("header"));
            rows.__append(first);
            rows.__append(Children::default());
            rows.extend([div().into_any_element(), text("footer")]);
            let mut parent = Children::with_capacity(1);
            parent.__append(rows);
            assert_eq!(parent.0.as_ptr(), buffer);
            let mut iter: std::vec::IntoIter<View> = parent.into_iter();
            assert!(iter.next().unwrap().downcast_mut::<Div>().is_none());
            assert!(iter.next().unwrap().downcast_mut::<Div>().is_some());
            assert!(iter.next().unwrap().downcast_mut::<Div>().is_none());
            assert!(iter.next().is_none());
        });
    }

    #[test]
    fn keyed_paths_survive_nested_rows_and_unwinding() {
        use std::panic::{AssertUnwindSafe, catch_unwind};
        let mut app = gpui::TestAppContext::single();
        let (_, cx) = app.add_window_view(|_, _| Host::default());
        cx.update(|window, cx| {
            let mut scope = Scope {
                epoch: &Default::default(),
                mounts: None,
                pointer: &Default::default(),
                window,
                cx,
                path: &mut "rui".to_owned(),
                hover: &mut Default::default(),
                root: true,
                inside_boundary: false,
                in_slot: false,
            };
            let mut ids = Vec::new();
            for site in [1, 2] {
                scope.with_key(site, "项/:", |outer| {
                    assert!(!outer.is_root_element());
                    outer.with_key(3, ":", |inner| {
                        assert_eq!(
                            inner.click_id(0).as_str(),
                            format!("rui/key/{site}/5:项/:/key/3/1::/click/0")
                        );
                    });
                });
            }
            assert_eq!(scope.click_id(1).as_str(), "rui/click/1");
            let duplicates = [("a".to_owned(), ()), ("a".to_owned(), ())];
            let error = scope.rows(3, duplicates.into_iter(), |_, _, _| {
                panic!("mounted a row before validating keys")
            });
            assert_eq!(error.into_iter().len(), 1);
            let keys = ["项/:", "项"].into_iter().map(|key| (key.to_owned(), ()));
            scope.rows(3, keys, |child, _, _| {
                assert!(!child.is_root_element());
                let result = catch_unwind(AssertUnwindSafe(|| {
                    child.nested(format_args!("/99"), false, |_| panic!("test unwind"))
                }));
                assert!(result.is_err());
                child.rows(7, std::iter::once(("/".to_owned(), ())), |inner, _, _| {
                    ids.push(inner.click_id(1).to_string());
                });
            });
            assert_eq!(
                ids,
                [
                    "rui/each/3/5:项/:/each/7/1://click/1",
                    "rui/each/3/3:项/each/7/1://click/1",
                ]
            );
            assert_eq!(scope.click_id(1).as_str(), "rui/click/1");
            assert!(scope.is_root_element());
        });
    }

    #[test]
    fn native_slots_are_independent_and_release_when_not_rendered() {
        let mut app = gpui::TestAppContext::single();
        let (host, cx) = app.add_window_view(|_, _| Host::default());
        let [first, second] = cx.update(|_, cx| host.read(cx).slots.clone().map(Option::unwrap));
        assert_ne!(first, second);
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.hide_first = true;
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(first.upgrade().is_none());
        cx.update(|_, cx| {
            assert!(*second.upgrade().unwrap().read(cx) >= 2);
            host.update(cx, |host, cx| {
                host.hide_first = false;
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let [new_first, retained] = host.read(cx).slots.clone().map(Option::unwrap);
            assert_ne!(first, new_first);
            assert_eq!(second, retained);
        });
    }
}
