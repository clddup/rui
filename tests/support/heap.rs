//! Process-wide Rust allocation counters for standalone probes, not timing.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

struct Meter;
#[global_allocator]
static HEAP: Meter = Meter;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicUsize = AtomicUsize::new(0);
static REQUESTED: AtomicUsize = AtomicUsize::new(0);

fn record(ptr: *mut u8, size: usize, old: usize) -> *mut u8 {
    if !ptr.is_null() {
        CALLS.fetch_add(1, Relaxed);
        REQUESTED.fetch_add(size, Relaxed);
        LIVE.fetch_add(size.wrapping_sub(old), Relaxed);
    }
    ptr
}

// SAFETY: All pointers, layouts and sizes pass unchanged to System. The
// counters never allocate, call user code or panic, even during TLS teardown.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(unsafe { System.alloc(layout) }, layout.size(), 0)
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        record(unsafe { System.alloc_zeroed(layout) }, layout.size(), 0)
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(
            unsafe { System.realloc(ptr, layout, size) },
            size,
            layout.size(),
        )
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[derive(Clone, Copy)]
pub struct Mark(usize, usize, usize);
impl Mark {
    pub fn live() -> usize {
        LIVE.load(Relaxed)
    }

    pub fn now() -> Self {
        Self(CALLS.load(Relaxed), REQUESTED.load(Relaxed), Self::live())
    }
    pub fn delta(self) -> (usize, usize, i64) {
        let end = Self::now();
        (end.0 - self.0, end.1 - self.1, end.2 as i64 - self.2 as i64)
    }
}
