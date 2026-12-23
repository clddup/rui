//! A private message window per registration, independent of the tray lifetime.
use super::{Event, Keystroke, Lease, Sender, io};
use std::{cell::RefCell, collections::HashMap, ptr::null_mut};
use windows_sys::{
    Win32::{
        Foundation::*,
        UI::{
            Input::KeyboardAndMouse::{
                MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
                UnregisterHotKey, VK_SPACE,
            },
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE, WM_HOTKEY},
        },
    },
    core::w,
};

thread_local! { static ROUTES: RefCell<HashMap<HWND, Sender<Event>>> = RefCell::default(); }
const ID: i32 = 1;

unsafe extern "system" fn message(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_HOTKEY && w == ID as usize {
        let _ = ROUTES.try_with(|routes| {
            if let Ok(map) = routes.try_borrow()
                && let Some(sender) = map.get(&hwnd)
            {
                let _ = sender.try_send(Event::Pressed);
            }
        });
        return 0;
    }
    // SAFETY: pass unchanged messages to the original STATIC window procedure.
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}

fn parameters(key: &Keystroke) -> (u32, u32) {
    let m = key.modifiers;
    let mut flags = MOD_NOREPEAT;
    for (enabled, flag) in [
        (m.alt, MOD_ALT),
        (m.control, MOD_CONTROL),
        (m.shift, MOD_SHIFT),
        (m.platform, MOD_WIN),
    ] {
        if enabled {
            flags |= flag;
        }
    }
    let vk = if key.key == "space" {
        VK_SPACE as u32
    } else {
        key.key.as_bytes()[0].to_ascii_uppercase() as u32
    };
    (flags, vk)
}

pub(super) fn register(key: &Keystroke, tx: Sender<Event>) -> io::Result<Lease> {
    let (flags, vk) = parameters(key);
    // SAFETY: GPUI pumps all windows on this thread. No Rust address is stored
    // in the HWND. On every failure we release resources in reverse order.
    let hwnd = unsafe {
        let hwnd = CreateWindowExW(
            0,
            w!("STATIC"),
            null_mut(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null_mut(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        if SetWindowSubclass(hwnd, Some(message), 1, 0) == 0 {
            DestroyWindow(hwnd);
            return Err(io::Error::other(
                "could not attach shortcut window procedure",
            ));
        }
        if RegisterHotKey(hwnd, ID, flags, vk) == 0 {
            let error = io::Error::last_os_error();
            RemoveWindowSubclass(hwnd, Some(message), 1);
            DestroyWindow(hwnd);
            return Err(
                if error.raw_os_error() == Some(ERROR_HOTKEY_ALREADY_REGISTERED as i32) {
                    io::ErrorKind::AlreadyExists.into()
                } else {
                    error
                },
            );
        }
        hwnd
    };
    ROUTES.with_borrow_mut(|routes| routes.insert(hwnd, tx));
    Ok(Lease {
        label: None,
        cleanup: Some(Box::new(move || {
            ROUTES.with_borrow_mut(|routes| routes.remove(&hwnd));
            // SAFETY: the non-Send lease exclusively owns this HWND on its creating thread.
            unsafe {
                UnregisterHotKey(hwnd, ID);
                RemoveWindowSubclass(hwnd, Some(message), 1);
                DestroyWindow(hwnd);
            }
        })),
    })
}

#[test]
fn maps_modifiers_without_registering_a_system_hotkey() {
    assert_eq!(
        parameters(&Keystroke::parse("ctrl-alt-k").unwrap()),
        (MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, b'K' as u32)
    );
}
