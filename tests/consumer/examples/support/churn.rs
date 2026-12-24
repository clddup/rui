//! Repeatedly drop both the host window and its data. Use separate processes
//! for the combinations so allocator high-water marks don't cross arms.
use super::{empty, metrics, props, render};
use gpui::{AppContext, HeadlessAppContext, IntoElement, ParentElement, div, px, size};
use objc2::rc::autoreleasepool;
use rui::native::Root;
use std::{rc::Rc, sync::Arc};

fn measure(cycle: usize, stage: &str) {
    let mut stats = std::mem::MaybeUninit::<libc::malloc_statistics_t>::zeroed();
    // SAFETY: Darwin sums all malloc zones when zone is null, writing into
    // the caller-provided malloc_statistics_t. This includes non-Rust users.
    let stats = unsafe {
        libc::malloc_zone_statistics(std::ptr::null_mut(), stats.as_mut_ptr());
        stats.assume_init()
    };
    println!(
        "cycle={cycle} stage={stage} live_bytes={} blocks={} allocated_bytes={} footprint_mb={:.4}",
        stats.size_in_use,
        stats.blocks_in_use,
        stats.size_allocated,
        metrics::footprint().unwrap()
    );
}

fn label(_: &mut rui::native::Scope, p: super::Props) -> rui::native::View {
    let n = p.source.select(|v| *v);
    p.last.set(n);
    div().child(format!("Latest: {n}")).into_any_element()
}

pub(super) fn run() {
    let args = std::env::args().skip(2).collect::<Vec<_>>();
    assert!(
        (2..=3).contains(&args.len()) && matches!(args[0].as_str(), "text" | "metal"),
        "expected --offscreen <text|metal> <empty|label|rows> [cycles]"
    );
    let metal = args[0] == "metal";
    let rows = args[1] == "rows";
    let view = match args[1].as_str() {
        "rows" => render,
        "label" => label,
        "empty" => empty,
        _ => panic!("expected empty, label or rows"),
    };
    let cycles = args.get(2).map_or(30, |v| v.parse::<usize>().unwrap());
    assert!(cycles > 0);
    let platform = gpui_platform::current_platform(true);
    let mut app =
        HeadlessAppContext::with_platform(platform.text_system(), Arc::new(()), move || {
            if metal {
                gpui_platform::current_headless_renderer()
            } else {
                Ok(None)
            }
        });
    app.update(rui::native::init);
    let meter = metal.then(super::metal_meter).flatten();
    for cycle in 1..=cycles {
        if let Some(sample) = &meter {
            sample(cycle, "before");
        }
        let owner = autoreleasepool(|_| {
            let p = props(rows);
            let owner = Rc::downgrade(&p.last);
            let source = p.source.clone();
            let h = app
                .open_window(size(px(400.), px(320.)), |w, cx| {
                    cx.new(|cx| Root::mount_with(view, p, w, cx))
                })
                .unwrap()
                .into();
            app.simulate_window_scale_factor_change(h, 1.);
            app.run_until_parked();
            source.set(cycle);
            app.run_until_parked();
            app.update_window(h, |_, w, cx| w.draw(cx).clear(cx))
                .unwrap();
            assert_eq!(owner.upgrade().unwrap().get(), cycle);
            if metal {
                let image = app.capture_screenshot(h).unwrap();
                assert_eq!(image.dimensions(), (400, 320));
                if rows {
                    let bg = image.get_pixel(300, 12);
                    assert!(
                        image
                            .enumerate_pixels()
                            .any(|(x, y, p)| x < 180 && y < 32 && p != bg)
                    );
                }
            }
            measure(cycle, "open");
            if let Some(sample) = &meter {
                sample(cycle, "open");
            }
            app.update_window(h, |_, w, _| w.remove_window()).unwrap();
            app.run_until_parked();
            owner
        });
        assert!(owner.upgrade().is_none());
        assert!(app.update(|cx| cx.windows().is_empty()));
        measure(cycle, "closed");
        if let Some(sample) = &meter {
            sample(cycle, "closed");
        }
    }
    println!(
        "offscreen_passed=true metal={metal} case={} cycles={cycles}",
        args[1]
    );
}
