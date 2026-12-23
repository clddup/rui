mod bindings;
#[allow(dead_code)]
#[path = "../src/bridge.rs"]
mod bridge;
#[path = "../src/cart.rs"]
mod cart;
mod feed;
mod records;
mod app {
    include!(concat!(env!("OUT_DIR"), "/monitor.rs"));
}
use bindings::{Bindings, label};
use gpui::{AnyWindowHandle, App, Bounds, WindowBounds, WindowOptions, prelude::*, px, size};
use rui::native::{Root, gpui};
use std::{
    rc::{Rc, Weak},
    sync::OnceLock,
    time::{Duration, Instant},
};

fn cache_enabled() -> bool {
    static CACHED: OnceLock<bool> = OnceLock::new();
    *CACHED.get_or_init(|| !std::env::args().any(|a| a == "--uncached"))
}
struct Client {
    window: AnyWindowHandle,
    model: Weak<Bindings>,
}
impl Client {
    fn report(&self, i: usize, t: Duration, seq: u32, batches: u64, cx: &mut App) {
        let Some(model) = self.model.upgrade() else {
            return;
        };
        let visible = self
            .window
            .update(cx, |_, w, _| w.is_visible())
            .unwrap_or(false);
        let stats = &model.list.read(cx).stats;
        let label = |i: usize| model.labels[i].read(cx);
        println!(
            "sample,{:.3},{i},{visible},{seq},{batches},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
            t.as_secs_f64(),
            model.crossings.get(),
            model.updates.get(),
            model.errors.get(),
            stats.builds.get(),
            stats.ranges.get(),
            stats.end.get(),
            stats.largest.get(),
            stats.max_rows.get(),
            label(0).builds,
            label(1).builds,
            label(2).builds,
            label(3).builds,
            label(4).builds,
            label(0).value,
            label(1).value
        );
        if visible && model.updates.get() > 0 {
            assert_eq!(
                label(3).value,
                seq.to_string(),
                "visible subscription missed the current sequence"
            );
        }
    }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let verify = args
        .iter()
        .position(|a| a == "--verify")
        .map(|i| args[i + 1].parse::<u32>().unwrap());
    let count = if verify.is_some() || args.iter().any(|a| a == "--two") {
        2
    } else {
        1
    };
    let cover = verify.is_some() && args.iter().any(|a| a == "--cover");
    let hz = if verify.is_some() { 1000 } else { 2 };
    let start = Instant::now();
    gpui_platform::application().run(move |cx| {
        rui::native::init(cx);
        cx.set_quit_mode(gpui::QuitMode::Explicit);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            launch(cx, count, verify, hz, start, cover).await;
        })
        .detach();
    });
}
async fn launch(
    cx: &mut gpui::AsyncApp,
    count: usize,
    verify: Option<u32>,
    hz: u32,
    start: Instant,
    cover: bool,
) {
    let data = records::dataset();
    let mut clients = Vec::new();
    let mut store = None;
    for i in 0..count {
        // Controlled occlusion uses only the test windows. Closing the larger
        // window later must resume the first at the most recent snapshot.
        let inset = if cover && i == 1 { 64. } else { 0. };
        let mut bounds =
            cx.update(|cx| Bounds::centered(None, size(px(584. + inset), px(524. + inset)), cx));
        if count == 2 && !cover {
            bounds.origin.x += px(if i == 0 { -295. } else { 295. });
        }
        let script = bridge::monitor_script().expect("desktop TSX");
        store = Some(script.store());
        let model = cx.update(|cx| {
            let list = records::List::make(data.clone(), cx);
            Bindings::new(script, list, cx)
        });
        let weak = Rc::downgrade(&model);
        let window = cx
            .open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    show: true,
                    window_min_size: Some(size(px(564.), px(510.))),
                    ..Default::default()
                },
                move |window, cx| {
                    window.set_window_title(&format!("Rui · 系统监控 {}", i + 1));
                    model.observe(window);
                    let props = include!(concat!(env!("OUT_DIR"), "/init.rs"));
                    cx.new(|cx| Root::mount_with(app::render, props, window, cx))
                },
            )
            .await
            .expect("open monitor");
        clients.push(Client {
            window: window.into(),
            model: weak,
        });
    }
    let store = store.unwrap();
    println!(
        "opened,{},cache={},rows={},hz={},ms={:.3}",
        count,
        cache_enabled(),
        data.len(),
        hz,
        start.elapsed().as_secs_f64() * 1000.
    );
    cx.update(|cx| cx.activate(true));
    let feed = feed::start(hz);
    let clock = Instant::now();
    let mut batches = 0;
    let mut last = None;
    let mut jump = 0;
    let mut driver = None;
    let mut closed = false;
    let mut toggle = 0;
    while feed.ready.recv().await.is_ok() {
        cx.background_executor()
            .timer(Duration::from_millis(32))
            .await;
        let Some(snapshot) = feed.take() else {
            continue;
        };
        let now = clock.elapsed();
        batches += 1;
        let second = now.as_secs() as u32;
        let done = cx.update(|cx| {
            let mask = store.apply(&snapshot);
            for client in &clients {
                if let Some(model) = client.model.upgrade() {
                    model.refresh(mask, cx);
                }
            }
            let Some(limit) = verify else { return false };
            if now.as_millis() >= 800 && driver.is_none() {
                driver = clients
                    .iter()
                    .position(|client| client.model.upgrade().is_some_and(|m| m.visible()));
            }
            if let Some(index) = driver
                && let Some(model) = clients[index].model.upgrade()
            {
                if jump < 40 {
                    jump += 1;
                    model
                        .list
                        .update(cx, |list, cx| list.jump(jump * 2500 - 1, cx));
                }
                if second >= 3 + toggle && toggle < 2 {
                    model.callback(0).emit((), cx);
                    toggle += 1;
                }
            }
            if last != Some(second) {
                for (i, client) in clients.iter().enumerate() {
                    client.report(i, now, snapshot.sequence, batches, cx);
                }
                last = Some(second);
            }
            if second >= limit / 2 && !closed {
                let _ = clients[1].window.update(cx, |_, w, _| w.remove_window());
                closed = true;
            }
            if second >= limit {
                println!(
                    "complete,seconds={second},events={},batches={batches},second_released={}",
                    snapshot.sequence,
                    clients[1].model.upgrade().is_none()
                );
                cx.quit();
                return true;
            }
            false
        });
        if done {
            break;
        }
    }
}
