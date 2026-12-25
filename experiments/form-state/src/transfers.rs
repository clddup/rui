//! Count allocations matching the buffer length on the rendering thread only.
//! Odd lengths avoid the usual power-of-two layout and editor allocations.
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

struct Meter;
#[global_allocator]
static METER: Meter = Meter;

thread_local! {
    static SIZE: Cell<usize> = const { Cell::new(0) };
    static COUNT: Cell<usize> = const { Cell::new(0) };
    static PROPS: Cell<usize> = const { Cell::new(0) };
    static RESULT: Cell<Option<(usize,usize)>> = const { Cell::new(None) };
}

// SAFETY: all storage is managed by System with the original layout. The
// counters use const-initialized, non-allocating, destructor-free TLS.
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if SIZE.try_with(Cell::get) == Ok(layout.size()) {
            COUNT.with(|n| n.set(n.get().wrapping_add(1)));
        }
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        unsafe { System.realloc(ptr, layout, size) }
    }
}

pub fn begin(size: usize) {
    COUNT.set(0);
    SIZE.set(size);
}
pub fn received() {
    PROPS.set(COUNT.get());
}
pub fn finish() -> &'static str {
    SIZE.set(0);
    RESULT.set(Some((PROPS.get(), COUNT.get())));
    ""
}

fn measure(size: usize, legacy: bool) -> (usize, usize) {
    use crate::Transfer;
    use rui::native::{Root, init};
    RESULT.set(None);
    let mut app = gpui::TestAppContext::single();
    app.update(init);
    let props = Transfer::Props { size, legacy };
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(Transfer::render, props, w, cx));
    cx.run_until_parked();
    RESULT.take().unwrap()
}

#[test]
fn owned_text_removes_one_full_buffer_allocation() {
    for size in [127, 65537] {
        let old = measure(size, true);
        let new = measure(size, false);
        eprintln!("bytes={size} (props, through textarea) old={old:?} new={new:?}");
        assert_eq!((old.0, new.0), (1, 1));
        assert_eq!(old.1, new.1 + 1);
    }
}
