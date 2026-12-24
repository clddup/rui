//! Typed context for synchronous view construction. No app singleton or global registry.
use std::{any::Any, cell::RefCell, rc::Rc};

type Equal = fn(&dyn Any, &dyn Any) -> bool;

#[derive(Clone)]
struct Entry {
    value: Rc<dyn Any>,
    eq: Option<Equal>,
}

// None delimits a root, including reentrant window rendering on the same UI thread.
thread_local! {
    static FRAMES: RefCell<Vec<Option<Entry>>> = const { RefCell::new(Vec::new()) };
}

/// Nearest value provided during this render, up to the current root.
/// For a deferred callback, capture the returned handle while rendering.
pub fn context<T: 'static>() -> Option<Rc<T>> {
    crate::projection::require_external_scope();
    FRAMES.with_borrow(|stack| {
        for entry in stack.iter().rev() {
            let value = &entry.as_ref()?.value;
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
pub(crate) struct Providers(Vec<Entry>);

impl Providers {
    pub(crate) fn capture() -> Self {
        FRAMES.with_borrow(|stack| {
            let start = stack.iter().rposition(Option::is_none).map_or(0, |n| n + 1);
            Self(stack[start..].iter().flatten().cloned().collect())
        })
    }

    pub(crate) fn equivalent(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self.0.iter().zip(&other.0).all(|(a, b)| {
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
            frames.extend(self.0.iter().cloned().map(Some));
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
    FRAMES.with_borrow_mut(|stack| stack.push(value));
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
    fn unwinding_restores_context_before_dropping_user_values() {
        struct Probe;
        impl Drop for Probe {
            fn drop(&mut self) {
                assert!(context::<Self>().is_none());
                assert!(context::<bool>().is_some());
            }
        }
        provide(true, || {
            assert!(std::panic::catch_unwind(|| provide(Probe, || panic!("render"))).is_err());
            assert!(context::<Probe>().is_none());
        });
    }
}
