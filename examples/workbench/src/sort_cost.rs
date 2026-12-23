//! Time from a sort request to the new snapshot, excluding dropping the old view.
use crate::DataDesk::generate;
use rui_kit::{Row, Rows};
use std::{hint::black_box, time::Instant};

#[test]
#[ignore = "release-only local sorting measurement"]
fn sort_cost() {
    assert!(!black_box(cfg!(debug_assertions)), "use --release");
    let data = generate("10000");
    let original = Rows::new(data.clone());
    for column in 0..3 {
        let compare = |a: &Row, b: &Row| {
            if column == 0 {
                b.cells[0].cmp(&a.cells[0])
            } else {
                a.cells[column].cmp(&b.cells[column])
            }
        };
        for mode in ["generate", "clone", "shared"] {
            let mut times = Vec::new();
            for i in 0..=21 {
                let start = Instant::now();
                let snapshot = if mode == "shared" {
                    original.sorted_by(compare)
                } else {
                    let mut rows = if mode == "clone" {
                        data.clone()
                    } else {
                        generate("10000")
                    };
                    rows.sort_by(compare);
                    Rows::new(rows)
                };
                let elapsed = start.elapsed();
                black_box(snapshot);
                if i > 0 {
                    times.push(elapsed.as_secs_f64() * 1e3);
                }
            }
            times.sort_by(f64::total_cmp);
            println!(
                "{column} {mode}: median {:.4} ms, P95 {:.4} ms",
                times[10], times[19]
            );
        }
    }
}
