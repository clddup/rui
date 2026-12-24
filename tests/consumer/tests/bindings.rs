#![cfg(feature = "binding-probe")]

#[path = "../probes/mod.rs"]
mod probe;

use gpui::{TestAppContext, VisualTestContext, px, size};
use probe::{Display, INITIAL, PHASES, values, values_plain};
use rui::native::Root;

#[test]
fn value_reuse_keeps_inline_renders_and_refreshes_callback_captures() {
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let bounds = size(px(300.), px(380.));
    let _anchor = app.open_window(bounds, |_, _| gpui::Empty);
    for plain in [true, false, false] {
        rui::__private::binding_probe::start();
        let window = app.open_window(bounds, |w, cx| {
            if plain {
                Root::mount(values_plain::render, w, cx)
            } else {
                Root::mount(values::render, w, cx)
            }
        });
        let mut cx = VisualTestContext::from_window(*window, &app);
        app.run_until_parked();
        let mut display = Display::default();
        display.sample(true);
        assert!(display.matches(INITIAL));
        let long = "已选中的文件已完成同步";
        for (index, expected) in [
            (0, ["1", "0", long]),
            (0, ["2", "0", long]),
            (1, ["2", "2", "完成"]),
        ] {
            let cb = probe::action(index);
            app.update(|cx| cb.emit((), cx));
            app.run_until_parked();
            let (builds, notified) = display.sample(true);
            assert!(builds.iter().all(|n| *n > 0) && notified.is_empty());
            assert!(display.matches(expected), "{:?}", display.values);
        }
        let stale = probe::action(0);
        cx.update(|w, _| w.remove_window());
        app.run_until_parked();
        app.update(|cx| stale.emit((), cx));
        app.run_until_parked();
        assert_eq!(display.sample(true), ([0; 3], vec![]));
        rui::__private::binding_probe::stop();
    }
    app.quit();
}

#[test]
fn generated_and_plain_display_the_same_values_and_release_their_callbacks() {
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let bounds = size(px(300.), px(380.));
    let _anchor = app.open_window(bounds, |_, _| gpui::Empty);
    for plain in [true, false] {
        rui::__private::binding_probe::start();
        let window = app.open_window(bounds, |w, cx| {
            if plain {
                Root::mount(probe::plain::render, w, cx)
            } else {
                Root::mount(probe::automatic::render, w, cx)
            }
        });
        let weak = window.root(&mut app).unwrap().downgrade();
        let mut cx = VisualTestContext::from_window(*window, &app);
        app.run_until_parked();
        let mut display = Display::default();
        display.sample(plain);
        assert!(display.matches(INITIAL));
        let stale = probe::action(0);
        for (phase, index, n, expected, leaf) in PHASES {
            for _ in 0..n {
                let cb = probe::action(index);
                app.update(|cx| cb.emit((), cx));
                app.run_until_parked();
                let (_, notified) = display.sample(plain);
                let target = if plain { None } else { leaf };
                assert_eq!(notified, target.as_slice(), "plain={plain} phase={phase}");
            }
            assert!(display.matches(expected), "{phase}: {:?}", display.values);
        }
        cx.update(|w, _| w.remove_window());
        app.run_until_parked();
        assert!(weak.upgrade().is_none());
        app.update(|cx| stale.emit((), cx));
        app.run_until_parked();
        assert_eq!(display.sample(plain), ([0; 3], vec![]));
        rui::__private::binding_probe::stop();
    }
    app.quit();
}
