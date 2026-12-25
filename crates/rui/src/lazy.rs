//! Late-bound typed slots. Virtual hosts may ask for a range during
//! measurement. Only layout of the returned element instantiates a part.
use super::{Hover, Pointer, Scope, View};
use crate::{
    Part,
    context::Providers,
    store::{BuildEpoch, Watch, capture_in},
};
use gpui::{Context, Render, RenderOnce, SharedString, Window, prelude::*};
use std::{
    collections::HashMap,
    rc::{Rc, Weak},
};

#[derive(Clone)]
pub struct LazyScope {
    prefix: SharedString,
    pointer: Pointer,
    providers: Providers,
    epoch: Weak<BuildEpoch>,
}
impl Scope<'_> {
    /// Capture context and pointer routing, not a borrowed Window or State.
    pub fn lazy_scope(&self, site: usize) -> LazyScope {
        LazyScope {
            prefix: self.click_id(site),
            pointer: self.pointer.clone(),
            providers: Providers::capture(),
            epoch: Rc::downgrade(self.epoch),
        }
    }
}

#[derive(IntoElement)]
struct Slot<T: Clone + 'static> {
    scope: LazyScope,
    part: Part<T>,
    key: SharedString,
    data: T,
}
struct Mounted<T: Clone + 'static> {
    slot: Slot<T>,
    hover: HashMap<String, Hover>,
    watch: Option<Watch>,
}

impl LazyScope {
    /// A key identifies one logical row/cell inside this host, never an index.
    pub fn element<T: Clone + 'static>(&self, key: &str, part: Part<T>, data: T) -> View {
        Slot {
            scope: self.clone(),
            key: super::element_key(format_args!("{}/lazy/{}:{key}", self.prefix, key.len())),
            part,
            data,
        }
        .into_any_element()
    }
}

impl<T: Clone + 'static> RenderOnce for Slot<T> {
    fn render(self, w: &mut Window, cx: &mut gpui::App) -> impl IntoElement {
        let id = self.key.clone();
        let mut slot = Some(self);
        let entity = w.use_keyed_state(id, cx, |_, _| Mounted {
            slot: slot.take().unwrap(),
            hover: HashMap::new(),
            watch: None,
        });
        if let Some(next) = slot {
            entity.update(cx, |s, _| s.slot = next);
        }
        entity
    }
}

impl<T: Clone + 'static> Render for Mounted<T> {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let slot = &self.slot;
        let epoch = slot.scope.epoch.upgrade().unwrap_or_default();
        let (view, reads) = capture_in(&epoch, &self.watch, || {
            slot.scope.providers.enter(|| {
                let mut scope = Scope {
                    window: w,
                    cx,
                    path: &mut slot.key.to_string(),
                    hover: &mut self.hover,
                    epoch: &epoch,
                    mounts: None,
                    pointer: &slot.scope.pointer,
                    root: false,
                    inside_boundary: true,
                    in_slot: false,
                };
                slot.part.build(&mut scope, 0, slot.data.clone())
            })
        });
        reads.install(self, w, cx, |s| &mut s.watch);
        self.hover
            .retain(|_, entry| std::mem::take(&mut entry.seen));
        view
    }
}

#[test]
fn lazy_parts_share_the_root_snapshot_until_the_draw_ends() {
    use crate::{
        Store,
        native::{Root, init},
    };
    use gpui::{TestAppContext, div};
    use std::{cell::Cell, sync::Arc};

    thread_local! { static LAST: Cell<[usize; 3]> = const { Cell::new([0; 3]) }; }
    fn read(source: &Store<usize>, index: usize) {
        let value = source.select(|v| *v);
        LAST.update(|mut values| {
            values[index] = value;
            values
        });
    }
    fn parent(scope: &mut Scope<'_>, (source, write): (Store<usize>, Rc<Cell<bool>>)) -> View {
        read(&source, 0);
        if write.take() {
            source.set(2);
        }
        let lazy = scope.lazy_scope(0);
        let part = Part::new(
            |_, (source, index)| {
                read(&source, index);
                div().into_any_element()
            },
            move |index| (source.clone(), index),
        );
        div()
            .child(lazy.element("a", part.clone(), 1))
            .child(lazy.element("b", part, 2))
            .into_any_element()
    }
    let source = Store::new(1);
    let old = Arc::downgrade(&source.snapshot());
    let write = Rc::new(Cell::new(false));
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app
        .add_window_view(|w, cx| Root::mount_with(parent, (source.clone(), write.clone()), w, cx));
    cx.run_until_parked();
    cx.update(|w, cx| {
        LAST.set([0; 3]);
        write.set(true);
        w.draw(cx).clear(cx);
        assert_eq!(LAST.get(), [1, 1, 1]);
        // Mounted slots can outlive this draw but must not keep its pins.
        assert!(old.upgrade().is_none());
    });
    cx.run_until_parked();
    assert_eq!(LAST.get(), [2, 2, 2]);
}
