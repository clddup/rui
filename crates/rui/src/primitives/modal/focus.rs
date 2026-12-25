//! One transaction per window. GPUI may release the outgoing element after
//! the replacement has already been laid out, even at the same Rui site.
use gpui::{App, Context, EntityId, FocusHandle, Global, WeakFocusHandle, Window, WindowId};
use std::collections::HashMap;

#[derive(Default)]
struct Windows(HashMap<WindowId, Stack>);
impl Global for Windows {}

#[derive(Default)]
struct Stack {
    layers: Vec<Layer>,
    background: Option<WeakFocusHandle>,
    settled: Option<EntityId>,
    pending: bool,
}

struct Layer {
    id: EntityId,
    host: WeakFocusHandle,
    child: Option<WeakFocusHandle>,
}

pub(super) struct Mount {
    pub host: FocusHandle,
    id: EntityId,
}

impl Mount {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let key = window.window_handle().window_id();
        if !cx.has_global::<Windows>() {
            cx.set_global(Windows::default());
            cx.on_window_closed(|cx, id| {
                cx.global_mut::<Windows>().0.remove(&id);
            })
            .detach();
        }
        let id = cx.entity_id();
        let host = cx.focus_handle();
        let focused = window.focused(cx);
        let stack = cx.global_mut::<Windows>().0.entry(key).or_default();
        if let Some(top) = stack.layers.last_mut() {
            if let Some(focus) = focused
                && top
                    .host
                    .upgrade()
                    .is_some_and(|host| host.contains(&focus, window))
            {
                top.child = Some(focus.downgrade());
            }
        } else if stack.settled.is_none() {
            stack.background = focused.map(|focus| focus.downgrade());
        }
        stack.layers.push(Layer {
            id,
            host: host.downgrade(),
            child: None,
        });
        schedule(key, window, cx);
        cx.on_release_in(window, move |mount, window, cx| {
            if let Some(stack) = cx.global_mut::<Windows>().0.get_mut(&key) {
                stack.layers.retain(|layer| layer.id != mount.id);
                schedule(key, window, cx);
            }
        })
        .detach();
        Self { host, id }
    }

    pub fn index(&self, window: &Window, cx: &App) -> usize {
        cx.global::<Windows>().0[&window.window_handle().window_id()]
            .layers
            .iter()
            .position(|layer| layer.id == self.id)
            .expect("mounted dialog")
    }
}

pub(super) fn is_top(key: WindowId, id: EntityId, cx: &App) -> bool {
    cx.global::<Windows>()
        .0
        .get(&key)
        .and_then(|stack| stack.layers.last())
        .is_some_and(|layer| layer.id == id)
}

// Programmatic requests bypass GPUI's Tab handling. The active trap lookup
// depends on the current focus, which may be empty after a child disappears.
pub(in crate::primitives) fn focus_scope(window: &Window, cx: &App) -> Option<FocusHandle> {
    cx.try_global::<Windows>()?
        .0
        .get(&window.window_handle().window_id())?
        .layers
        .iter()
        .rev()
        .filter_map(|layer| layer.host.upgrade())
        .find(|host| host.is_rendered(window))
}

fn schedule(key: WindowId, window: &Window, cx: &mut App) {
    let stack = cx.global_mut::<Windows>().0.get_mut(&key).unwrap();
    if std::mem::replace(&mut stack.pending, true) {
        return;
    }
    window.defer(cx, move |window, cx| {
        let windows = &mut cx.global_mut::<Windows>().0;
        let Some(stack) = windows.get_mut(&key) else {
            return;
        };
        stack.pending = false;
        // Recompute layer priorities and the single modal accessibility flag.
        window.refresh();
        let target = if let Some(top) = stack.layers.last() {
            if stack.settled == Some(top.id) {
                return;
            }
            stack.settled = Some(top.id);
            top.host.upgrade().and_then(|host| {
                host.is_rendered(window).then(|| {
                    top.child
                        .as_ref()
                        .and_then(WeakFocusHandle::upgrade)
                        .filter(|child| host.contains(child, window))
                        .unwrap_or(host)
                })
            })
        } else {
            let background = stack.background.take();
            windows.remove(&key);
            background
                .and_then(|handle| handle.upgrade())
                .filter(|handle| handle.is_rendered(window))
        };
        if let Some(handle) = target {
            handle.focus(window, cx);
        } else {
            window.blur(cx);
        }
    });
}
