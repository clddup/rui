//! Latest-value data sources. Only the wake signal crosses the UI boundary.
//! A dependency belongs to the synchronous Rui root which actually read it.
use gpui::{Context, Subscription, Window};
#[cfg(test)]
mod tests;
use std::{
    any::Any,
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// Shared immutable snapshots. Clone this handle to publish from Rust workers.
/// This is for current values, not a queue of commands or deltas.
pub struct Store<T>(Arc<Mutex<Model<T>>>);

// Equality means "same source", never "same current value". Store reads
// install their own view subscription even if the props handle stays equal.
impl<T> PartialEq for Store<T> {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
impl<T> Eq for Store<T> {}

struct Model<T> {
    value: Arc<T>,
    revision: Arc<()>,
    listeners: HashMap<u64, Arc<Signal>>,
    next: u64,
}

impl<T> Model<T> {
    fn published(&mut self) -> impl Iterator<Item = Arc<Signal>> + use<T> {
        // A render pin or subscriber comparing this version always holds
        // its own Arc. No observer can distinguish two unobserved versions.
        if Arc::get_mut(&mut self.revision).is_none() {
            self.revision = Arc::new(());
        }
        // Most stores have one window. Capture the complete fanout under
        // the lock, but allocate a list only for the remaining windows.
        let mut listeners = self.listeners.values().cloned();
        let first = listeners.next();
        first.into_iter().chain(listeners.collect::<Vec<_>>())
    }
}

impl<T> Clone for Store<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T: Default + 'static> Default for Store<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T: 'static> Store<T> {
    pub fn new(value: T) -> Self {
        Self(Arc::new(Mutex::new(Model {
            value: Arc::new(value),
            revision: Arc::new(()),
            listeners: HashMap::new(),
            next: 0,
        })))
    }

    /// Publish a complete snapshot. Intermediate snapshots may be skipped.
    /// Only a change to a selected value requests a render.
    pub fn set(&self, mut value: T) {
        crate::projection::require_external_scope();
        // Don't swap a large payload under the mutex. For small values a
        // burst can reuse its slot unless a reader holds an Arc *or Weak*.
        if size_of::<T>() <= 128 {
            let mut model = self.0.lock().unwrap();
            if let Some(slot) = Arc::get_mut(&mut model.value) {
                std::mem::swap(slot, &mut value);
                let listeners = model.published();
                drop(model);
                for signal in listeners {
                    signal.wake();
                }
                return; // Drop the displaced value outside the lock, after wake.
            }
        }
        // Allocation happens outside the lock. Another writer can win the
        // race; publish against the latest model, not the one checked above.
        let value = Arc::new(value);
        let (old, listeners) = {
            let mut model = self.0.lock().unwrap();
            let old = std::mem::replace(&mut model.value, value);
            (old, model.published())
        };
        for signal in listeners {
            signal.wake();
        }
        drop(old);
    }

    /// Read the latest snapshot without subscribing, e.g. in an event handler.
    /// Held snapshots are immutable. A raw address after dropping the snapshot
    /// is not a version token; carry a sequence number if you need one.
    pub fn snapshot(&self) -> Arc<T> {
        crate::projection::require_external_scope();
        self.0.lock().unwrap().value.clone()
    }

    /// Subscribe the synchronous Rui render to a projected value. Calls outside
    /// rendering are one-shot reads. Use a pure function of this snapshot only:
    /// it may run again on the UI thread to check whether invalidation is needed.
    pub fn select<V: Clone + PartialEq + 'static>(&self, project: impl Fn(&T) -> V + 'static) -> V {
        crate::projection::require_external_scope();
        let key = self.key();
        let frame = CURRENT.with_borrow_mut(|frame| {
            let (epoch, reads) = frame.as_mut()?;
            let register = reads
                .sources
                .get_mut(&key)
                .is_none()
                .then(|| reads.signal.get_or_insert_with(Signal::new).clone());
            Some((epoch.clone(), register))
        });
        let Some((epoch, register)) = frame else {
            return project(&self.snapshot());
        };
        let (snapshot, registration) = epoch.pin(self, register, |pin| pin.value.clone());
        if let Some(source) = registration {
            CURRENT.with_borrow_mut(|frame| {
                frame
                    .as_mut()
                    .unwrap()
                    .1
                    .sources
                    .insert(key, Box::new(source));
            });
        }
        let value = project(&snapshot);
        let previous = value.clone();
        CURRENT.with_borrow_mut(|frame| {
            let source = frame.as_mut().unwrap().1.sources.get_mut(&key).unwrap();
            let source = (source.as_mut() as &mut dyn Any)
                .downcast_mut::<Source<T>>()
                .unwrap();
            source
                .checks
                .push(Box::new(move |next| project(next) != previous));
        });
        value
    }

    fn key(&self) -> usize {
        Arc::as_ptr(&self.0) as usize
    }
}

// Pinning and subscribing are separate: siblings read the same revision but
// must still be woken independently. Pinned owns the key's allocation.
struct Pinned<T> {
    _store: Store<T>,
    value: Arc<T>,
    revision: Arc<()>,
}

// Per-render maps have no removals. Keep a single source inline, and promote
// on the second distinct key. Both variants own the pins/subscriptions.
#[derive(Default)]
enum ReadMap<V> {
    #[default]
    Empty,
    One(usize, V),
    Many(HashMap<usize, V>),
}

impl<V> ReadMap<V> {
    fn get_mut(&mut self, key: &usize) -> Option<&mut V> {
        match self {
            Self::One(k, value) if k == key => Some(value),
            Self::Many(map) => map.get_mut(key),
            _ => None,
        }
    }

    fn insert(&mut self, key: usize, value: V) -> &mut V {
        match self {
            Self::Empty => *self = Self::One(key, value),
            Self::One(..) => {
                let Self::One(k, v) = std::mem::take(self) else {
                    unreachable!()
                };
                *self = Self::Many(HashMap::from([(k, v), (key, value)]));
            }
            Self::Many(map) => return map.entry(key).or_insert(value),
        }
        self.get_mut(&key).unwrap()
    }
}

#[derive(Default)]
pub(crate) struct BuildEpoch(RefCell<ReadMap<Box<dyn Any>>>);

impl BuildEpoch {
    fn pin<T: 'static, R>(
        &self,
        store: &Store<T>,
        register: Option<Arc<Signal>>,
        read: impl FnOnce(&Pinned<T>) -> R,
    ) -> (R, Option<Source<T>>) {
        let key = store.key();
        let mut pinned = self.0.borrow_mut();
        let mut registration = None;
        let mut late = false;
        let slot = pinned.get_mut(&key);
        let mut model = (register.is_some() || slot.is_none()).then(|| store.0.lock().unwrap());
        let pin = match slot {
            Some(pin) => pin,
            None => {
                let m = model.as_ref().unwrap();
                pinned.insert(
                    key,
                    Box::new(Pinned {
                        _store: store.clone(),
                        value: m.value.clone(),
                        revision: m.revision.clone(),
                    }),
                )
            }
        }
        .downcast_ref::<Pinned<T>>()
        .unwrap();
        if let Some(signal) = &register {
            let m = model.as_mut().unwrap();
            let id = m.next;
            m.next += 1;
            m.listeners.insert(id, signal.clone());
            late = !Arc::ptr_eq(&pin.revision, &m.revision);
            registration = Some(Source {
                store: store.clone(),
                id,
                revision: pin.revision.clone(),
                checks: Default::default(),
            });
        }
        drop(model);
        // Internal projection only: never run the user's selector while
        // holding the epoch borrow or the model lock.
        let value = read(pin);
        drop(pinned);
        if late {
            // A publish between parent read and child registration missed this listener.
            register.unwrap().wake();
        }
        (value, registration)
    }
}

trait Tracked: Any {
    fn changed(&mut self) -> bool;
    fn current(&self, epoch: &BuildEpoch) -> bool;
}

type Check<T> = Box<dyn Fn(&T) -> bool>;
struct Source<T> {
    store: Store<T>,
    revision: Arc<()>,
    checks: smallvec::SmallVec<[Check<T>; 1]>,
    id: u64,
}

impl<T: 'static> Tracked for Source<T> {
    fn changed(&mut self) -> bool {
        let (value, revision) = {
            let model = self.store.0.lock().unwrap();
            if Arc::ptr_eq(&self.revision, &model.revision) {
                return false;
            }
            (model.value.clone(), model.revision.clone())
        };
        if self.checks.iter().any(|check| check(&value)) {
            return true;
        }
        // All selections still match the rendered view. A concurrent publish
        // during the checks must remain pending, so only accept this snapshot.
        self.revision = revision;
        false
    }

    fn current(&self, epoch: &BuildEpoch) -> bool {
        epoch
            .pin(&self.store, None, |pin| {
                Arc::ptr_eq(&pin.revision, &self.revision)
            })
            .0
    }
}

impl<T> Drop for Source<T> {
    fn drop(&mut self) {
        self.store.0.lock().unwrap().listeners.remove(&self.id);
    }
}

struct Signal {
    tx: async_channel::Sender<()>,
    rx: async_channel::Receiver<()>,
    visible: AtomicBool,
}

impl Signal {
    fn new() -> Arc<Self> {
        let (tx, rx) = async_channel::bounded(1);
        Arc::new(Self {
            tx,
            rx,
            visible: AtomicBool::new(true),
        })
    }

    fn wake(&self) {
        if self.visible.load(Ordering::Acquire) {
            let _ = self.tx.try_send(());
        }
    }
}

#[derive(Default)]
pub(crate) struct Reads {
    signal: Option<Arc<Signal>>,
    sources: ReadMap<Box<dyn Tracked>>,
    pub(crate) requires_render: bool,
}

type Frame = (Rc<BuildEpoch>, Reads);

pub(crate) fn require_render() {
    CURRENT.with_borrow_mut(|current| {
        if let Some((_, reads)) = current {
            reads.requires_render = true;
        }
    });
}

thread_local! {
    static CURRENT: RefCell<Option<Frame>> = const { RefCell::new(None) };
}

pub(crate) struct Watch {
    reads: Reads,
    _visibility: Subscription,
    _worker: gpui::Task<()>,
}

impl Watch {
    pub(crate) fn current(&self, epoch: &BuildEpoch) -> bool {
        match &self.reads.sources {
            ReadMap::Empty => true,
            ReadMap::One(_, s) => s.current(epoch),
            ReadMap::Many(map) => map.values().all(|s| s.current(epoch)),
        }
    }
}

struct Restore(Option<Frame>);
impl Drop for Restore {
    fn drop(&mut self) {
        drop(CURRENT.replace(self.0.take()));
    }
}

pub(crate) fn untracked<R>(body: impl FnOnce() -> R) -> R {
    let _restore = Restore(CURRENT.take());
    body()
}

#[cfg(test)]
fn capture<R>(watch: &Option<Watch>, body: impl FnOnce() -> R) -> (R, Reads) {
    capture_in(&Default::default(), watch, body)
}

pub(crate) fn capture_in<R>(
    epoch: &Rc<BuildEpoch>,
    watch: &Option<Watch>,
    body: impl FnOnce() -> R,
) -> (R, Reads) {
    let reads = Reads {
        signal: watch.as_ref().and_then(|w| w.reads.signal.clone()),
        ..Default::default()
    };
    let restore = Restore(CURRENT.replace(Some((epoch.clone(), reads))));
    let view = body();
    let (_, reads) = CURRENT.take().unwrap();
    drop(restore);
    (view, reads)
}

impl Reads {
    fn changed(&mut self) -> bool {
        match &mut self.sources {
            ReadMap::Empty => false,
            ReadMap::One(_, s) => s.changed(),
            ReadMap::Many(map) => map.values_mut().any(|s| s.changed()),
        }
    }

    pub(crate) fn install<T: 'static>(
        self,
        owner: &mut T,
        window: &Window,
        cx: &mut Context<T>,
        access: fn(&mut T) -> &mut Option<Watch>,
    ) {
        let watch = access(owner);
        if matches!(self.sources, ReadMap::Empty) {
            *watch = None;
            return;
        }
        if let Some(w) = watch {
            w.reads = self;
            return;
        }
        let signal = self.signal.clone().unwrap();
        let rx = signal.rx.clone();
        signal.visible.store(window.is_visible(), Ordering::Release);
        let visibility_signal = signal.clone();
        let visibility = window.observe_window_visibility(move |visibility, _, _| {
            visibility_signal
                .visible
                .store(visibility.is_visible(), Ordering::Release);
            // Reconcile even if the last publication was made while hidden.
            visibility_signal.wake();
        });
        let worker = cx.spawn(async move |root, cx| {
            while rx.recv().await.is_ok() {
                // GPUI owns the dirty bit. A second "pending until render"
                // flag would suppress reconciliation after an interrupted frame.
                if signal.visible.load(Ordering::Acquire)
                    && root
                        .update(cx, |root, cx| {
                            if let Some(w) = access(root)
                                && w.reads.changed()
                            {
                                cx.notify();
                            }
                        })
                        .is_err()
                {
                    break;
                }
                // A continuous publisher must not keep recv() immediately
                // ready for an unbounded number of iterations in one UI turn.
                if !rx.is_empty() {
                    futures_lite::future::yield_now().await;
                }
            }
        });
        *watch = Some(Watch {
            reads: self,
            _visibility: visibility,
            _worker: worker,
        });
    }
}
