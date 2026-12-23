//! ShowWindow can synchronously invoke GPUI callbacks. Resolve live handles
//! during a short App update; run native visibility changes *outside* it on
//! the same foreground thread, without awaiting between lookup and use.
use super::super::{Lifecycle, can_hide};
use gpui::{AnyWindowHandle, App};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashMap;
use windows_sys::Win32::{Foundation::HWND, UI::WindowsAndMessaging::*};

// Pair the HWND with GPUI's generational identity to guard against HWND reuse.
type Key = (AnyWindowHandle, isize);

#[derive(Default)]
struct Visibility {
    revision: usize,
    hidden: HashMap<Key, SHOW_WINDOW_CMD>,
}
impl gpui::Global for Visibility {}

fn request(cx: &mut App) -> usize {
    let state = cx.default_global::<Visibility>();
    state.revision = state.revision.wrapping_add(1);
    state.revision
}

fn current(cx: &App, revision: usize, hide: bool) -> bool {
    cx.global::<Visibility>().revision == revision
        && cx
            .try_global::<Lifecycle>()
            .is_some_and(|life| !life.quit_requested && life.hide_requested == hide)
}

fn windows(cx: &mut App) -> Vec<Key> {
    cx.windows()
        .into_iter()
        .filter_map(|handle| {
            handle
                .update(cx, |_, window, _| {
                    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
                        RawWindowHandle::Win32(raw) => Some((handle, raw.hwnd.get())),
                        _ => None,
                    }
                })
                .ok()
                .flatten()
        })
        .collect()
}

pub(in super::super) fn hide(cx: &mut App) {
    let revision = request(cx);
    cx.spawn(async move |app| {
        let Some(live) =
            app.update(|cx| (current(cx, revision, true) && can_hide(cx)).then(|| windows(cx)))
        else {
            return;
        };
        let mut hidden = Vec::new();
        for &key in &live {
            let hwnd = key.1 as HWND;
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            // SAFETY: a live GPUI Win32 window on its owning thread. The
            // return value of SW_HIDE reports whether it was actually visible.
            unsafe {
                if IsWindowVisible(hwnd) != 0
                    && GetWindowPlacement(hwnd, &mut placement) != 0
                    && ShowWindow(hwnd, SW_HIDE) != 0
                {
                    hidden.push((key, placement.showCmd as SHOW_WINDOW_CMD));
                }
            }
        }
        app.update(|cx| {
            let saved = &mut cx.global_mut::<Visibility>().hidden;
            saved.retain(|key, _| live.contains(key));
            saved.extend(hidden);
        });
    })
    .detach();
}

pub(in super::super) fn has_hidden(cx: &App) -> bool {
    cx.try_global::<Visibility>().is_some_and(|state| {
        let live = cx.windows();
        state.hidden.keys().any(|(window, _)| live.contains(window))
    })
}

pub(in super::super) fn reveal(cx: &mut App, target: AnyWindowHandle) {
    let revision = request(cx);
    cx.spawn(async move |app| {
        let Some((live, mut hidden)) = app.update(|cx| {
            if !current(cx, revision, false) {
                return None;
            }
            let hidden = std::mem::take(&mut cx.global_mut::<Visibility>().hidden);
            let live = if hidden.is_empty() {
                Vec::new()
            } else {
                windows(cx)
            };
            Some((live, hidden))
        }) else {
            return;
        };
        for key in live {
            let Some(previous) = hidden.remove(&key) else {
                continue;
            };
            // SAFETY: only revalidated HWNDs hidden by us. SW_SHOWNA retains
            // maximized geometry. Activate only after all restores finish.
            unsafe {
                ShowWindow(key.1 as HWND, restore(previous, key.0 == target));
            }
        }
        // Notifications and guarded quit can reveal without any tray.
        app.update(|cx| {
            if current(cx, revision, false) {
                cx.activate(true);
                let _ = target.update(cx, |_, w, _| w.activate_window());
            }
        });
    })
    .detach();
}

pub(super) fn restore(previous: SHOW_WINDOW_CMD, target: bool) -> SHOW_WINDOW_CMD {
    match previous {
        SW_SHOWMINIMIZED if target => SW_RESTORE,
        SW_SHOWMINIMIZED => SW_SHOWMINNOACTIVE,
        _ => SW_SHOWNA,
    }
}
