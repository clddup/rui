//! Typed context for synchronous view construction. No app singleton or global registry.
use std::{
    any::Any,
    cell::{OnceCell, RefCell},
    rc::Rc,
};

type Equal = fn(&dyn Any, &dyn Any) -> bool;

#[derive(Clone)]
struct Entry {
    value: Rc<dyn Any>,
    eq: Option<Equal>,
}

struct Frame {
    entry: Entry,
    // The prefix ending here cannot change while this frame is on the stack.
    // Cache data only, never the result of a user-defined comparison.
    snapshot: OnceCell<Rc<[Entry]>>,
}

impl Frame {
    fn new(entry: Entry) -> Self {
        Self {
            entry,
            snapshot: OnceCell::new(),
        }
    }
}

// None delimits a root, including reentrant window rendering on the same UI thread.
thread_local! {
    static FRAMES: RefCell<Vec<Option<Frame>>> = const { RefCell::new(Vec::new()) };
}

/// Nearest value provided during this render, up to the current root.
/// For a deferred callback, capture the returned handle while rendering.
pub fn context<T: 'static>() -> Option<Rc<T>> {
    crate::projection::require_external_scope();
    FRAMES.with_borrow(|stack| {
        for frame in stack.iter().rev() {
            let value = &frame.as_ref()?.entry.value;
            if value.is::<T>() {
                return value.clone().downcast().ok();
            }
        }
        None
    })
}

/// Provide a value only while building `body`. Does not extend into callbacks,
/// tasks, or children that were already constructed by a slot's caller.
pub fn provide<T: 'static, R>(value: T, body: impl FnOnce() -> R) -> R {
    frame(
        Some(Entry {
            value: Rc::new(value),
            eq: None,
        }),
        body,
    )
}

/// Provide immutable context with value semantics. Equal values must be
/// interchangeable, including for callbacks retained by the rendered view.
pub fn provide_eq<T: PartialEq + 'static, R>(value: T, body: impl FnOnce() -> R) -> R {
    frame(
        Some(Entry {
            value: Rc::new(value),
            eq: Some(|a, b| {
                a.downcast_ref::<T>()
                    .zip(b.downcast_ref::<T>())
                    .is_some_and(|(a, b)| a == b)
            }),
        }),
        body,
    )
}

pub(crate) fn root<R>(render: impl FnOnce() -> R) -> R {
    frame(None, render)
}

/// Retained views render later, after the declaring scope has unwound.
/// Keep the actual providers alive, not their addresses or an outer root.
#[derive(Clone)]
pub(crate) struct Providers(Option<Rc<[Entry]>>);

impl Providers {
    pub(crate) fn capture() -> Self {
        Self(FRAMES.with_borrow(|stack| {
            let top = stack.last()?.as_ref()?;
            let entries = top.snapshot.get_or_init(|| {
                let start = stack.iter().rposition(Option::is_none).map_or(0, |n| n + 1);
                stack[start..]
                    .iter()
                    .map(|frame| frame.as_ref().unwrap().entry.clone())
                    .collect()
            });
            Some(entries.clone())
        }))
    }

    fn entries(&self) -> &[Entry] {
        self.0.as_deref().unwrap_or_default()
    }

    pub(crate) fn equivalent(&self, other: &Self) -> bool {
        self.entries().len() == other.entries().len()
            && self.entries().iter().zip(other.entries()).all(|(a, b)| {
                b.eq.is_some()
                    && a.eq
                        .is_some_and(|eq| eq(a.value.as_ref(), b.value.as_ref()))
            })
    }

    pub(crate) fn enter<R>(&self, render: impl FnOnce() -> R) -> R {
        struct Restore(usize);
        impl Drop for Restore {
            fn drop(&mut self) {
                // All providers are still owned by self.
                FRAMES.with_borrow_mut(|frames| frames.truncate(self.0));
            }
        }
        let _restore = FRAMES.with_borrow_mut(|frames| {
            let restore = Restore(frames.len());
            frames.push(None);
            frames.extend(self.entries().iter().cloned().map(Frame::new).map(Some));
            if let (Some(entries), Some(Some(top))) = (&self.0, frames.last_mut()) {
                top.snapshot = OnceCell::from(entries.clone());
            }
            restore
        });
        render()
    }
}

fn frame<R>(value: Option<Entry>, body: impl FnOnce() -> R) -> R {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            // A user destructor may itself read context.
            let old = FRAMES.with_borrow_mut(Vec::pop);
            drop(old);
        }
    }
    FRAMES.with_borrow_mut(|stack| stack.push(value.map(Frame::new)));
    let _restore = Restore;
    body()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_type_wins_and_roots_are_isolated() {
        provide(7u32, || {
            provide(false, || {
                assert_eq!(context::<u32>().as_deref(), Some(&7));
                provide(12u32, || {
                    assert_eq!(context::<u32>().as_deref(), Some(&12));
                    assert_eq!(context::<bool>().as_deref(), Some(&false));
                    root(|| assert!(context::<u32>().is_none()));
                });
            });
            assert!(context::<bool>().is_none());
            assert_eq!(context::<u32>().as_deref(), Some(&7));
        });
        assert!(context::<u32>().is_none());
    }

    #[test]
    fn snapshots_share_only_the_current_prefix_and_survive_reentry() {
        fn shared(a: &Providers, b: &Providers) -> bool {
            Rc::ptr_eq(a.0.as_ref().unwrap(), b.0.as_ref().unwrap())
        }
        let outer = provide_eq(1u32, || {
            let a = Providers::capture();
            assert!(shared(&a, &Providers::capture()));
            root(|| assert!(Providers::capture().0.is_none()));
            let inner = provide_eq(2u32, Providers::capture);
            assert!(!a.equivalent(&inner));
            inner.enter(|| {
                assert_eq!(*context::<u32>().unwrap(), 2);
                assert!(shared(&inner, &Providers::capture()));
                provide_eq(false, || {
                    let nested = Providers::capture();
                    assert_eq!(nested.entries().len(), 3);
                    assert!(!shared(&inner, &nested));
                });
            });
            assert!(shared(&a, &Providers::capture()));
            a
        });
        let next = provide_eq(1u32, Providers::capture);
        assert!(outer.equivalent(&next));
        assert!(!shared(&outer, &next));
        assert!(Providers::capture().0.is_none());
    }

    #[test]
    fn sharing_is_not_equality_or_an_extra_lifetime_root() {
        let nan = provide_eq(f32::NAN, Providers::capture);
        assert!(!nan.equivalent(&nan));
        let value = Rc::new(());
        let weak = Rc::downgrade(&value);
        let (a, b) = provide(value, || (Providers::capture(), Providers::capture()));
        assert!(!a.equivalent(&b));
        drop(a);
        assert!(weak.upgrade().is_some());
        drop(b);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn unwinding_restores_context_before_dropping_user_values() {
        struct Probe;
        impl Drop for Probe {
            fn drop(&mut self) {
                assert!(context::<Self>().is_none());
                assert!(context::<bool>().is_some());
            }
        }
        provide(true, || {
            let result = std::panic::catch_unwind(|| {
                provide(Probe, || {
                    let captured = Providers::capture();
                    captured.enter(|| panic!("render"))
                })
            });
            assert!(result.is_err());
            assert!(context::<Probe>().is_none());
        });
    }
}
