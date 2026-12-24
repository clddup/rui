//! Explicit fixed-height template boundaries. GPUI owns child element state,
//! invalidation and cache replay. Only immutable inputs survive a render.
use super::{Component, Hover, Scope, View};
use crate::{
    Callback,
    context::Providers,
    store::{BuildEpoch, Watch, capture_in, require_render},
};
use gpui::{Context, Render, StyleRefinement, Window, div, prelude::*, px};
use std::{collections::HashMap, rc::Weak};

#[cfg(feature = "binding-probe")]
thread_local! {
    // Replayed / requested but rebuilt / bypassed (only for painted boundaries).
    static PAINTS: std::cell::Cell<[usize;3]> = const { std::cell::Cell::new([0;3]) };
}

#[cfg(feature = "binding-probe")]
pub fn take_boundary_paints() -> [usize; 3] {
    PAINTS.take()
}

struct Boundary<P> {
    component: Component<P>,
    props: P,
    path: String,
    root: bool,
    height: f32,
    providers: Providers,
    hover: HashMap<String, Hover>,
    watch: Option<Watch>,
    epoch: Weak<BuildEpoch>,
    requires_render: bool,
    interactive: bool,
    #[cfg(feature = "binding-probe")]
    built: std::rc::Rc<std::cell::Cell<bool>>,
}

fn frame<T: Styled>(element: T, height: f32) -> T {
    element.w_full().h(px(height)).flex_shrink_0()
}

impl<P: Clone + 'static> Render for Boundary<P> {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "binding-probe")]
        self.built.set(true);
        let epoch = self
            .epoch
            .upgrade()
            .expect("boundary must render within its declaring element");
        let (view, reads) = capture_in(&epoch, &self.watch, || {
            self.providers.enter(|| {
                (self.component)(
                    &mut Scope {
                        window,
                        cx,
                        path: &mut self.path,
                        hover: &mut self.hover,
                        epoch: &epoch,
                        root: self.root,
                        inside_boundary: true,
                        in_slot: false,
                    },
                    self.props.clone(),
                )
            })
        });
        // Recompute each build: conditional descendants can disappear.
        self.requires_render = reads.requires_render;
        reads.install(self, window, cx, |this| &mut this.watch);
        self.hover
            .retain(|_, entry| std::mem::take(&mut entry.seen));
        frame(div(), self.height).child(view)
    }
}

// The compiler only emits this route for a direct, synchronous built-in
// button event. Never change Callback equality or redirect queued sends.
struct ClickRoute {
    target: Option<Callback>,
    forward: Callback,
}

impl ClickRoute {
    fn new(cx: &Context<Self>) -> Self {
        let weak = cx.weak_entity();
        let forward = crate::native::callback(move |(), cx| {
            let handler = weak.upgrade().and_then(|r| r.read(cx).target.clone());
            if let Some(handler) = handler {
                handler.emit((), cx);
            }
        });
        Self {
            target: None,
            forward,
        }
    }
}

#[doc(hidden)]
pub trait ForwardClick {
    fn redirect(&mut self, route: Callback) -> Option<Callback>;
}

impl ForwardClick for Callback {
    fn redirect(&mut self, route: Callback) -> Option<Callback> {
        Some(std::mem::replace(self, route))
    }
}
impl ForwardClick for Option<Callback> {
    fn redirect(&mut self, route: Callback) -> Option<Callback> {
        self.as_mut().and_then(|c| c.redirect(route))
    }
}

impl Scope<'_> {
    #[doc(hidden)]
    pub fn retained_button<P: Clone + 'static, F: ForwardClick>(
        &mut self,
        height: f32,
        component: Component<P>,
        mut props: P,
        equal: fn(&P, &P) -> bool,
        field: fn(&mut P) -> &mut F,
    ) -> View {
        if self.in_slot {
            return frame(div(), height)
                .child(component(self, props))
                .into_any_element();
        }
        // The component path includes the site and each enclosing row key.
        // A new mount has a different EntityId, even for a reused key.
        let route = self.window.use_keyed_state(
            super::element_key(format_args!("{}/boundary/on_click", self.path)),
            self.cx,
            |_, cx| ClickRoute::new(cx),
        );
        // Share the weak forwarding closure for this mount, not the captured
        // user handler. An old painted row must still follow a new binding.
        let target = field(&mut props).redirect(route.read(self.cx).forward.clone());
        let interactive = target.is_some();
        let old = route.update(self.cx, |route, _| {
            std::mem::replace(&mut route.target, target)
        });
        drop(old);
        self.mount_boundary(height, component, props, equal, interactive)
    }

    #[doc(hidden)]
    pub fn retained_component<P: Clone + PartialEq + 'static>(
        &mut self,
        height: f32,
        component: Component<P>,
        props: P,
    ) -> View {
        // Deferred GPUI rendering would skip keyed State registration on
        // frames where the slot is not shown. Preserve the layout contract.
        if self.in_slot {
            return frame(div(), height)
                .child(component(self, props))
                .into_any_element();
        }
        self.mount_boundary(height, component, props, PartialEq::eq, false)
    }

    fn mount_boundary<P: Clone + 'static>(
        &mut self,
        height: f32,
        component: Component<P>,
        props: P,
        equal: fn(&P, &P) -> bool,
        interactive: bool,
    ) -> View {
        // An ancestor cannot validate our deferred read set during replay.
        require_render();
        let providers = Providers::capture();
        #[cfg(feature = "binding-probe")]
        let built = std::rc::Rc::new(std::cell::Cell::new(false));
        let view = self.window.use_keyed_state(
            super::element_key(format_args!("{}/boundary", self.path)),
            self.cx,
            |_, _| Boundary {
                component,
                props: props.clone(),
                path: self.path.clone(),
                root: self.root,
                height,
                providers: providers.clone(),
                hover: HashMap::new(),
                watch: None,
                requires_render: false,
                interactive,
                epoch: Weak::new(),
                #[cfg(feature = "binding-probe")]
                built: built.clone(),
            },
        );
        let changed = view.update(self.cx, |state, _| {
            let changed = !equal(&state.props, &props)
                || state.interactive != interactive
                || state.root != self.root
                || state.height != height
                || state.requires_render
                || !state.providers.equivalent(&providers)
                || state.watch.as_ref().is_some_and(|w| !w.current(self.epoch))
                || !std::ptr::fn_addr_eq(state.component, component);
            state.epoch = std::rc::Rc::downgrade(self.epoch);
            #[cfg(feature = "binding-probe")]
            {
                state.built = built.clone();
            }
            state.interactive = interactive;
            state.props = props;
            state.providers = providers;
            state.component = component;
            state.root = self.root;
            state.height = height;
            changed
        });
        let bypass = changed || cfg!(rui_live) || self.window.is_a11y_active();
        let child = if bypass {
            view.into_any_element()
        } else {
            view.cached(frame(StyleRefinement::default(), height))
                .into_any_element()
        };
        EpochElement {
            child,
            _epoch: self.epoch.clone(),
            #[cfg(feature = "binding-probe")]
            built,
            #[cfg(feature = "binding-probe")]
            bypass,
        }
        .into_any_element()
    }
}

// Tie the strong pin to the GPUI element arena, not the long-lived entity,
// next animation frame, or a queue of deferred effects spanning multiple draws.
// Reuse the exact layout ID and do not introduce a focus or element ID.
use gpui::{
    App, Bounds, Element, ElementId, GlobalElementId, InspectorElementId, LayoutId, Pixels,
};
struct EpochElement {
    child: View,
    _epoch: std::rc::Rc<BuildEpoch>,
    #[cfg(feature = "binding-probe")]
    built: std::rc::Rc<std::cell::Cell<bool>>,
    #[cfg(feature = "binding-probe")]
    bypass: bool,
}

impl Element for EpochElement {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.prepaint(window, cx);
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
        #[cfg(feature = "binding-probe")]
        PAINTS.with(|n| {
            n.update(|mut counts| {
                counts[if self.bypass {
                    2
                } else {
                    usize::from(self.built.get())
                }] += 1;
                counts
            })
        });
    }
}

#[test]
fn forwarding_handle_is_inert_after_its_mount_drops() {
    use std::{cell::Cell, rc::Rc};
    let app = gpui::TestAppContext::single();
    let hits = Rc::new(Cell::new(0));
    let forward = app.update(|cx| {
        let route = cx.new(|cx| ClickRoute::new(cx));
        route.update(cx, |route, _| {
            let count = hits.clone();
            route.target = Some(Callback::new(move |()| count.update(|n| n + 1)));
        });
        let forward = route.read(cx).forward.clone();
        forward.emit((), cx);
        forward
    });
    assert_eq!(hits.get(), 1);
    app.update(|cx| forward.emit((), cx));
    assert_eq!(hits.get(), 1);
    assert_eq!(Rc::strong_count(&hits), 1);
}
