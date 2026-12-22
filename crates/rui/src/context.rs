//! Typed context for synchronous view construction. No app singleton or global registry.
use std::{any::Any, cell::RefCell, rc::Rc};

// None delimits a root, including reentrant window rendering on the same UI thread.
thread_local! {
    static FRAMES: RefCell<Vec<Option<Rc<dyn Any>>>> = const { RefCell::new(Vec::new()) };
}

/// Nearest value provided during this render, up to the current root.
/// For a deferred callback, capture the returned handle while rendering.
pub fn context<T: 'static>() -> Option<Rc<T>> {
    FRAMES.with_borrow(|stack| {
        for entry in stack.iter().rev() {
            let value = entry.as_ref()?;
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
    frame(Some(Rc::new(value)), body)
}

pub(crate) fn root<R>(render: impl FnOnce() -> R) -> R {
    frame(None, render)
}

fn frame<R>(value: Option<Rc<dyn Any>>, body: impl FnOnce() -> R) -> R {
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
