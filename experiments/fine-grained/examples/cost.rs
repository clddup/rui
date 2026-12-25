//! Isolate commit costs from GPUI, event construction, allocation and text layout.
use std::{cell::Cell, hint::black_box, mem::size_of, time::Instant};

#[derive(Clone, Copy)]
struct Op {
    i: usize,
    value: i32,
}

// A deliberately cheap signal with one known consumer per field. There is
// no heap-allocated graph, subscriber discovery or cross-thread scheduling.
#[derive(Default)]
struct Signal {
    value: Cell<i32>,
    consumer: u8,
}
impl Signal {
    fn set(&self, n: i32) -> u128 {
        if self.value.replace(n) == n {
            0
        } else {
            1u128 << self.consumer
        }
    }
}

fn scan<const N: usize>(state: &[i32; N], saved: &mut [i32; N]) -> u128 {
    let mut dirty = 0;
    for i in 0..N {
        if saved[i] != state[i] {
            saved[i] = state[i];
            dirty |= 1u128 << i;
        }
    }
    dirty
}

fn trace<const N: usize>() -> Vec<Op> {
    let mut v = [0i32; N];
    let mut rnd = 19u32;
    (0..100_000)
        .map(|step| {
            rnd = rnd.wrapping_mul(1664525).wrapping_add(1013904223);
            let i = (rnd as usize) % N;
            if step % 4 != 0 {
                v[i] += 1
            }
            Op { i, value: v[i] }
        })
        .collect()
}

fn measure(mut f: impl FnMut(Op) -> u128, ops: &[Op]) -> f64 {
    let mut changes = 0;
    let start = Instant::now();
    for &op in black_box(ops) {
        changes += black_box(f(op)).count_ones();
    }
    let ns = start.elapsed().as_nanos();
    assert_eq!(changes, 75_000);
    ns as f64 / ops.len() as f64
}

fn run<const N: usize>(case: usize, ops: &[Op]) -> f64 {
    let mut state = [0; N];
    let mut saved = [0; N];
    match case {
        // The opacity barrier represents a method that may touch any field.
        0 => measure(
            |op| {
                state[op.i] = op.value;
                scan(black_box(&state), &mut saved)
            },
            ops,
        ),
        // Method has a single candidate; retain a snapshot for every active field.
        1 => measure(
            |op| {
                state[op.i] = op.value;
                let n = black_box(&state)[op.i];
                if saved[op.i] != n {
                    saved[op.i] = n;
                    1u128 << op.i
                } else {
                    0
                }
            },
            ops,
        ),
        // Capture just the selected scalar on entry; no long-lived snapshot.
        2 => measure(
            |op| {
                let old = state[op.i];
                state[op.i] = op.value;
                if old != black_box(&state)[op.i] {
                    1u128 << op.i
                } else {
                    0
                }
            },
            ops,
        ),
        3 => {
            let signals: [Signal; N] = std::array::from_fn(|i| Signal {
                consumer: i as u8,
                ..Default::default()
            });
            measure(|op| black_box(&signals)[op.i].set(op.value), ops)
        }
        _ => unreachable!(),
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}
fn scalar<const N: usize>() {
    let ops = trace::<N>();
    let mut samples = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for round in 0..24 {
        for j in 0..4 {
            let case = (j + round) % 4;
            let elapsed = run::<N>(case, &ops);
            if round >= 4 {
                samples[case].push(elapsed);
            }
        }
    }
    for (name, mut costs) in ["scan", "mask", "local", "signal"].into_iter().zip(samples) {
        let bytes = match name {
            "signal" => size_of::<[Signal; N]>(),
            "local" => size_of::<[i32; N]>(),
            _ => size_of::<[i32; N]>() * 2,
        };
        let mid = median(&mut costs);
        println!(
            "{N},{name},{bytes},{mid:.2},{:.2},{:.2}",
            costs[2], costs[17]
        );
    }
}

// Copy traffic only. Model a UI that publishes one immutable full value each
// frame. A second full copy models a separate field snapshot on every commit.
fn stream(chunk: &str, batch: usize, snapshot: bool) -> (usize, f64) {
    let mut state = String::with_capacity(1024 * chunk.len());
    let mut copies = 0;
    let mut frame = String::new();
    let mut saved = String::new();
    let start = Instant::now();
    for n in 1..=1024 {
        state.push_str(black_box(chunk));
        if snapshot {
            saved = black_box(state.clone());
            copies += saved.len();
            black_box(&saved);
        }
        if n % batch == 0 {
            frame = black_box(state.clone());
            copies += frame.len();
            black_box(&frame);
        }
    }
    let ms = start.elapsed().as_secs_f64() * 1000.;
    assert_eq!(state, frame);
    if snapshot {
        assert_eq!(state, saved);
    }
    (copies, ms)
}

fn main() {
    println!("fields,mode,persistent_field_bytes,ns_median,ns_3rd,ns_18th");
    scalar::<1>();
    scalar::<20>();
    scalar::<100>();
    println!("chunk_bytes,batch,snapshot,total_copy_bytes,ms_median");
    for chunk in [64, 1024] {
        let s = "a".repeat(chunk);
        for (batch, snapshot) in [(1, true), (1, false), (16, false)] {
            let (copies, _) = stream(&s, batch, snapshot);
            let mut samples = [0.; 7];
            for t in &mut samples {
                *t = stream(&s, batch, snapshot).1;
            }
            println!(
                "{chunk},{batch},{snapshot},{copies},{:.3}",
                median(&mut samples)
            );
        }
    }
}
