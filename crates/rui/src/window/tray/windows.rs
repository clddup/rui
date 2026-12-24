//! The notification window and menu loop belong to a dedicated Win32 thread.
//! Only owned Rust messages cross into GPUI's foreground task.
use super::{
    Kind, Lifecycle, MenuItem, Tracking, Tray,
    updates::{self, Outcome, Queue, ResultRx},
};
use gpui::{App, AsyncApp};
use std::{
    cell::Cell,
    io,
    ptr::{null, null_mut},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use windows_sys::{
    Win32::{
        Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

mod resources;
#[cfg(test)]
mod tests;
mod visibility;
use resources::Entry;
pub(super) use visibility::{has_hidden, hide, reveal};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(2);
const SHUTDOWN_TIMEOUT: Duration = Duration::from_millis(100);
const WAKE: u32 = WM_APP;
const OPEN: u32 = WM_APP + 1;
const FIRST_CALLBACK: u32 = WM_APP + 2;
const LAST_CALLBACK: u32 = 0xbfff;
const ICON_ID: u32 = 1;
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

struct Update {
    tray: Tray,
    reply: Reply,
}

enum Reply {
    Sync(mpsc::Sender<io::Result<()>>),
    Async(async_channel::Sender<io::Result<()>>),
}

impl Reply {
    fn send(self, result: io::Result<()>) {
        match self {
            Self::Sync(tx) => {
                let _ = tx.send(result);
            }
            Self::Async(tx) => {
                let _ = tx.try_send(result);
            }
        }
    }
}

pub(super) struct Item {
    hwnd: usize,
    updates: mpsc::Sender<Update>,
    finished: mpsc::Receiver<()>,
    events: async_channel::Receiver<(usize, Kind)>,
    generation: Arc<AtomicUsize>,
    queue: Queue,
    _listener: gpui::Task<()>,
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "Windows tray thread stopped")
}

fn wait<T>(reply: &mpsc::Receiver<io::Result<T>>, timeout: Duration) -> io::Result<T> {
    reply.recv_timeout(timeout).map_err(|error| match error {
        mpsc::RecvTimeoutError::Timeout => {
            io::Error::new(io::ErrorKind::TimedOut, "Windows tray did not respond")
        }
        mpsc::RecvTimeoutError::Disconnected => stopped(),
    })?
}

impl Item {
    pub(super) fn new(tray: Tray, app: AsyncApp) -> io::Result<Self> {
        let queue = Queue::new(tray.recoverable());
        // A rendezvous prevents a late startup from entering GetMessage
        // after a timed-out caller has abandoned its HWND.
        let (ready, started) = mpsc::sync_channel(0);
        let (updates, commands) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        let (outgoing, events) = async_channel::unbounded();
        let generation = Arc::new(AtomicUsize::new(1));
        let current = generation.clone();
        thread::Builder::new()
            .name("rui-tray".into())
            .spawn(move || {
                if let Err(error) = run(tray, &ready, commands, &outgoing, &current) {
                    let _ = ready.send(Err(error));
                }
                current.store(0, Ordering::Release);
                let _ = done.send(());
            })?;
        let hwnd = wait(&started, STARTUP_TIMEOUT)
            .inspect_err(|_| generation.store(0, Ordering::Release))?;
        drop(started);

        let incoming = events.clone();
        let owner = Arc::downgrade(&generation);
        let listener = app.spawn(async move |app| {
            while let Ok((version, kind)) = incoming.recv().await {
                let owner = owner.clone();
                super::post(app, move |cx| {
                    // Check at delivery, not receipt. An action may already be
                    // queued when a replacement reuses the same command ID.
                    if version != 0
                        && owner
                            .upgrade()
                            .is_some_and(|g| g.load(Ordering::Acquire) == version)
                    {
                        super::dispatch(cx, kind);
                    }
                });
            }
            // Unlike user actions, loss must also disable hide during startup.
            if let Some(owner) = owner.upgrade() {
                owner.store(0, Ordering::Release);
                app.update(|cx| {
                    if cx.has_global::<Lifecycle>()
                        && let Some(item) = current_item(cx)
                        && Arc::ptr_eq(&item.generation, &owner)
                    {
                        item.queue.disconnect();
                        super::unavailable(cx);
                    }
                });
            }
        });
        Ok(Self {
            hwnd,
            updates,
            finished,
            events,
            generation,
            queue,
            _listener: listener,
        })
    }

    pub(super) fn available(&self) -> bool {
        self.generation.load(Ordering::Acquire) != 0 && !self.events.is_closed()
    }

    pub(super) fn can_hide(&self) -> bool {
        self.available() && self.queue.can_hide()
    }

    fn submit(&self, tray: Tray, reply: Reply) -> io::Result<()> {
        if !self.available() {
            return Err(stopped());
        }
        if self.updates.send(Update { tray, reply }).is_err() || !self.wake() {
            return Err(stopped());
        }
        Ok(())
    }

    pub(super) fn replace(&mut self, tray: Tray, _app: AsyncApp) -> io::Result<()> {
        if self.queue.busy() {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let recoverable = tray.recoverable();
        let (reply, result) = mpsc::channel();
        self.submit(tray, Reply::Sync(reply))
            .inspect_err(|_| self.stop())?;
        let result = wait(&result, updates::UPDATE_TIMEOUT);
        if result.is_ok() {
            self.queue.recoverable = recoverable;
        } else if result.as_ref().is_err_and(|e| {
            matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::BrokenPipe
            )
        }) {
            self.stop();
        }
        result
    }

    fn wake(&self) -> bool {
        // SAFETY: an opaque window handle, no borrowed message payload. A
        // full posted queue must not strand us inside a modal menu loop.
        unsafe {
            PostMessageW(self.hwnd as HWND, WAKE, 0, 0) != 0
                || SendNotifyMessageW(self.hwnd as HWND, WAKE, 0, 0) != 0
        }
    }

    fn stop(&self) {
        // Close the listener immediately, even if Explorer is hung in a
        // synchronous shell call. A cancelled generation cannot be revived.
        if self.generation.swap(0, Ordering::AcqRel) != 0 {
            self.events.close();
            self.wake();
        }
    }
}

fn current_item(cx: &mut App) -> Option<&mut Item> {
    cx.try_global::<Tracking>()?;
    cx.global_mut::<Tracking>().item.as_mut()
}

pub(super) fn enqueue(cx: &mut App, tray: Tray) -> io::Result<ResultRx> {
    let item = current_item(cx).ok_or_else(stopped)?;
    if !item.available() {
        return Err(stopped());
    }
    let result = item.queue.enqueue(tray)?;
    dispatch_next(cx);
    Ok(result)
}

fn dispatch_next(cx: &mut App) {
    while let Some((ticket, tray)) =
        current_item(cx).and_then(|item| item.queue.start(&item.generation))
    {
        // Hidden/pending windows may have changed since enqueue. Validate
        // again immediately before dispatch, in the same foreground turn.
        let (reply, receipt) = async_channel::bounded(1);
        let result = tray.validate_update(cx, false).and_then(|()| {
            current_item(cx)
                .ok_or_else(stopped)?
                .submit(tray, Reply::Async(reply))
        });
        if let Err(error) = result {
            if !complete(cx, ticket, Err(error)) {
                break;
            }
            continue;
        }
        let executor = cx.background_executor();
        let deadline = executor.timer(updates::UPDATE_TIMEOUT);
        // Resolve the deadline independently of a busy foreground executor.
        let ack = executor.spawn(updates::response(receipt, deadline));
        // App-owned: dropping a component must not cancel an in-flight commit.
        cx.spawn(async move |cx| {
            let result = ack.await;
            cx.update(|cx| {
                if complete(cx, ticket, result) {
                    dispatch_next(cx);
                }
            });
        })
        .detach();
        break;
    }
}

fn complete(cx: &mut App, ticket: updates::Ticket, result: io::Result<()>) -> bool {
    let Some(item) = current_item(cx) else {
        return false;
    };
    match item.queue.finish(&item.generation, ticket, result) {
        Outcome::Next => true,
        Outcome::Stale => false,
        Outcome::Stop => {
            // Only the event listener invokes unavailable, exactly once.
            item.stop();
            false
        }
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        self.stop();
        // Ordinarily the icon is deleted before shutdown. Never join a
        // stalled Explorer call on GPUI's thread; the worker owns cleanup.
        let _ = self.finished.recv_timeout(SHUTDOWN_TIMEOUT);
    }
}

// A sent broadcast can arrive inside GetMessage, Shell_NotifyIcon or the
// nested TrackPopupMenu loop. Never mutate or free native resources there.
thread_local! {
    static TASKBAR_CREATED: Cell<u32> = const { Cell::new(0) };
    static RESTART: Cell<bool> = const { Cell::new(false) };
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: this is the window's owning thread. All forwarded messages
    // contain only integers and are consumed outside the callback.
    unsafe {
        match msg {
            WAKE => {
                EndMenu();
                // A sent (rather than posted) WAKE can arrive inside GetMessage.
                PostMessageW(hwnd, WM_NULL, 0, 0);
            }
            WM_CLOSE => {
                EndMenu();
                PostQuitMessage(0);
            }
            _ if msg == TASKBAR_CREATED.get() => {
                RESTART.set(true);
                EndMenu();
                PostMessageW(hwnd, WM_NULL, 0, 0);
            }
            FIRST_CALLBACK..=LAST_CALLBACK => {
                if selection(l) {
                    PostMessageW(hwnd, OPEN, msg as usize, w as isize);
                }
            }
            _ => return DefWindowProcW(hwnd, msg, w, l),
        }
    }
    0
}

fn selection(l: LPARAM) -> bool {
    (l as u32 >> 16) == ICON_ID
        && matches!(
            l as u32 & 0xffff,
            NIN_SELECT | NIN_KEYSELECT | WM_CONTEXTMENU
        )
}

fn anchor(position: LPARAM) -> POINT {
    POINT {
        x: position as i16 as i32,
        y: (position >> 16) as i16 as i32,
    }
}

struct Owner {
    hwnd: HWND,
    module: HINSTANCE,
    class: Vec<u16>,
}

impl Owner {
    fn new() -> io::Result<Self> {
        // SAFETY: null selects the current executable. Class name storage
        // lives until after DestroyWindow and UnregisterClassW.
        unsafe {
            let module = GetModuleHandleW(null());
            if module.is_null() {
                return Err(io::Error::last_os_error());
            }
            let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
            if taskbar == 0 {
                return Err(io::Error::last_os_error());
            }
            TASKBAR_CREATED.set(taskbar);
            let class: Vec<_> = format!("RuiTray{:?}\0", thread::current().id())
                .encode_utf16()
                .collect();
            let descriptor = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module,
                lpszClassName: class.as_ptr(),
                ..Default::default()
            };
            if RegisterClassW(&descriptor) == 0 {
                return Err(io::Error::last_os_error());
            }
            // A message-only HWND would miss Explorer's broadcast.
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                module,
                null(),
            );
            if hwnd.is_null() {
                let error = io::Error::last_os_error();
                UnregisterClassW(class.as_ptr(), module);
                return Err(error);
            }
            Ok(Self {
                hwnd,
                module,
                class,
            })
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: both resources were created by this thread, in this order.
        unsafe {
            DestroyWindow(self.hwnd);
            UnregisterClassW(self.class.as_ptr(), self.module);
        }
    }
}

fn register(mut notify: impl FnMut(u32) -> bool, restart: bool) -> io::Result<()> {
    // Windows also broadcasts TaskbarCreated on DPI changes, when the old
    // icon may still exist. A successful MODIFY confirms it is ours.
    if !(notify(NIM_ADD) || restart && notify(NIM_MODIFY)) {
        return Err(io::Error::other("Windows could not add the tray icon"));
    }
    if !notify(NIM_SETVERSION) {
        notify(NIM_DELETE);
        return Err(io::Error::other(
            "Windows rejected tray notification version 4",
        ));
    }
    Ok(())
}

fn advance(generation: &AtomicUsize, version: usize) -> bool {
    version != 0
        && generation
            .compare_exchange(
                version,
                updates::next_generation(version),
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .is_ok()
}

fn run(
    tray: Tray,
    ready: &mpsc::SyncSender<io::Result<usize>>,
    updates: mpsc::Receiver<Update>,
    events: &async_channel::Sender<(usize, Kind)>,
    generation: &AtomicUsize,
) -> io::Result<()> {
    let owner = Owner::new()?;
    let mut entry = Entry::new(owner.hwnd, owner.module, tray, FIRST_CALLBACK)?;
    let active = || generation.load(Ordering::Acquire) != 0;
    if !active() {
        return Ok(());
    }
    register(|op| entry.notify(op), false)?;
    if ready.send(Ok(owner.hwnd as usize)).is_err() {
        entry.notify(NIM_DELETE);
        return Ok(());
    }
    let mut msg = MSG::default();
    while active() {
        // SAFETY: unfiltered queue on the owner thread. No GPUI references
        // or Rust borrows are exposed to the window procedure.
        if unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } <= 0 || !active() {
            break;
        }
        if msg.message == OPEN && msg.hwnd == owner.hwnd {
            if msg.wParam == entry.callback() as usize
                && let Some(kind) = entry.track(anchor(msg.lParam))
                && !RESTART.get()
            {
                let _ = events.try_send((generation.load(Ordering::Acquire), kind));
            }
        } else {
            // SAFETY: GetMessageW initialized msg on this thread.
            unsafe {
                DispatchMessageW(&msg);
            }
        }
        if !active() || RESTART.replace(false) && register(|op| entry.notify(op), true).is_err() {
            break;
        }
        match updates.try_recv() {
            Ok(update) => {
                let version = generation.load(Ordering::Acquire);
                let result = entry.replace(owner.module, update.tray, |candidate| {
                    active() && candidate.notify(NIM_MODIFY) && active()
                });
                if result.is_ok() {
                    if !advance(generation, version) {
                        break;
                    }
                } else if result
                    .as_ref()
                    .is_err_and(|error| error.kind() == io::ErrorKind::NotConnected)
                    && (!active() || register(|op| entry.notify(op), true).is_err())
                {
                    generation.store(0, Ordering::Release);
                }
                update.reply.send(result);
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => break,
        }
    }
    generation.store(0, Ordering::Release);
    events.close();
    entry.notify(NIM_DELETE);
    Ok(())
}
