//! Integration fixture: two instances and a slotted parent action.
rui::components!();

thread_local! {
    static STEPS: std::cell::RefCell<Vec<(String, i32)>> = const { std::cell::RefCell::new(Vec::new()) };
    static EDITS: std::cell::RefCell<Vec<(usize, String)>> = const { std::cell::RefCell::new(Vec::new()) };
}
#[cfg(test)]
mod interaction;
#[cfg(test)]
mod kit;
#[cfg(test)]
mod lifecycle;
#[cfg(test)]
mod list_cost;
#[cfg(test)]
mod motion;
mod subscription;

#[cfg(all(test, feature = "binding-probe"))]
mod ordered_slots {
    include!(concat!(env!("OUT_DIR"), "/ordered_slots.rs"));

    #[test]
    fn source_order_precedes_cross_crate_slot_layout() {
        use gpui::{Modifiers, TestAppContext, point, px};
        for stop in [true, false] {
            let mut app = TestAppContext::single();
            app.update(rui::native::init);
            let props = Props {
                stop,
                ..Default::default()
            };
            let trace = props.trace.clone();
            let hits = props.hits.clone();
            let (_, cx) =
                app.add_window_view(|w, cx| rui::native::Root::mount_with(render, props, w, cx));
            cx.run_until_parked();
            let expected: &[u8] = if stop { &[0, 1] } else { &[0, 1, 2, 3] };
            assert!(!trace.borrow().is_empty());
            assert!(
                trace
                    .borrow()
                    .chunks(expected.len())
                    .all(|run| run == expected)
            );
            if !stop {
                // Panel lays out the header first, followed by the two default children.
                for y in [32., 84., 136.] {
                    cx.simulate_click(point(px(32.), px(y)), Modifiers::none());
                    cx.run_until_parked();
                }
                assert_eq!(*hits.borrow(), [2, 1, 3]);
            }
        }
    }
}

fn wait_for_result() -> impl Future<Output = u32> {
    let (send, receive) = futures_channel::oneshot::channel();
    PENDING.with_borrow_mut(|pending| pending.push(send));
    async move { receive.await.unwrap() }
}

thread_local! {
    static ROWS: std::cell::RefCell<[String;2]> = Default::default();
    static PENDING: std::cell::RefCell<Vec<futures_channel::oneshot::Sender<u32>>> = const { std::cell::RefCell::new(Vec::new()) };
    static APPLIED: std::cell::RefCell<Vec<u32>> = const { std::cell::RefCell::new(Vec::new()) };
    static EDIT: std::cell::RefCell<(String, usize, String)> = Default::default();
    static HITS: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    static MOUNTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static DROPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static FRAMES: std::cell::RefCell<[(u32, u32); 2]> = const { std::cell::RefCell::new([(u32::MAX, u32::MAX); 2]) };
}

#[test]
fn click_and_rerender_preserve_owners_and_refresh_props() {
    use gpui::{Modifiers, TestAppContext, point, px};
    let mut app = TestAppContext::single();
    let (_root, cx) = app.add_window_view(|_, _| rui::native::Root::new(Fixture::render));
    let frames = || FRAMES.with_borrow(|frames| *frames);
    assert_eq!(frames(), [(0, 0), (0, 0)]);
    let mut click = |y| {
        cx.simulate_click(point(px(20.), px(y)), Modifiers::none());
        cx.run_until_parked();
    };
    click(100.);
    click(100.);
    assert_eq!(frames(), [(0, 2), (0, 0)]);
    click(140.);
    assert_eq!(frames(), [(0, 2), (0, 1)]);
    click(20.); // forwarded callback
    assert_eq!(frames(), [(1, 2), (1, 1)]);
    click(60.); // slotted button
    assert_eq!(frames(), [(2, 2), (2, 1)]);
    click(140.);
    assert_eq!(frames(), [(2, 2), (2, 2)]);
}

#[cfg(test)]
mod clipboard_tests;
pub mod projection;
