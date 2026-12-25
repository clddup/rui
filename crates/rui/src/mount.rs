//! These slots belong to the declaring boundary, not to a GPUI paint range.
use super::Scope;
use gpui::{AnyEntity, Context, Entity, SharedString, Subscription, Window, prelude::*};
use std::{any::TypeId, cell::Cell, collections::HashMap, rc::Rc};

#[derive(Default)]
pub(super) struct MountSet {
    entries: HashMap<(SharedString, TypeId), Slot>,
    dirty: Option<Rc<Cell<bool>>>,
    sparse_turns: u8,
}

struct Slot {
    _watch: Subscription,
    entity: AnyEntity,
    visit: Visit,
}

#[derive(PartialEq)]
enum Visit {
    New,
    Seen,
    Idle,
}

pub(super) struct Build<'a> {
    pub table: &'a mut MountSet,
    committed: bool,
}

impl MountSet {
    pub fn dirty(&self) -> bool {
        self.dirty.as_ref().is_some_and(|d| d.get())
    }

    pub fn begin(&mut self) -> Build<'_> {
        // Clear before, not after, user code: a notification during a build
        // must survive the commit.
        if let Some(d) = &self.dirty {
            d.set(false);
        }
        Build {
            table: self,
            committed: false,
        }
    }
}

impl Build<'_> {
    pub fn commit(mut self) {
        self.committed = true;
    }
}

impl Drop for Build<'_> {
    fn drop(&mut self) {
        if !self.committed
            && let Some(d) = &self.table.dirty
        {
            d.set(true);
        }
        self.table.entries.retain(|_, slot| {
            let visit = std::mem::replace(&mut slot.visit, Visit::Idle);
            if self.committed {
                visit != Visit::Idle
            } else {
                visit != Visit::New
            }
        });
        // HashMap::retain scans capacity, not just live slots. Avoid carrying
        // a transient peak through every subsequent frame. Leave headroom for
        // sliding windows and don't compact on an interrupted build.
        let entries = &mut self.table.entries;
        if self.committed && entries.capacity() >= 256 && entries.len() <= entries.capacity() / 8 {
            self.table.sparse_turns += 1;
            if self.table.sparse_turns == 4 {
                entries.shrink_to(entries.len() * 2);
                self.table.sparse_turns = 0;
            }
        } else {
            self.table.sparse_turns = 0;
        }
    }
}

impl Scope<'_> {
    pub(super) fn keyed<T: 'static>(
        &mut self,
        id: SharedString,
        init: impl FnOnce(&mut Window, &mut Context<T>) -> T,
    ) -> Entity<T> {
        self.keyed_with_path(id, |_, w, cx| init(w, cx))
    }

    pub(super) fn keyed_with_path<T: 'static>(
        &mut self,
        id: SharedString,
        init: impl FnOnce(&str, &mut Window, &mut Context<T>) -> T,
    ) -> Entity<T> {
        let path = &*self.path;
        let Some(mounts) = &mut self.mounts else {
            return self
                .window
                .use_keyed_state(id, self.cx, |w, cx| init(path, w, cx));
        };
        let key = (id, TypeId::of::<T>());
        if let Some(slot) = mounts.entries.get_mut(&key) {
            if slot.visit == Visit::Idle {
                slot.visit = Visit::Seen;
            }
            return slot
                .entity
                .clone()
                .downcast()
                .expect("slot type is part of its key");
        }
        let owner = self.window.current_view();
        let entity = self.cx.new(|cx| init(path, self.window, cx));
        let dirty = mounts.dirty.get_or_insert_with(Default::default).clone();
        let watch = self.cx.observe(&entity, move |_, cx| {
            dirty.set(true);
            cx.notify(owner);
        });
        mounts.entries.insert(
            key,
            Slot {
                _watch: watch,
                entity: entity.clone().into_any(),
                visit: Visit::New,
            },
        );
        entity
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Render, TestAppContext};
    use std::panic::{AssertUnwindSafe, catch_unwind};

    #[derive(Default)]
    struct Stress {
        slots: MountSet,
        start: usize,
        abort: bool,
        count: Option<usize>,
    }

    impl Render for Stress {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let start = self.start;
            let abort = self.abort;
            let result = catch_unwind(AssertUnwindSafe(|| {
                let turn = self.slots.begin();
                let mut scope = Scope {
                    mounts: Some(turn.table),
                    pointer: &Default::default(),
                    window,
                    cx,
                    path: &mut "test".into(),
                    hover: &mut Default::default(),
                    epoch: &Default::default(),
                    root: false,
                    inside_boundary: true,
                    in_slot: false,
                };
                for i in (start..start + self.count.unwrap_or(1000)).rev() {
                    let first = scope.native_state(i, |_, _| i);
                    assert_eq!(
                        first,
                        scope.native_state(i, |_, _| -> usize { panic!("duplicate init") })
                    );
                }
                if abort {
                    panic!("interrupted after adding slots");
                }
                turn.commit();
            }));
            if abort {
                assert!(result.is_err());
            } else {
                result.unwrap();
            }
            gpui::Empty
        }
    }

    #[test]
    fn persistent_sparse_turns_reclaim_capacity_without_remounting_survivors() {
        let mut app = TestAppContext::single();
        let (host, cx) = app.add_window_view(|_, _| Stress::default());
        cx.run_until_parked();
        let key = ("test/native/0".into(), TypeId::of::<usize>());
        let id = cx.update(|_, cx| host.read(cx).slots.entries[&key].entity.entity_id());
        for (step, count) in [16, 16, 16, 1000, 16, 16, 16, 16].into_iter().enumerate() {
            cx.update(|_, cx| {
                host.update(cx, |s, cx| {
                    s.count = Some(count);
                    cx.notify();
                })
            });
            cx.run_until_parked();
            cx.update(|_, cx| {
                let slots = &host.read(cx).slots;
                assert_eq!(slots.entries.len(), count);
                assert_eq!(slots.entries[&key].entity.entity_id(), id);
                assert_eq!(Rc::strong_count(slots.dirty.as_ref().unwrap()), count + 1);
                assert_eq!(slots.entries.capacity() < 256, step == 7);
            });
        }
    }

    #[test]
    fn sliding_slots_keep_only_current_keys_and_one_watch_per_entity() {
        let mut app = TestAppContext::single();
        let (host, cx) = app.add_window_view(|_, _| Stress::default());
        cx.run_until_parked();
        let get = |host: &Stress, i| {
            let key = (format!("test/native/{i}").into(), TypeId::of::<usize>());
            host.slots.entries[&key]
                .entity
                .clone()
                .downcast::<usize>()
                .unwrap()
                .downgrade()
        };
        let (first, shared) = cx.update(|_, cx| (get(host.read(cx), 0), get(host.read(cx), 999)));
        for i in 1..=12 {
            cx.update(|_, cx| {
                host.update(cx, |s, cx| {
                    s.start = i * 100;
                    cx.notify();
                })
            });
            cx.run_until_parked();
            cx.update(|_, cx| {
                let state = host.read(cx);
                assert_eq!(state.slots.entries.len(), 1000);
                assert_eq!(Rc::strong_count(state.slots.dirty.as_ref().unwrap()), 1001);
                assert!(first.upgrade().is_none());
                if i < 10 {
                    assert_eq!(shared, get(state, 999));
                } else {
                    assert!(shared.upgrade().is_none());
                }
            });
        }
        let old = cx.update(|_, cx| get(host.read(cx), 1200));
        cx.update(|_, cx| {
            host.update(cx, |s, cx| {
                s.start = 1350;
                s.abort = true;
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            host.update(cx, |s, _| {
                assert_eq!(get(s, 1200), old);
                assert_eq!(Rc::strong_count(s.slots.dirty.as_ref().unwrap()), 1001);
                assert!(s.slots.dirty());
                assert_eq!(s.slots.entries.len(), 1000);
                s.slots.begin().commit();
                assert!(s.slots.entries.is_empty());
                for _ in 0..3 {
                    s.slots.begin().commit();
                }
                assert_eq!(s.slots.entries.capacity(), 0);
            })
        });
    }
}
