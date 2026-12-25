//! One process per scenario, same template and root notification pattern.
#[path = "../../support/heap.rs"]
mod heap;

use gpui::{TestAppContext, px, size};
use heap::Mark;
use rui::native::Root;
use rui_core_probe::Scene;
use std::{cell::Cell, rc::Rc};

fn main() {
    let mode = std::env::args().nth(1).expect("single | slot | siblings");
    let case = match mode.as_str() {
        "single" => 0,
        "slot" => 1,
        "siblings" => 2,
        _ => panic!("expected single | slot | siblings"),
    };
    let renders = Rc::new(Cell::new(0));
    let props = Scene::Props {
        case,
        renders: renders.clone(),
    };
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(Scene::render, props, w, cx));
    cx.simulate_resize(size(px(400.), px(400.)));
    cx.run_until_parked();
    let mut samples = Vec::with_capacity(100);
    for i in 0..110 {
        let before = renders.get();
        let mark = Mark::now();
        cx.update(|_, cx| cx.notify(root.entity_id()));
        cx.run_until_parked();
        assert_eq!(renders.get(), before + 1);
        if i >= 10 {
            samples.push(mark.delta());
        }
    }
    samples.sort_unstable_by_key(|s| s.0);
    let calls = samples[49].0;
    samples.sort_unstable_by_key(|s| s.1);
    let bytes = samples[49].1;
    println!("mode={mode} calls={calls} bytes={bytes}");
    app.quit();
}
