//! Implementation contract with rui-build, not part of the application API.
use crate::{Callback, Children, Task, task::Instance};
#[path = "input.rs"]
mod input;
pub type View = AnyElement;
use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, SharedString, WeakEntity, Window, prelude::*,
};

use std::rc::Rc;

pub type Component<P> = fn(&mut Scope<'_>, P) -> AnyElement;

/// A Rui component hosted in a GPUI window.
pub struct Root<P> {
    component: Component<P>,
    props: Box<dyn Fn() -> P>,
}

impl<P: 'static> Root<P> {
    pub fn new(component: Component<P>) -> Self
    where
        P: Default,
    {
        Self {
            component,
            props: Box::new(P::default),
        }
    }

    pub(crate) fn with_props(component: Component<P>, props: P) -> Self
    where
        P: Clone,
    {
        Self {
            component,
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
        crate::context::root(|| {
            crate::live::render(cx, |cx| {
                (self.component)(
                    &mut Scope {
                        window,
                        cx,
                        path: "rui",
                    },
                    (self.props)(),
                )
            })
        })
    }
}

/// Sibling components can share a type, but never a path. GPUI assigns IDs
/// during element layout, after our template call stack has already unwound.
pub struct Scope<'a> {
    window: &'a mut Window,
    cx: &'a mut App,
    path: &'a str,
}

impl Scope<'_> {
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

    pub fn child<P>(&mut self, site: usize, component: Component<P>, props: P) -> AnyElement {
        let path = format!("{}/{site}", self.path);
        component(
            &mut Scope {
                window: self.window,
                cx: self.cx,
                path: &path,
            },
            props,
        )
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
        let mut nodes = Children::with_capacity(items.len());
        for (key, item) in items {
            // Length-prefix user keys: '/', ':' and nested paths remain unambiguous.
            let path = format!("{}/each/{site}/{}:{key}", self.path, key.len());
            render(
                &mut Scope {
                    window: self.window,
                    cx: self.cx,
                    path: &path,
                },
                item,
                &mut nodes,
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
            |_, _| Instance::new(init(&props)),
        );
        entity.update(self.cx, |instance, cx| {
            let owner = cx.weak_entity();
            render(
                &instance.state,
                props,
                &mut Scope {
                    window: self.window,
                    cx,
                    path: self.path,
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
    let _ = owner.update(cx, |instance, cx| {
        let effect = handler(&mut instance.state).into();
        effect.start(instance, cx);
        cx.notify();
    });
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
                path: "host",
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
