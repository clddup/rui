//! Explicit fixed-height boundaries own declared instances. GPUI owns layout,
//! ephemeral interaction state, invalidation and paint replay.
use super::{Component, Hover, Scope, View};
use crate::{
    Callback,
    context::Providers,
    store::{BuildEpoch, Watch, capture_in, require_render},
};
use gpui::{Context, Render, StyleRefinement, Window, div, prelude::*, px};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::{Rc, Weak},
};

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
    mounts: super::mount::MountSet,
    pointer: super::Pointer,
    scale: f32,
    painted: Option<Rc<Cell<bool>>>,
    prepared: Weak<RefCell<Option<View>>>,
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
        let slot = self.prepared.upgrade();
        if let Some(slot) = &slot
            && let Some(view) = slot.take()
        {
            self.prepared = Weak::new();
            return view;
        }
        let epoch = self
            .epoch
            .upgrade()
            .expect("boundary must render within its declaring element");
        let turn = self.mounts.begin();
        let (view, reads) = capture_in(&epoch, &self.watch, || {
            self.providers.enter(|| {
                (self.component)(
                    &mut Scope {
                        window,
                        cx,
                        path: &mut self.path,
                        hover: &mut self.hover,
                        mounts: Some(turn.table),
                        pointer: &self.pointer,
                        epoch: &epoch,
                        root: self.root,
                        inside_boundary: true,
                        in_slot: false,
                    },
                    self.props.clone(),
                )
            })
        });
        turn.commit();
        // Recompute each build: conditional descendants can disappear.
        self.requires_render = reads.requires_render;
        reads.install(self, window, cx, |this| &mut this.watch);
        self.hover
            .retain(|_, entry| std::mem::take(&mut entry.seen));
        let view = frame(div(), self.height).child(view).into_any_element();
        if self.requires_render {
            // Nested boundaries must enter layout even under display:none.
            self.prepared = Weak::new();
            return view;
        }
        if let Some(slot) = slot {
            slot.replace(Some(view));
            gpui::Empty.into_any_element()
        } else {
            view
        }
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
        let route = self.keyed(
            super::element_key(format_args!("{}/b/c", self.path)),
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
        let root = self.root;
        let pointer = self.pointer;
        let scale = self.scale_factor();
        // These private suffixes are disjoint from numeric child sites and
        // length-prefixed row keys. Keep common keyed paths inline in GPUI's
        // SharedString without hashing or truncating any user-supplied ID.
        let view = self.keyed_with_path(
            super::element_key(format_args!("{}/b", self.path)),
            |path, _, _| Boundary {
                mounts: Default::default(),
                pointer: pointer.clone(),
                scale,
                painted: None,
                prepared: Weak::new(),
                component,
                props: props.clone(),
                path: path.to_owned(),
                root,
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
        let uncached = cfg!(rui_live) || self.window.is_a11y_active();
        let (bypass, prepared, painted) = view.update(self.cx, |state, _| {
            let cold = state.painted.is_none();
            let changed = uncached
                || state.painted.as_ref().is_some_and(|last| !last.get())
                || state.scale != scale
                || state.mounts.dirty()
                || !state.pointer.same(self.pointer)
                || !equal(&state.props, &props)
                || state.interactive != interactive
                || state.root != self.root
                || state.height != height
                || state.requires_render
                || !state.providers.equivalent(&providers)
                || state.watch.as_ref().is_some_and(|w| !w.current(self.epoch))
                || !std::ptr::fn_addr_eq(state.component, component);
            state.scale = scale;
            state.pointer = self.pointer.clone();
            // Reuse the ticket only if no older paint attempt can still complete.
            let painted = state.painted.get_or_insert_with(Default::default);
            Rc::make_mut(painted).set(false);
            let slot = (cold && !changed).then(Rc::<RefCell<Option<View>>>::default);
            state.prepared = slot.as_ref().map(Rc::downgrade).unwrap_or_default();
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
            (changed, slot, painted.clone())
        });
        let cold = prepared.map(|slot| {
            Box::new(ColdLayout {
                mount: view.clone().into_any_element(),
                slot,
            })
        });
        let child = if bypass {
            view.into_any_element()
        } else {
            view.cached(frame(StyleRefinement::default(), height))
                .into_any_element()
        };
        EpochElement {
            cold,
            painted,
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
// Both layout passes use the SAME GPUI view, ID and owner. For a cacheable
// mount the first returns Empty, not a second tree. The cached view consumes the prepared
// content at most once. If prepaint never runs, only this arena element owns it.
struct ColdLayout {
    mount: View,
    slot: Rc<RefCell<Option<View>>>,
}

struct EpochElement {
    cold: Option<Box<ColdLayout>>,
    painted: Rc<Cell<bool>>,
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
        if let Some(cold) = &mut self.cold {
            let layout = cold.mount.request_layout(window, cx);
            if cold.slot.borrow().is_none() {
                // This mount discovered an uncachable dependency. Continue
                // prepaint and paint on the element that already laid it out.
                std::mem::swap(&mut self.child, &mut cold.mount);
                #[cfg(feature = "binding-probe")]
                {
                    self.bypass = true;
                }
                return (layout, ());
            }
        }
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
        self.painted.set(true);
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::Root;
    use gpui::{TestAppContext, WeakEntity};
    use std::cell::RefCell;

    #[derive(Default)]
    struct Model {
        scale: Cell<f32>,
        hidden: Cell<bool>,
        removed: Cell<bool>,
        builds: Cell<usize>,
        mounts: Cell<usize>,
        slot: RefCell<Option<WeakEntity<bool>>>,
        child: RefCell<Option<WeakEntity<u32>>>,
    }

    #[derive(Clone)]
    struct Input(Rc<Model>);
    impl PartialEq for Input {
        fn eq(&self, other: &Self) -> bool {
            Rc::ptr_eq(&self.0, &other.0)
        }
    }

    fn page(scope: &mut Scope<'_>, input: Input) -> View {
        let mut parent = div().size_full();
        if input.0.hidden.get() {
            parent = parent.hidden();
        }
        if !input.0.removed.get() {
            parent = parent.child(scope.retained_component(40., panel, input));
        }
        parent.into_any_element()
    }

    fn panel(scope: &mut Scope<'_>, Input(m): Input) -> View {
        m.scale.set(scope.scale_factor());
        m.builds.update(|n| n + 1);
        let slot = scope.native_state(0, |_, _| {
            m.mounts.update(|n| n + 1);
            true
        });
        m.slot.replace(Some(slot.downgrade()));
        if *slot.read(scope.cx) {
            let child = scope.native_state(1, |_, _| 17_u32);
            m.child.replace(Some(child.downgrade()));
        }
        div().into_any_element()
    }

    #[test]
    fn first_visible_frame_is_already_replayable() {
        let mut app = TestAppContext::single();
        app.update(crate::native::init);
        let m = Rc::new(Model::default());
        let (root, cx) =
            app.add_window_view(|w, cx| Root::mount_with(page, Input(m.clone()), w, cx));
        cx.run_until_parked();
        assert_eq!(m.builds.get(), 1);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        assert_eq!(m.builds.get(), 1);
    }

    #[test]
    fn cold_hidden_nested_mount_and_scale_change_keep_one_identity() {
        let mut app = TestAppContext::single();
        app.update(crate::native::init);
        let m = Rc::new(Model::default());
        m.hidden.set(true);
        let (root, cx) = app.add_window_view(|w, cx| {
            Root::mount_with(
                |scope, input: Input| {
                    let hidden = input.0.hidden.get();
                    div()
                        .when(hidden, |d| d.hidden())
                        .child(scope.retained_component(60., page, input))
                        .into_any_element()
                },
                Input(m.clone()),
                w,
                cx,
            )
        });
        cx.run_until_parked();
        assert_eq!(m.mounts.get(), 1);
        assert_eq!(m.builds.get(), 1);
        m.hidden.set(false);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        cx.simulate_scale_factor_change(1.5);
        cx.run_until_parked();
        assert_eq!(m.scale.get(), 1.5);
        assert_eq!(m.mounts.get(), 1);
    }

    #[test]
    fn hidden_mount_processes_structural_notifications_and_releases_children() {
        let mut app = TestAppContext::single();
        app.update(crate::native::init);
        let m = Rc::new(Model::default());
        m.hidden.set(true);
        let (root, cx) =
            app.add_window_view(|w, cx| Root::mount_with(page, Input(m.clone()), w, cx));
        cx.run_until_parked();
        assert_eq!(m.mounts.get(), 1);
        let slot = m.slot.borrow().clone().unwrap();
        let child = m.child.borrow().clone().unwrap();
        cx.update(|_, cx| {
            slot.upgrade().unwrap().update(cx, |show, cx| {
                *show = false;
                cx.notify();
            })
        });
        cx.run_until_parked();
        assert!(child.upgrade().is_none());
        for hidden in [true, false, true, true] {
            m.hidden.set(hidden);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
            assert_eq!(m.mounts.get(), 1);
            assert!(slot.upgrade().is_some());
        }
        m.removed.set(true);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        assert!(slot.upgrade().is_none());
        m.removed.set(false);
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        assert_eq!(m.mounts.get(), 2);
        assert!(slot.upgrade().is_none());
        cx.update(|w, _| w.remove_window());
        cx.run_until_parked();
        assert!(m.slot.borrow().as_ref().unwrap().upgrade().is_none());
    }
}
