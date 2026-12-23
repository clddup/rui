//! Carbon's public hot-key API works without monitoring other applications' input.
use super::{Event, Keystroke, Lease, Sender, io};
use std::{cell::RefCell, collections::HashMap, ffi::c_void, ptr::null_mut};

type Ref = *mut c_void;
#[repr(C)]
#[derive(Default)]
struct HotKeyId {
    signature: u32,
    id: u32,
}
#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}
const SIGNATURE: u32 = u32::from_be_bytes(*b"RuIK");
const PRESSED: EventType = EventType {
    class: u32::from_be_bytes(*b"keyb"),
    kind: 5,
};
const UNHANDLED: i32 = -9874;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Ref;
    fn InstallEventHandler(
        target: Ref,
        handler: unsafe extern "C" fn(Ref, Ref, Ref) -> i32,
        count: usize,
        events: *const EventType,
        data: Ref,
        out: *mut Ref,
    ) -> i32;
    fn RemoveEventHandler(handler: Ref) -> i32;
    fn GetEventParameter(
        event: Ref,
        name: u32,
        kind: u32,
        actual: *mut u32,
        size: usize,
        used: *mut usize,
        data: Ref,
    ) -> i32;
    fn RegisterEventHotKey(
        code: u32,
        modifiers: u32,
        id: HotKeyId,
        target: Ref,
        options: u32,
        out: *mut Ref,
    ) -> i32;
    fn UnregisterEventHotKey(hotkey: Ref) -> i32;
}

#[derive(Default)]
struct Routes {
    handler: Ref,
    next: u32,
    keys: HashMap<u32, Sender<Event>>,
}
thread_local! { static ROUTES: RefCell<Routes> = RefCell::default(); }

fn deliver(key: HotKeyId) -> i32 {
    if key.signature == SIGNATURE
        && ROUTES
            .try_with(|routes| {
                let Ok(routes) = routes.try_borrow() else {
                    return false;
                };
                let Some(sender) = routes.keys.get(&key.id) else {
                    return false;
                };
                let _ = sender.try_send(Event::Pressed);
                true
            })
            .unwrap_or(false)
    {
        0
    } else {
        UNHANDLED
    }
}

unsafe extern "C" fn pressed(_: Ref, event: Ref, _: Ref) -> i32 {
    let mut key = HotKeyId::default();
    // SAFETY: Carbon supplies a live keyboard event. Only copy the documented
    // direct object into an exactly sized EventHotKeyID, never a Rust pointer.
    let status = unsafe {
        GetEventParameter(
            event,
            u32::from_be_bytes(*b"----"),
            u32::from_be_bytes(*b"hkid"),
            null_mut(),
            size_of::<HotKeyId>(),
            null_mut(),
            (&raw mut key).cast(),
        )
    };
    if status != 0 {
        return UNHANDLED;
    }
    deliver(key)
}

fn key_code(name: &str) -> u32 {
    // kVK_ANSI_* physical positions from HIToolbox/Events.h.
    const LETTERS: [u32; 26] = [
        0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16,
        6,
    ];
    const DIGITS: [u32; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
    match name.as_bytes() {
        [c @ b'a'..=b'z'] => LETTERS[(c - b'a') as usize],
        [c @ b'0'..=b'9'] => DIGITS[(c - b'0') as usize],
        b"space" => 49,
        _ => unreachable!("validated key"),
    }
}

fn check(status: i32) -> io::Result<()> {
    match status {
        0 => Ok(()),
        -9878 => Err(io::ErrorKind::AlreadyExists.into()),
        -9879 => Err(io::ErrorKind::InvalidInput.into()),
        status => Err(io::Error::other(format!("Carbon hot key error {status}"))),
    }
}

impl Routes {
    fn remove_unused_handler(&mut self) {
        // SAFETY: only the owning main thread can access this registration.
        if self.keys.is_empty()
            && !self.handler.is_null()
            && unsafe { RemoveEventHandler(self.handler) } == 0
        {
            self.handler = null_mut();
        }
    }
}

pub(super) fn register(key: &Keystroke, tx: Sender<Event>) -> io::Result<Lease> {
    let _main = objc2_foundation::MainThreadMarker::new().ok_or(io::ErrorKind::Unsupported)?;
    let m = key.modifiers;
    let modifiers = (m.platform as u32) << 8
        | (m.shift as u32) << 9
        | (m.alt as u32) << 11
        | (m.control as u32) << 12;
    ROUTES.with_borrow_mut(|routes| {
        let id = routes
            .next
            .checked_add(1)
            .ok_or(io::ErrorKind::ResourceBusy)?;
        routes.next = id;
        let mut hotkey = null_mut();
        // SAFETY: the process event target is accessed on the main thread, the
        // callback is static, and the returned references have exactly one owner.
        unsafe {
            let target = GetApplicationEventTarget();
            if routes.handler.is_null() {
                let mut handler = null_mut();
                check(InstallEventHandler(
                    target,
                    pressed,
                    1,
                    &PRESSED,
                    null_mut(),
                    &mut handler,
                ))?;
                routes.handler = handler;
            }
            if let Err(error) = check(RegisterEventHotKey(
                key_code(&key.key),
                modifiers,
                HotKeyId {
                    signature: SIGNATURE,
                    id,
                },
                target,
                0,
                &mut hotkey,
            )) {
                routes.remove_unused_handler();
                return Err(error);
            }
        }
        routes.keys.insert(id, tx);
        Ok(Lease {
            label: None,
            cleanup: Some(Box::new(move || {
                ROUTES.with_borrow_mut(|routes| {
                    routes.keys.remove(&id);
                    // SAFETY: the non-Send lease exclusively owns this Carbon handle.
                    unsafe {
                        UnregisterEventHotKey(hotkey);
                    }
                    routes.remove_unused_handler();
                });
            })),
        })
    })
}

#[test]
fn only_our_live_hot_key_ids_route_without_os_registration() {
    let (tx, rx) = async_channel::bounded(2);
    ROUTES.with_borrow_mut(|routes| routes.keys.insert(7, tx));
    assert_eq!(
        deliver(HotKeyId {
            signature: 42,
            id: 7
        }),
        UNHANDLED
    );
    assert_eq!(
        deliver(HotKeyId {
            signature: SIGNATURE,
            id: 7
        }),
        0
    );
    ROUTES.with_borrow_mut(|routes| routes.keys.remove(&7));
    assert_eq!(
        deliver(HotKeyId {
            signature: SIGNATURE,
            id: 7
        }),
        UNHANDLED
    );
    assert_eq!(rx.len(), 1);
    assert_eq!(key_code("k"), 40);
    assert_eq!(
        check(-9878).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
}
