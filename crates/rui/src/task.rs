use gpui::{AppContext, Context};
use std::{collections::HashMap, future::Future};

/// An effect returned from an event handler. Background tasks use named slots;
/// a deferred component event needs neither a worker nor a slot.
#[must_use = "return the task from the event handler to start it"]
pub struct Task<S>(Effect<S>);

enum Effect<S> {
    Launch(Launch<S>),
    Update(Update),
}

/// Explicit outcome of a synchronous handler or task completion.
/// Return Unchanged only if no local visual state needs refreshing.
/// This does not suppress independent Store updates or native input handling.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Update {
    Changed,
    Unchanged,
}

impl<S> From<Update> for Task<S> {
    fn from(update: Update) -> Self {
        Self(Effect::Update(update))
    }
}

type Launch<S> = Box<dyn FnOnce(&mut Instance<S>, &mut Context<Instance<S>>)>;

impl<T: 'static> crate::Callback<T> {
    /// Return this effect from a component handler to notify its parent.
    /// Dispatch on the UI thread after the current state borrow ends. The
    /// queue retains a callback handle, not a template binding's weak owner.
    pub fn send<S: 'static>(&self, value: T) -> Task<S> {
        let callback = self.clone();
        Task::dispatch(move |cx| cx.defer(move |cx| callback.emit(value, cx)))
    }
}

// Exactly one notification policy owns each mounted instance.
#[derive(Default)]
pub(crate) enum Publication<S> {
    #[default]
    Plain,
    // Ordinary notifications, with lazily allocated per-site text values.
    TextValues(Option<Box<[gpui::SharedString]>>),
    Leaves(Box<crate::bindings::Cache<S>>),
    Projected(Box<dyn crate::projection::Project<S>>),
}

/// Stored in the same keyed GPUI entity as the model, never in a global table.
pub struct Instance<S> {
    pub(crate) state: S,
    pub(crate) publication: Publication<S>,
    window: Option<gpui::AnyWindowHandle>,
    generation: u64,
    running: HashMap<&'static str, (u64, gpui::Task<()>)>,
}

impl<S: 'static> Instance<S> {
    pub(crate) fn new(state: S, window: Option<gpui::AnyWindowHandle>) -> Self {
        Self {
            state,
            publication: Publication::Plain,
            window,
            generation: 0,
            running: HashMap::new(),
        }
    }

    // Synchronous events and accepted task completions have the same commit
    // point. Start chained effects before notifying the observing view once.
    pub(crate) fn dispatch<R: Into<Task<S>>>(
        &mut self,
        cx: &mut Context<Self>,
        handler: impl FnOnce(&mut S) -> R,
    ) {
        // Do not retain a stale plan after unwinding through user code. An
        // explicit Unchanged skips this publication, not future full renders.
        let mut publication = std::mem::take(&mut self.publication);
        let effect = handler(&mut self.state).into();
        if matches!(effect.0, Effect::Update(Update::Unchanged)) {
            if let Publication::Leaves(cache) = &publication
                && cache.changes(&self.state) == 0
            {
                self.publication = publication;
            }
            return;
        }
        effect.start(self, cx);
        match &mut publication {
            Publication::Plain | Publication::TextValues(_) => cx.notify(),
            Publication::Leaves(cache) => cache.commit(&self.state, cx),
            Publication::Projected(p) => {
                if p.evaluate(&self.state) {
                    #[cfg(any(test, feature = "binding-probe"))]
                    crate::projection::notified();
                    cx.notify();
                }
            }
        }
        self.publication = publication;
    }
}

impl<S> From<()> for Task<S> {
    fn from(_: ()) -> Self {
        Update::Changed.into()
    }
}

impl<S: 'static> Task<S> {
    /// Build an effect with a typed reply to this component. The receiver is
    /// weak, so a child window can safely outlive the component which opened it.
    pub fn with_callback<T: 'static, R: Into<Self> + 'static>(
        receive: fn(&mut S, T) -> R,
        build: impl FnOnce(crate::Callback<T>) -> Self + 'static,
    ) -> Self {
        Self(Effect::Launch(Box::new(move |instance, cx| {
            let reply = crate::runtime::bind(&cx.weak_entity(), receive, ());
            build(reply).start(instance, cx);
        })))
    }

    /// Run a synchronous UI effect during event dispatch, without a result task.
    pub(crate) fn dispatch(effect: impl FnOnce(&mut gpui::App) + 'static) -> Self {
        Self(Effect::Launch(Box::new(move |_, cx| effect(cx))))
    }

    /// Register app-owned work during dispatch, before the current window can
    /// close. Unlike a named worker, it outlives the instance that requested it.
    pub(crate) fn foreground<T: 'static, F: Future<Output = T> + 'static, R: Into<Self>>(
        launch: impl FnOnce(&mut gpui::App) -> F + 'static,
        apply: impl FnOnce(&mut S, T) -> R + 'static,
    ) -> Self {
        Self(Effect::Launch(Box::new(move |_, cx| {
            let work = launch(cx);
            cx.spawn(async move |weak, cx| {
                let result = work.await;
                let _ = weak.update(cx, |instance, cx| {
                    instance.dispatch(cx, |state| apply(state, result));
                });
            })
            .detach();
        })))
    }

    /// Requests involving user consent must stop when the requesting view goes
    /// away, even if the application continues to run in the background.
    pub(crate) fn scoped_foreground<T: 'static, F: Future<Output = T> + 'static, R: Into<Self>>(
        launch: impl FnOnce(&mut gpui::App) -> F + 'static,
        apply: impl FnOnce(&mut S, T) -> R + 'static,
    ) -> Self {
        Self(Effect::Launch(Box::new(move |_, cx| {
            let (stop, stopped) = async_channel::bounded::<()>(1);
            let release = cx.on_release(move |_, _| {
                stop.close();
            });
            let work = launch(cx);
            cx.spawn(async move |weak, cx| {
                let result = futures_lite::future::or(
                    async {
                        let _ = stopped.recv().await;
                        None
                    },
                    async { Some(work.await) },
                )
                .await;
                drop(release);
                if let Some(value) = result {
                    let _ = weak.update(cx, |instance, cx| {
                        instance.dispatch(cx, |state| apply(state, value))
                    });
                }
            })
            .detach();
        })))
    }

    /// Defer the window update until after the event's window borrow ends.
    /// Never retain the originating entity or borrow a window across an await.
    pub(crate) fn in_window<T: 'static, E: 'static, F, R: Into<Self>>(
        missing: E,
        launch: impl FnOnce(&mut gpui::Window, &mut gpui::App) -> F + 'static,
        apply: impl FnOnce(&mut S, Result<T, E>) -> R + 'static,
    ) -> Self
    where
        F: Future<Output = Result<T, E>> + 'static,
    {
        Self(Effect::Launch(Box::new(move |instance, cx| {
            let window = instance.window;
            cx.spawn(async move |weak, cx| {
                if weak.upgrade().is_none() {
                    return;
                }
                let work = window.and_then(|id| {
                    cx.update_window(id, |_, window, cx| launch(window, cx))
                        .ok()
                });
                let result = match work {
                    Some(work) => work.await,
                    None => Err(missing),
                };
                let _ = weak.update(cx, |instance, cx| {
                    instance.dispatch(cx, |state| apply(state, result));
                });
            })
            .detach();
        })))
    }

    /// Poll `work` on GPUI's background executor and apply the owned result
    /// on the UI thread, only if the originating instance and request still exist.
    pub fn run<T: Send + 'static, R: Into<Self>>(
        name: &'static str,
        work: impl Future<Output = T> + Send + 'static,
        apply: impl FnOnce(&mut S, T) -> R + 'static,
    ) -> Self {
        Self(Effect::Launch(Box::new(move |instance, cx| {
            instance.generation += 1;
            let generation = instance.generation;
            let worker = cx.background_spawn(work);
            let task = cx.spawn(async move |weak, cx| {
                let result = worker.await;
                let _ = weak.update(cx, |instance, cx| {
                    if instance.running.get(name).map(|(id, _)| *id) != Some(generation) {
                        return;
                    }
                    instance.running.remove(name);
                    instance.dispatch(cx, |state| apply(state, result));
                });
            });
            instance.running.insert(name, (generation, task));
        })))
    }

    /// Discard any pending result for `name`. This cannot undo external I/O.
    pub fn cancel(name: &'static str) -> Self {
        Self(Effect::Launch(Box::new(move |instance, _| {
            instance.running.remove(name);
        })))
    }

    pub(crate) fn start(self, instance: &mut Instance<S>, cx: &mut Context<Instance<S>>) {
        if let Effect::Launch(launch) = self.0 {
            launch(instance, cx);
        }
    }
}
