mod phases;
use super::*;
use gpui::{KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use rui::native::{Root, init};
use std::sync::Arc;

thread_local! {
    pub(crate) static BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static GRIDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static TABLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static FORMATS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(crate) static LAST_TICK: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[test]
fn filtered_grid_repaints_after_theme_changes_without_losing_editor_focus() {
    use rui_kit::Theme;
    use std::{cell::Cell, rc::Rc};
    let mut app = TestAppContext::single();
    app.update(init);
    let (tx, _rx) = std::sync::mpsc::channel();
    let props = Monitor::Props {
        feed: Arc::new(feed::Feed {
            latest: rui::Store::new(Arc::new(feed::Sample::default().next(Ok(feed::demo(0))))),
            _stop: tx,
        }),
        system: false,
    };
    let palette = Rc::new(Cell::new(Theme::light()));
    let (root, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, (props, palette): (_, Rc<Cell<Theme>>)| {
                rui::provide_eq(palette.get(), || Monitor::render(scope, props))
            },
            (props, palette.clone()),
            w,
            cx,
        )
    });
    cx.simulate_resize(size(px(640.), px(540.)));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    cx.simulate_click(point(px(500.), px(26.)), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_input("0001");
    cx.run_until_parked();
    let field = cx.update(|w, cx| w.focused(cx).expect("filter focus"));
    for theme in [Theme::light(), Theme::dark(), Theme::light()] {
        palette.set(theme);
        for _ in 0..3 {
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
        }
        cx.update(|w, _| {
            assert!(field.is_focused(w));
            assert!(
                w.painted_quads()
                    .iter()
                    .any(|quad| quad.background == gpui::rgb(theme.subtle).into()
                        && quad.bounds.size.width.0 > 500.),
                "expected current table header color"
            );
        });
    }
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    cx.update(|w, _| {
        assert!(
            w.debug_a11y_tree_json()
                .unwrap()
                .contains("模拟进程  ·  1 / 1000")
        )
    });
    // Keep the same native editor as the window moves between displays.
    for scale in [1.25, 1.5, 2., 1.] {
        cx.simulate_scale_factor_change(scale);
        cx.run_until_parked();
        cx.update(|w, _| {
            assert!(field.is_focused(w));
            assert!(w.debug_a11y_tree_json().unwrap().contains("清空搜索"));
        });
    }
    cx.simulate_click(point(px(613.), px(26.)), Modifiers::none());
    cx.run_until_parked();
    cx.update(|w, _| {
        assert!(field.is_focused(w));
        let tree = w.debug_a11y_tree_json().unwrap();
        assert!(tree.contains("模拟进程  ·  1000 / 1000"));
        assert!(!tree.contains("清空搜索"));
    });
    cx.simulate_input("0001");
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    cx.update(|w, _| {
        assert!(field.is_focused(w));
        assert!(
            w.debug_a11y_tree_json()
                .unwrap()
                .contains("模拟进程  ·  1000 / 1000")
        );
    });
}

#[test]
fn stable_samples_redraw_status_without_rebuilding_the_grid() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (tx, _rx) = std::sync::mpsc::channel();
    let latest = rui::Store::new(Arc::new(feed::Sample::default().next(Ok(feed::demo(0)))));
    let props = Monitor::Props {
        feed: Arc::new(feed::Feed {
            latest: latest.clone(),
            _stop: tx,
        }),
        system: false,
    };
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(Monitor::render, props, w, cx));
    cx.simulate_resize(size(px(640.), px(540.)));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    let publish = |cx: &mut VisualTestContext, result| {
        let next = latest.snapshot().next(result);
        let tick = next.tick;
        latest.set(Arc::new(next));
        cx.run_until_parked();
        assert_eq!(LAST_TICK.get(), tick);
    };
    publish(cx, Ok(feed::demo(0)));
    assert!(GRIDS.take() > 0);
    TABLES.set(0);
    for _ in 0..10 {
        publish(cx, Ok(feed::demo(0)));
        publish(cx, feed::parse("invalid"));
    }
    assert_eq!(GRIDS.take(), 0);
    cx.simulate_click(point(px(100.), px(102.)), Modifiers::none());
    cx.run_until_parked();
    assert!(GRIDS.take() > 0, "click after replay");
    assert_eq!(TABLES.take(), 0, "selection must not sort the data");
    publish(cx, Ok(feed::demo(1)));
    assert!(GRIDS.take() > 0, "new snapshot");
    assert_eq!(TABLES.take(), 1, "only one table per changed snapshot");
    cx.simulate_click(point(px(500.), px(26.)), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_input("Worker 0001");
    cx.run_until_parked();
    // Allow a second paint to populate the cache for the new filter.
    publish(cx, Ok(feed::demo(1)));
    GRIDS.set(0);
    for _ in 0..5 {
        publish(cx, Ok(feed::demo(1)));
    }
    assert_eq!(GRIDS.take(), 0, "same filtered IDs");
    TABLES.set(0);
    FORMATS.set(0);
    cx.simulate_click(point(px(230.), px(70.)), Modifiers::none());
    cx.run_until_parked();
    assert!(GRIDS.take() > 0, "sort after replay");
    assert_eq!(TABLES.take(), 1, "one sort request must build one table");
    assert_eq!(FORMATS.take(), 0, "sort must reuse formatted rows");
    publish(cx, Ok(feed::demo(1)));
    publish(cx, Ok(feed::demo(1)));
    // The footer moved up by eight rows. Test its hit target before AX
    // activation, since AX disables replay.
    cx.simulate_click(point(px(80.), px(206.)), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    GRIDS.set(0);
    publish(cx, Ok(feed::demo(1)));
    assert!(GRIDS.take() > 0, "AX needs fresh nodes");
    cx.update(|w, _| {
        let tree = w.debug_a11y_tree_json().unwrap();
        assert!(tree.contains("PID ↓"));
        assert!(tree.contains("未读取系统进程"));
        assert!(tree.contains("模拟进程  ·  1 / 1000"));
        assert!(tree.contains("PID 1　Worker 0001　CPU 4.8%"));
    });
    cx.simulate_click(point(px(500.), px(26.)), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-a"
    } else {
        "ctrl-a"
    });
    cx.simulate_keystrokes("backspace");
    cx.run_until_parked();
    cx.simulate_click(point(px(80.), px(462.)), Modifiers::none());
    cx.run_until_parked();
    cx.update(|w, _| {
        let tree = w.debug_a11y_tree_json().unwrap();
        assert!(tree.contains("模拟进程  ·  1000 / 1000"));
        assert!(!tree.contains("未读取系统进程"));
        assert!(tree.contains("PID ↓") && tree.contains("PID 1　Worker 0001　CPU 4.8%"));
    });
}

#[test]
fn updates_preserve_selection_filter_and_section_state() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (tx, _rx) = std::sync::mpsc::channel();
    let sample = Arc::new(feed::Sample::default().next(Ok(feed::demo(0))));
    let latest = rui::Store::new(sample.clone());
    let props = Monitor::Props {
        feed: Arc::new(feed::Feed {
            latest: latest.clone(),
            _stop: tx,
        }),
        system: false,
    };
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(Monitor::render, props, w, cx));
    cx.simulate_resize(size(px(800.), px(560.)));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    let tree = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, _| w.debug_a11y_tree_json().unwrap())
    };
    let initial = tree(cx);
    assert!(initial.contains("进程列表") && initial.contains("采样方式"));
    assert!(!initial.contains("未读取系统进程"));
    cx.simulate_click(point(px(100.), px(102.)), Modifiers::none());
    assert!(tree(cx).contains("PID 1　Worker 0001"));
    // Back-to-back snapshots may be coalesced. Only the last needs to be rendered.
    let publisher = latest.clone();
    std::thread::spawn(move || {
        for tick in 2..=1001 {
            publisher.set(Arc::new(feed::Sample {
                tick,
                data: sample.data.clone(),
                error: None,
            }));
        }
    })
    .join()
    .unwrap();
    let last = tree(cx);
    assert!(last.contains("采样 #1001") && last.contains("PID 1　Worker 0001"));
    let refreshed = latest.snapshot().next(Ok(feed::demo(1)));
    latest.set(Arc::new(refreshed));
    assert!(tree(cx).contains("PID 1　Worker 0001　CPU 4.8%"));
    cx.simulate_click(point(px(624.), px(26.)), Modifiers::none());
    cx.run_until_parked();
    cx.simulate_input("Worker 0001");
    assert!(tree(cx).contains("模拟进程  ·  1 / 1000"));
    let changed = latest.snapshot().next(feed::parse("2 2 99 Preview"));
    latest.set(Arc::new(changed));
    let filtered = tree(cx);
    assert!(filtered.contains("模拟进程  ·  0 / 1") && filtered.contains("未选择可见进程"));
    // Backward traversal from the first control wraps to the last header.
    for key in ["shift-tab", "enter"] {
        cx.simulate_keystrokes(key);
        cx.simulate_event(KeyUpEvent {
            keystroke: Keystroke::parse(key).unwrap(),
        });
        cx.run_until_parked();
    }
    assert!(tree(cx).contains("未读取系统进程"));
    latest.set(Arc::new(latest.snapshot().next(feed::parse("invalid"))));
    let error = tree(cx);
    assert!(error.contains("采样失败") && error.contains("未读取系统进程"));
}

#[test]
#[ignore = "Release profiling: isolated test window, no system process sampling"]
fn measure_monitor_interactions() {
    use gpui::{MouseButton, MouseDownEvent, MouseUpEvent};
    let mut app = TestAppContext::single();
    app.update(init);
    let (tx, _rx) = std::sync::mpsc::channel();
    let latest = rui::Store::new(Arc::new(feed::Sample::default().next(Ok(feed::demo(0)))));
    let props = Monitor::Props {
        feed: Arc::new(feed::Feed {
            latest: latest.clone(),
            _stop: tx,
        }),
        system: false,
    };
    let instrument = std::env::var_os("RUI_MONITOR_PHASES").is_some();
    let render = if instrument {
        phases::render
    } else {
        Monitor::render
    };
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(render, props, w, cx));
    cx.simulate_resize(size(px(640.), px(540.)));
    cx.update(|w, _| w.activate_window());
    cx.run_until_parked();
    for phase in ["stable", "new-snapshot", "sort", "filter", "scroll"] {
        if phase == "filter" {
            cx.simulate_click(point(px(500.), px(26.)), Modifiers::none());
            cx.run_until_parked();
        }
        let n = if phase == "scroll" { 300 } else { 100 };
        let mut times = Vec::with_capacity(n);
        let counts = || [BUILDS.get(), GRIDS.get(), TABLES.get()];
        let mut down = [0; 3];
        let mut press_times = Vec::with_capacity(100);
        let mut release_times = Vec::with_capacity(100);
        for i in 0..n + 10 {
            if i == 10 {
                phases::clear();
                GRIDS.set(0);
                BUILDS.set(0);
                TABLES.set(0);
                FORMATS.set(0);
            }
            let now = std::time::Instant::now();
            match phase {
                "scroll" => cx.simulate_event(gpui::ScrollEvent {
                    position: point(px(230.), px(104.)),
                    delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-32.))),
                    ..Default::default()
                }),
                "sort" => {
                    // Same events as simulate_click, sampled between dispatches.
                    let position = point(px(230.), px(70.));
                    let before = counts();
                    cx.simulate_event(MouseDownEvent {
                        position,
                        button: MouseButton::Left,
                        modifiers: Modifiers::none(),
                        click_count: 1,
                        first_mouse: false,
                    });
                    if i >= 10 {
                        press_times.push(now.elapsed());
                        for (j, value) in counts().into_iter().enumerate() {
                            down[j] += value - before[j];
                        }
                    }
                    cx.simulate_event(MouseUpEvent {
                        position,
                        button: MouseButton::Left,
                        modifiers: Modifiers::none(),
                        click_count: 1,
                    });
                }
                "filter" if i % 2 == 0 => cx.simulate_input("1"),
                "filter" => cx.simulate_keystrokes("backspace"),
                _ => {
                    let data = feed::demo(if phase == "stable" { 0 } else { i as u64 + 1 });
                    latest.set(Arc::new(latest.snapshot().next(Ok(data))));
                }
            }
            cx.run_until_parked();
            if i >= 10 {
                let elapsed = now.elapsed();
                if let Some(press) = press_times.last() {
                    release_times.push(elapsed - *press);
                }
                times.push(elapsed.as_micros());
            }
        }
        if instrument {
            phases::report(phase);
        }
        times.sort_unstable();
        println!(
            "monitor {phase} n={n} p50_us={} p95_us={} p99_us={} builds={} grids={} tables={} formats={}",
            times[n / 2 - 1],
            times[n * 95 / 100 - 1],
            times[n * 99 / 100 - 1],
            BUILDS.get(),
            GRIDS.get(),
            TABLES.get(),
            FORMATS.get()
        );
        if phase == "sort" {
            for (name, mut samples) in [("press", press_times), ("release", release_times)] {
                samples.sort_unstable();
                println!(
                    "monitor {name} n=100 p50_us={} p95_us={}",
                    samples[49].as_micros(),
                    samples[94].as_micros()
                );
            }
            println!(
                "monitor sort mouse-down builds={} grids={} tables={}",
                down[0], down[1], down[2]
            );
            assert_eq!(down[2], 0);
            assert_eq!(TABLES.get(), 100);
        }
        assert_eq!(
            FORMATS.get(),
            if matches!(phase, "stable" | "sort" | "scroll") {
                0
            } else {
                100
            },
            "{phase}"
        );
        assert_eq!(LAST_TICK.get(), latest.snapshot().tick);
        if phase == "stable" {
            assert_eq!(GRIDS.get(), 0);
            assert_eq!(TABLES.get(), 0);
        } else if phase == "scroll" {
            assert_eq!(TABLES.get(), 0);
            assert_eq!(GRIDS.get(), n);
            // An even number of sort toggles restored ascending PID order.
            // Hit-test before enabling AX, which bypasses retained replay.
            cx.simulate_click(point(px(230.), px(104.)), Modifiers::none());
            cx.run_until_parked();
            cx.simulate_accessibility_activation();
            cx.run_until_parked();
            cx.update(|w, _| {
                assert!(
                    w.debug_a11y_tree_json()
                        .unwrap()
                        .contains(&format!("PID {}　", n + 11))
                )
            });
        } else {
            assert!(GRIDS.get() >= 100, "{phase}");
        }
    }
}
