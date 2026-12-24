use super::*;
use gpui::{KeyUpEvent, Keystroke, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use rui::native::{Root, init};
use std::sync::Arc;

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
