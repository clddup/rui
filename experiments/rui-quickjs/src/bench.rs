use crate::proxy::{Machine, Mode};
use std::{hint::black_box, time::Instant};

// No window in this microbenchmark. Both inputs invalidate 3 slots.
// Render callbacks, startup and heap measurements are outside the timer.
fn run_one(mode: Mode, push: bool) -> f64 {
    let mut m = Machine::new(mode);
    let started = Instant::now();
    const N: usize = 12_000;
    for i in 0..N {
        let id = black_box(1 - (i & 1));
        let changed = if push {
            m.publish(|s| s.price = 25 + id as u32)
        } else {
            m.event(id)
        };
        black_box(changed);
        black_box(&m.values);
    }
    let ns = started.elapsed().as_nanos() as f64 / N as f64;
    assert_eq!(m.values, ["2", "25", "50", "¥50", "0"]);
    assert_eq!(m.reads[3], N + 1);
    ns
}
pub fn run() {
    let mut modes = [Mode::Rust, Mode::Schedule, Mode::Proxy];
    println!("trial,mode,event_ns,push_ns");
    for i in 0..15 {
        modes.rotate_left(1);
        for mode in modes {
            let event = run_one(mode, false);
            let push = run_one(mode, true);
            if i >= 3 {
                println!("{},{mode:?},{event:.2},{push:.2}", i - 3);
            }
        }
    }
}
