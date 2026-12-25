//! Window host and test instrumentation only. All UI is generated from .rui.
use gpui::{Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use rui::{__private::take_boundary_paints, Callback, native::Root};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

mod resources;
use resources::resources;
#[path = "../../../../examples/notes/src/storage.rs"]
mod storage;
include!(concat!(env!("OUT_DIR"), "/apps.rs"));

// The original Notes template counts work for its own cfg(test) assertions.
#[cfg(test)]
mod tests {
    use std::cell::Cell;
    thread_local! {
        pub(super) static BUILDS: Cell<usize> = const { Cell::new(0) };
        pub(super) static SEARCH_SCANS: Cell<usize> = const { Cell::new(0) };
    }
}

enum Action {
    Setup,
    Churn(usize),
    Edit(String),
    Change(usize),
}
thread_local! {
    static EVENT:RefCell<Option<Callback<Action>>>=const{RefCell::new(None)};
    static STATE:RefCell<String>=RefCell::default();
    static ROWS:Cell<usize>=const{Cell::new(0)};
    static BUILDS:Cell<usize>=const{Cell::new(0)};
}
fn record(cb: rui::Callback<Action>, value: String) {
    EVENT.set(Some(cb));
    STATE.set(value);
    BUILDS.update(|n| n + 1);
}
fn row() {
    ROWS.update(|n| n + 1);
}
fn send(cx: &mut gpui::AsyncApp, action: Action) {
    let cb = EVENT.with_borrow(|slot| slot.clone().expect("root mounted"));
    cx.update(|cx| cb.emit(action, cx));
}
fn state() -> String {
    STATE.with_borrow(Clone::clone)
}
fn main() {
    let mode = std::env::args().nth(1).expect("app_mode");
    let done = Rc::new(Cell::new(false));
    let result = done.clone();
    let tmp = tempfile::tempdir().unwrap();
    let file = storage::File::open(tmp.path().join("rui-test-document.json")).unwrap();
    gpui_platform::application().run(move |cx| run(cx, mode, result, file));
    assert!(done.get(), "window was closed early");
}

fn run(cx: &mut gpui::App, mode: String, result: Rc<Cell<bool>>, file: storage::File) {
    rui::native::init(cx);
    let bounds = Bounds::centered(None, size(px(980.), px(710.)), cx);
    let hidden = Rc::new(Cell::new(false));
    let flag = hidden.clone();
    let title = mode.clone();
    let pending = cx.open_window(
        WindowOptions {
            show: true,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |w, cx| {
            w.set_window_title(&format!("Rui · {title}"));
            w.observe_window_visibility(move |v, _, _| {
                if !v.is_visible() {
                    flag.set(true)
                }
            })
            .detach();
            cx.new(|cx| match title.as_str() {
                "starter_plain" => Root::mount(starter_plain::render, w, cx),
                "starter_split" => Root::mount(starter_split::render, w, cx),
                "workbench_plain" => Root::mount(workbench_plain::render, w, cx),
                "workbench_split" => Root::mount(workbench_split::render, w, cx),
                "notes_plain" => Root::mount_with(
                    notes_plain::render,
                    notes_plain::Props {
                        file,
                        guard: Default::default(),
                    },
                    w,
                    cx,
                ),
                "notes_split" => Root::mount_with(
                    notes_split::render,
                    notes_split::Props {
                        file,
                        guard: Default::default(),
                    },
                    w,
                    cx,
                ),
                _ => panic!("unknown mode"),
            })
        },
    );
    let drive = async move |cx: &mut gpui::AsyncApp| {
        let handle = pending.await.unwrap();
        cx.update(|cx| cx.activate(true));
        let exec = cx.background_executor().clone();
        let wait = |ms| exec.timer(Duration::from_millis(ms));
        let snapshot = |cx: &mut gpui::AsyncApp| {
            handle
                .update(cx, |_, w, _| {
                    w.frame_duration_snapshot().draw_duration_histogram
                })
                .expect("live window")
        };

        let visible = |cx: &mut gpui::AsyncApp| {
            handle
                .update(cx, |_, w, _| w.is_visible() && !w.is_a11y_active())
                .unwrap_or(false)
        };
        let app = mode.split_once('_').unwrap().0;
        let pause = std::env::var_os("RUI_PROBE_CAPTURE").is_some();
        wait(480).await;
        send(cx, Action::Setup);
        wait(500).await;
        assert!(visible(cx));
        assert!(ROWS.get() > 0);
        println!("setup {}", state());
        hidden.set(false);
        let _ = take_boundary_paints();
        ROWS.set(0);
        BUILDS.set(0);
        let start = snapshot(cx);
        let (before, cpu) = resources().unwrap_or((-1., 0.));
        let clock = Instant::now();
        for i in 0..80 {
            let text = format!("输入 {i}");
            send(cx, Action::Edit(text.clone()));
            wait(24).await;
            for _ in 0..30 {
                if STATE.with_borrow(|s| s.split('|').next() == Some(&text)) {
                    break;
                }
                wait(8).await;
            }
            assert_eq!(state().split('|').next().unwrap(), text);
        }
        wait(140).await;
        let elapsed = clock.elapsed().as_millis();
        let (private, cpu_after) = resources().unwrap_or((-1., -1.));
        let mut hist = snapshot(cx);
        hist.subtract(&start).unwrap();
        let [replay, rebuild, bypass] = take_boundary_paints();
        let (builds, visits) = (BUILDS.take(), ROWS.take());
        assert!(builds >= 80 && hist.len() >= 80);
        assert!(visible(cx) && !hidden.get());
        println!("edited {}", state());
        if pause {
            wait(600).await;
        }
        for i in 0..if app == "notes" { 12 } else { 8 } {
            send(cx, Action::Change(i));
            wait(if pause { 320 } else { 140 }).await;
            println!("step {i} {} visits={}", state(), ROWS.take());
            if pause {
                wait(180).await;
            }
        }
        assert!(visible(cx) && !hidden.get());
        wait(240).await;
        let baseline = snapshot(cx);
        ROWS.set(0);
        for i in 0..40 {
            let before = BUILDS.get();
            send(cx, Action::Churn(i));
            wait(26).await;
            for _ in 0..30 {
                if BUILDS.get() != before {
                    break;
                }
                wait(8).await;
            }
            assert!(BUILDS.get() > before);
        }
        wait(220).await;
        let mut changed = snapshot(cx);
        changed.subtract(&baseline).unwrap();
        assert!(visible(cx) && !hidden.get());
        assert!(changed.len() >= 40, "missed a churn draw");
        assert!(ROWS.get() >= 40 * if app == "workbench" { 1 } else { 96 });
        println!("changed {}", state());
        println!(
            "summary churn_p95_us={} churn_draws={} churn_visits={} mode={mode} builds={builds} visits={visits} replay={replay} rebuild={rebuild} bypass={bypass} draws={} p50_us={} p95_us={} cpu_ms={:.2} wall_ms={elapsed} before_mib={before:.2} private_mib={private:.2}",
            changed.value_at_quantile(0.95) / 1000,
            changed.len(),
            ROWS.get(),
            hist.len(),
            hist.value_at_quantile(0.50) / 1000,
            hist.value_at_quantile(0.95) / 1000,
            cpu_after - cpu
        );
        result.set(true);
        cx.update(|cx| cx.quit());
    };
    cx.spawn(drive).detach();
}
