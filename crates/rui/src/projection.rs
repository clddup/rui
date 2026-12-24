//! Per-instance projection and memoization. All template-visible local inputs must be owned immutable values.
use crate::{
    runtime::{Scope, View},
    task::{Instance, Publication},
};
use gpui::WeakEntity;
use std::{
    any::Any,
    cell::{Cell, RefCell},
};

#[cfg(any(test, feature = "binding-probe"))]
thread_local! {static NOTIFICATIONS:Cell<usize>=const{Cell::new(0)};}
#[cfg(any(test, feature = "binding-probe"))]
pub(crate) fn notified() {
    NOTIFICATIONS.update(|n| n + 1);
}
#[cfg(any(test, feature = "binding-probe"))]
pub fn take_notifications() -> usize {
    NOTIFICATIONS.take()
}

thread_local! {static IN_PROJECT:Cell<bool>=const{Cell::new(false)};}
fn pure<T>(f: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            IN_PROJECT.set(self.0);
        }
    }
    let _guard = Restore(IN_PROJECT.replace(true));
    f()
}
pub(crate) fn require_external_scope() {
    assert!(
        !IN_PROJECT.get(),
        "Rui: use Store/Context outside the local projection or memo"
    );
}
pub(crate) trait Project<S> {
    fn evaluate(&mut self, state: &S) -> bool;
    fn value(&self) -> &dyn Any;
}
struct Entry<S, V> {
    project: fn(&S) -> V,
    value: V,
}
impl<S, V: PartialEq + 'static> Project<S> for Entry<S, V> {
    fn evaluate(&mut self, state: &S) -> bool {
        let next = pure(|| (self.project)(state));
        let changed = pure(|| next != self.value);
        self.value = next;
        changed
    }
    fn value(&self) -> &dyn Any {
        &self.value
    }
}
impl Scope<'_> {
    #[doc(hidden)]
    pub fn with_projection<P, S: 'static, V: PartialEq + 'static>(
        &mut self,
        props: P,
        init: fn(&P) -> S,
        project: fn(&S) -> V,
        render: impl FnOnce(&V, P, &mut Scope<'_>, WeakEntity<Instance<S>>) -> View,
    ) -> View {
        self.with_instance(props, init, |instance, props, scope, owner| {
            // A component instance has one fixed projection type. Never retain
            // the frame, its props or GPUI elements in the projection.
            if !matches!(instance.publication, Publication::Projected(_)) {
                instance.publication = Publication::Projected(Box::new(Entry {
                    project,
                    value: pure(|| project(&instance.state)),
                }));
            }
            let Publication::Projected(p) = &instance.publication else {
                unreachable!()
            };
            render(
                p.value()
                    .downcast_ref::<V>()
                    .expect("one view type per instance"),
                props,
                scope,
                owner,
            )
        })
    }
}

/// A one-entry cache for a pure function of a complete, immutable key.
///
/// Keep this in component state, not in a render local. Neither the key
/// nor the result may change through interior mutability. Prefer cheap
/// snapshot handles for large results. Does not subscribe or notify.
///
/// ```
/// let price = rui::Memo::new(|&(unit, count): &(u64, u64)| unit * count);
/// assert_eq!(price.get((25, 3)), 75);
/// ```
pub struct Memo<K, V> {
    calculate: fn(&K) -> V,
    last: RefCell<Option<(K, V)>>,
}
impl<K: PartialEq, V: Clone> Memo<K, V> {
    /// The function must not depend on ambient data (including Store and Context).
    pub fn new(calculate: fn(&K) -> V) -> Self {
        Self {
            calculate,
            last: RefCell::new(None),
        }
    }

    /// Release the last key and value, e.g. before mutating a copy-on-write input.
    pub fn clear(&mut self) {
        *self.last.get_mut() = None;
    }

    /// Clone the cached result, recomputing on the first call or a key change.
    pub fn get(&self, key: K) -> V {
        pure(|| {
            if let Some((old, value)) = &*self.last.borrow()
                && old == &key
            {
                return value.clone();
            }
            let value = (self.calculate)(&key);
            self.last.replace(Some((key, value.clone())));
            value
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Update, runtime::bind};
    use gpui::{AppContext, TestAppContext};
    #[test]
    fn prompt_same_text_different_action_stale_callback_and_unmount() {
        let app = TestAppContext::single();
        let (weak, action, b) = app.update(|cx| {
            let make = |cx: &mut gpui::App| {
                cx.new(|_| {
                    let mut inst = Instance::new(1usize, None);
                    inst.publication = Publication::Projected(Box::new(Entry {
                        project: |x: &usize| ("open", *x),
                        value: ("open", 1usize),
                    }));
                    inst
                })
            };
            let a = make(cx);
            let b = make(cx);
            let action = bind(&a.downgrade(), |x: &mut usize| *x += 1, ());
            take_notifications();
            action.emit((), cx);
            assert_eq!(take_notifications(), 1);
            assert_eq!(a.read(cx).state, 2);
            assert_eq!(b.read(cx).state, 1);
            a.update(cx, |i, cx| {
                i.dispatch(cx, |n| {
                    *n += 1;
                    Update::Unchanged
                })
            });
            assert_eq!(a.read(cx).state, 3);
            assert!(matches!(a.read(cx).publication, Publication::Plain));
            assert_eq!(take_notifications(), 0);
            let weak = a.downgrade();
            drop(a);
            (weak, action, b)
        });
        app.run_until_parked();
        app.update(|cx| {
            assert!(weak.upgrade().is_none());
            action.emit((), cx);
            assert_eq!(take_notifications(), 0);
            assert_eq!(b.read(cx).state, 1);
        });
    }
    #[test]
    fn reject_external_sources_and_restore_scope_after_unwind() {
        let store = crate::Store::new(5);
        assert!(
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pure(
                || store.select(|x| *x)
            )))
            .is_err()
        );
        assert!(std::panic::catch_unwind(|| pure(crate::context::<usize>)).is_err());
        assert_eq!(store.select(|x| *x), 5);
        assert!(crate::context::<usize>().is_none());
    }
    #[test]
    fn explicit_keys_do_not_alias_between_instances() {
        let add = Memo::new(|x: &usize| x + 1);
        let sub = Memo::new(|x: &usize| x - 1);
        assert_eq!(
            (add.get(4), sub.get(4), add.get(4), add.get(8)),
            (5, 3, 5, 9)
        );
    }
}
