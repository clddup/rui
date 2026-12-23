//! CPU only: the GPUI test platform does not shape native text or submit GPU work.
use crate::ListBench;
use gpui::{
    Modifiers, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px, size,
};
use rui::{
    Callback,
    native::{Root, init},
};
use rui_kit::{Row, Rows};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

fn timed<T>(samples: &mut Vec<f64>, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let result = work();
    samples.push(start.elapsed().as_secs_f64() * 1e3);
    result
}

fn report(label: &str, mut samples: Vec<f64>) {
    samples.sort_by(f64::total_cmp);
    assert_eq!(samples.len(), 21);
    println!(
        "{label} median {:.4} ms, P95 {:.4} ms",
        samples[10], samples[19]
    );
}

fn data(n: usize) -> Vec<Row> {
    // Coprime to all three sizes. Sorting sees a deterministic permutation.
    (0..n)
        .map(|i| {
            let key = (i * 7919) % n;
            Row::new(format!("id-{key:06}"), [format!("记录 {key:06}")])
        })
        .collect()
}

fn exercise(n: usize, virtualized: bool, samples: usize) {
    let mut rows = data(n);
    rows.sort_by(|a, b| a.id.cmp(&b.id));
    let (items, snapshot) = if virtualized {
        (Rc::default(), Some(Rows::new(rows)))
    } else {
        (Rc::new(rows), None)
    };
    let selected = Rc::new(RefCell::new(String::new()));
    let clicks = selected.clone();
    let props = ListBench::Props {
        items,
        snapshot,
        select: Callback::new(move |id| *clicks.borrow_mut() = id),
    };
    let mut app = TestAppContext::single();
    app.update(init);
    let frames = Rc::new(Cell::new(0usize));
    let start = Instant::now();
    let window = app.open_window(size(px(400.), px(256.)), |w, cx| {
        Root::mount_with(
            |scope, (props, frames): (_, Rc<Cell<usize>>)| {
                frames.set(frames.get() + 1);
                ListBench::render(scope, props)
            },
            (props, frames.clone()),
            w,
            cx,
        )
    });
    let initial = start.elapsed();
    let initial_frames = frames.get();
    assert!(initial_frames > 0);
    let mut cx = VisualTestContext::from_window(*window, &app);
    cx.run_until_parked();
    let check = |cx: &mut VisualTestContext, index| {
        selected.borrow_mut().clear();
        cx.simulate_click(point(px(80.), px(16.)), Modifiers::none());
        cx.run_until_parked();
        assert_eq!(*selected.borrow(), format!("id-{index:06}"));
    };
    check(&mut cx, 0);
    let mut redraw = Vec::new();
    let mut scroll = Vec::new();
    for i in 0..=samples {
        let before = frames.get();
        timed(&mut redraw, || {
            cx.update(|w, cx| {
                w.refresh();
                w.draw(cx).clear(cx);
            })
        });
        assert_eq!(frames.get() - before, 1, "one root render per refresh");
        let before = frames.get();
        timed(&mut scroll, || {
            cx.simulate_event(ScrollEvent {
                position: point(px(80.), px(64.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(-32.))),
                ..Default::default()
            });
        });
        assert_eq!(frames.get() - before, 1, "one root render per scroll");
        if i == 0 {
            redraw.clear();
            scroll.clear();
        }
    }
    check(&mut cx, samples + 1);
    app.quit();
    if samples == 21 {
        println!(
            "{n} virtualized={virtualized} open + initial draw (one sample, {initial_frames} renders): {initial:?}"
        );
        report("refresh", redraw);
        report("scroll", scroll);
    }
}

#[test]
fn list_workloads_scroll_to_the_same_key() {
    for mode in [true, false] {
        exercise(100, mode, 1);
    }
}

#[test]
#[ignore = "release-only; run each scenario in a separate process"]
fn list_cost() {
    assert!(
        !std::hint::black_box(cfg!(debug_assertions)),
        "use --release"
    );
    let n = std::env::var("RUI_ROWS")
        .unwrap_or_else(|_| "100".into())
        .parse()
        .unwrap();
    assert!(matches!(n, 100 | 10_000 | 100_000));
    match std::env::var("RUI_LIST").as_deref().unwrap_or("virtual") {
        "virtual" => exercise(n, true, 21),
        "each" => exercise(n, false, 21),
        "data" => {
            let (mut generate, mut sort, mut snapshot) = (Vec::new(), Vec::new(), Vec::new());
            for i in 0..=21 {
                let mut rows = timed(&mut generate, || data(n));
                timed(&mut sort, || rows.sort_by(|a, b| a.id.cmp(&b.id)));
                std::hint::black_box(timed(&mut snapshot, || Rows::new(rows)));
                if i == 0 {
                    generate.clear();
                    sort.clear();
                    snapshot.clear();
                }
            }
            println!("{n} rows");
            report("generate", generate);
            report("sort", sort);
            report("Rows::new", snapshot);
        }
        _ => panic!("RUI_LIST must be data, virtual or each"),
    }
}
