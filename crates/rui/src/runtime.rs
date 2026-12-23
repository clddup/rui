//! Implementation contract with rui-build, not part of the application API.
use crate::{Callback, Children, Task, task::Instance};
#[path = "input.rs"]
mod input;
pub type View = AnyElement;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, SharedString, WeakEntity, Window, prelude::*,
};

use std::{cell::Cell, collections::HashMap, fmt, rc::Rc};

pub type Component<P> = fn(&mut Scope<'_>, P) -> AnyElement;

/// A Rui component hosted in a GPUI window.
pub struct Root<P> {
    component: Component<P>,
    props: Box<dyn Fn() -> P>,
    hover: HashMap<String, Hover>,
}

impl<P: 'static> Root<P> {
    pub fn new(component: Component<P>) -> Self
    where
        P: Default,
    {
        Self {
            component,
            hover: HashMap::new(),
            props: Box::new(P::default),
        }
    }

    pub(crate) fn with_props(component: Component<P>, props: P) -> Self
    where
        P: Clone,
    {
        Self {
            component,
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
        P: Default,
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
        let root = cx.new(|_| self);
        gpui_base::Root::new(root, window, cx)
    }
}

impl<P: 'static> Render for Root<P> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut path = String::with_capacity(64);
        path.push_str("rui");
        let view = crate::context::root(|| {
            crate::live::render(cx, |cx| {
                (self.component)(
                    &mut Scope {
                        window,
                        cx,
                        path: &mut path,
                        hover: &mut self.hover,
                        root: true,
                    },
                    (self.props)(),
                )
            })
        });
        self.hover
            .retain(|_, entry| std::mem::take(&mut entry.seen));
        view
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
    window: &'a mut Window,
    cx: &'a mut App,
    path: &'a mut String,
    hover: &'a mut HashMap<String, Hover>,
    // Slot content is built in its declaring scope, not in its visual parent.
    // Call path depth therefore cannot identify the root command container.
    root: bool,
}

impl Scope<'_> {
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
        let id = SharedString::from(format!("{}/native/{site}", self.path));
        self.window.use_keyed_state(id, self.cx, init)
    }

    /// Borrow the current GPUI contexts to construct a native control.
    /// Do not emit callbacks into the rendering owner here: dispatch from
    /// event handlers instead, after the owner's mutable borrow has ended.
    pub fn with_context<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        f(self.window, self.cx)
    }

    /// Construct nested content, including children passed through slots.
    pub fn child<P>(&mut self, site: usize, component: Component<P>, props: P) -> AnyElement {
        self.invoke(site, component, props, false)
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
            hover: self.hover,
            window: self.window,
            cx: self.cx,
            path: restore.0,
            root,
        })
    }

    pub(crate) fn is_root_element(&self) -> bool {
        self.root
    }

    /// Stable within this component and keyed row. Use a distinct site per native animation.
    pub fn motion_id(&self, site: usize) -> SharedString {
        format!("{}/motion/{site}", self.path).into()
    }

    /// Sample on every render, including while hidden. Only build content when
    /// `should_render()` is true. The caller owns input and focus during exit.
    pub fn presence(
        &mut self,
        site: usize,
        show: bool,
        policy: crate::motion::Transition,
    ) -> crate::motion::PresenceSample {
        crate::motion::Presence::new(self.motion_id(site), show)
            .transition(policy)
            .sample(self.window, self.cx)
    }

    pub fn click_id(&self, site: usize) -> SharedString {
        format!("{}/click/{site}", self.path).into()
    }

    /// Validate all keys before mounting even the first row. A bad response
    /// should not panic the whole app or let two rows edit the same state.
    #[doc(hidden)]
    pub fn rows<T>(
        &mut self,
        site: usize,
        items: impl Iterator<Item = (String, T)>,
        mut render: impl FnMut(&mut Scope<'_>, T, &mut Children),
    ) -> Children {
        let items: Vec<_> = items.collect();
        let mut keys = std::collections::HashSet::with_capacity(items.len());
        for (key, _) in &items {
            if !keys.insert(key) {
                let message = format!("Rui: duplicate key in each block at {}/{site}", self.path);
                eprintln!("{message}");
                return Children(vec![gpui::div().child(message).into_any_element()]);
            }
        }
        drop(keys);
        let mut nodes = Children::with_capacity(items.len());
        for (key, item) in items {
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
        // use_keyed_state observes the entity on behalf of the current root.
        // Props and slot content are never retained in this state.
        let entity = self.window.use_keyed_state(
            SharedString::from(self.path.to_owned()),
            self.cx,
            |window, _| Instance::new(init(&props), Some(window.window_handle())),
        );
        entity.update(self.cx, |instance, cx| {
            let owner = cx.weak_entity();
            render(
                &instance.state,
                props,
                &mut Scope {
                    hover: self.hover,
                    window: self.window,
                    cx,
                    path: self.path,
                    root: self.root,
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

pub(crate) fn listener(callback: Callback) -> impl Fn(&ClickEvent, &mut Window, &mut App) {
    move |_, _, cx| callback.emit((), cx)
}

pub fn text(value: impl Into<SharedString>) -> View {
    value.into().into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Host {
        hide_first: bool,
        slots: [Option<WeakEntity<u32>>; 2],
    }

    impl Render for Host {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut scope = Scope {
                window,
                cx,
                path: &mut "host".to_owned(),
                hover: &mut Default::default(),
                root: false,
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
    fn keyed_paths_survive_nested_rows_and_unwinding() {
        use std::panic::{AssertUnwindSafe, catch_unwind};
        let mut app = gpui::TestAppContext::single();
        let (_, cx) = app.add_window_view(|_, _| Host::default());
        cx.update(|window, cx| {
            let mut scope = Scope {
                window,
                cx,
                path: &mut "rui".to_owned(),
                hover: &mut Default::default(),
                root: true,
            };
            let mut ids = Vec::new();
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
