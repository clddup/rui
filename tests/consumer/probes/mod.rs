//! Shared by the correctness test and real-window driver. Capture callbacks
//! after compilation, without adding opaque controls to the input template.
use gpui::SharedString;
use rui::{__private::binding_probe, Callback, native::View};
use std::cell::RefCell;

pub mod automatic {
    include!(concat!(env!("OUT_DIR"), "/automatic.rs"));
}
pub mod plain {
    include!(concat!(env!("OUT_DIR"), "/plain.rs"));
}
#[cfg(test)]
pub mod values {
    include!(concat!(env!("OUT_DIR"), "/values.rs"));
}
#[cfg(test)]
pub mod values_plain {
    include!(concat!(env!("OUT_DIR"), "/values_plain.rs"));
}

#[derive(Default)]
struct Trace {
    callbacks: Vec<Callback>,
    plain: Vec<(usize, String)>,
    next: usize,
}
thread_local! {
    static TRACE: RefCell<Trace> = RefCell::default();
}
fn begin() {
    TRACE.with_borrow_mut(|t| {
        t.callbacks.clear();
        t.next = 0;
    })
}
fn capture(cb: Callback) -> Callback {
    TRACE.with_borrow_mut(|t| t.callbacks.push(cb.clone()));
    cb
}
pub fn action(index: usize) -> Callback {
    TRACE.with_borrow(|t| t.callbacks[index].clone())
}
fn inline(value: impl Into<SharedString>) -> View {
    let value = value.into();
    TRACE.with_borrow_mut(|t| {
        t.plain.push((t.next, value.to_string()));
        t.next += 1;
    });
    rui::__private::text(value)
}

#[derive(Default)]
pub struct Display {
    pub values: [Option<String>; 3],
}
impl Display {
    pub fn sample(&mut self, plain: bool) -> ([usize; 3], Vec<usize>) {
        let inline = TRACE.with_borrow_mut(|t| std::mem::take(&mut t.plain));
        let leaves = binding_probe::take();
        let updates = binding_probe::take_notifications();
        assert!(if plain {
            leaves.is_empty()
        } else {
            inline.is_empty()
        });
        let mut builds = [0; 3];
        for (site, value) in leaves.into_iter().chain(inline) {
            self.values[site] = Some(value);
            builds[site] += 1;
        }
        (builds, updates)
    }
    pub fn matches(&self, expected: [&str; 3]) -> bool {
        self.values.each_ref().map(|v| v.as_deref()) == expected.map(Some)
    }
}

// Each row is (phase, callback, events, final rendered values, notified leaf).
type Phase = (&'static str, usize, usize, [&'static str; 3], Option<usize>);
pub const INITIAL: [&str; 3] = ["0", "0", ""];
pub const PHASES: [Phase; 10] = [
    ("noise", 4, 20, INITIAL, None),
    ("equal_switch", 1, 1, INITIAL, None),
    ("inactive_left", 2, 8, INITIAL, None),
    ("active_right", 3, 4, ["0", "4", ""], Some(1)),
    ("tick", 0, 30, ["30", "4", ""], Some(0)),
    ("revert", 5, 10, ["30", "4", ""], None),
    ("switch_back", 1, 1, ["30", "8", ""], Some(1)),
    ("inactive_right", 3, 4, ["30", "8", ""], None),
    ("async", 6, 1, ["30", "8", "完成"], Some(2)),
    ("same_async", 6, 1, ["30", "8", "完成"], None),
];
