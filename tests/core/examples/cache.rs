//! Separate runs: normal builds measure heap; binding-probe counts GPUI paints.
#[cfg(not(feature = "binding-probe"))]
#[path = "../../support/heap.rs"]
mod heap;

use gpui::{TestAppContext, px, size};
use rui::native::Root;
use rui_core_probe::cache::{self, Input};
use std::rc::Rc;

fn main() {
    let mut args = std::env::args().skip(1);
    let count = args.next().unwrap().parse().unwrap();
    let depth = match args.next().as_deref() {
        Some("0") => 0,
        Some("1") => 1,
        Some("3") => 3,
        _ => {
            eprintln!("cache: DEPTH must be 0, 1, or 3");
            std::process::exit(2);
        }
    };
    let mode = args.next().unwrap();
    assert!((1..=64).contains(&count));
    let input = Rc::new(Input {
        count,
        depth,
        ..Default::default()
    });
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    #[cfg(not(feature = "binding-probe"))]
    let before = heap::Mark::live();
    let (root, cx) =
        app.add_window_view(|w, cx| Root::mount_with(cache::render, input.clone(), w, cx));
    cx.simulate_resize(size(px(400.), px(1400.)));
    cx.run_until_parked();
    #[cfg(not(feature = "binding-probe"))]
    let mut samples = Vec::with_capacity(100);
    #[cfg(not(feature = "binding-probe"))]
    let mut warm = 0;
    #[cfg(feature = "binding-probe")]
    let mut totals = [0; 3];
    for i in 0..110 {
        let expected = match mode.as_str() {
            "stable" => 0,
            "value" => {
                input.value.update(|n| n + 1);
                1
            }
            "height" => {
                input.tall.update(|v| !v);
                count
            }
            "theme" if depth != 0 => {
                input.theme.update(|v| v + 1);
                count
            }
            _ => panic!("use COUNT DEPTH stable|value|height|theme"),
        };
        let roots = input.roots.get();
        cache::take_builds();
        #[cfg(feature = "binding-probe")]
        rui::__private::take_boundary_paints();
        #[cfg(not(feature = "binding-probe"))]
        let mark = heap::Mark::now();
        #[cfg(not(feature = "binding-probe"))]
        if i == 10 {
            warm = heap::Mark::live();
        }
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        if i >= 10 {
            #[cfg(not(feature = "binding-probe"))]
            samples.push(mark.delta());
            #[cfg(feature = "binding-probe")]
            for (total, hits) in totals
                .iter_mut()
                .zip(rui::__private::take_boundary_paints())
            {
                *total += hits;
            }
            assert_eq!(input.roots.get(), roots + 1);
            let built = cache::take_builds();
            assert_eq!(built.count, expected);
            if expected != 0 {
                assert_eq!(built.theme, input.theme.get());
                assert_eq!(built.height, if input.tall.get() { 21 } else { 20 });
                assert_eq!(built.value, input.value.get());
            }
        }
    }
    #[cfg(not(feature = "binding-probe"))]
    {
        samples.sort_unstable_by_key(|s| s.0);
        let calls = samples[49].0;
        samples.sort_unstable_by_key(|s| s.1);
        println!(
            "n={count} depth={depth} mode={mode} calls={calls} bytes={} warm={} drift={}",
            samples[49].1,
            warm as i64 - before as i64,
            heap::Mark::live() as i64 - warm as i64
        );
    }
    #[cfg(feature = "binding-probe")]
    {
        let misses = match mode.as_str() {
            "stable" => 0,
            "value" => 100,
            _ => count * 100,
        };
        assert_eq!(totals, [count * 100 - misses, 0, misses]);
        println!("n={count} depth={depth} mode={mode} paints={totals:?}");
    }
    app.quit();
}
