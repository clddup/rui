//! Rust allocations for a scrolling root with a configurable Store read set.
//! No timing, platform event delivery or GPU presentation measurements.
#[path = "../../support/heap.rs"]
mod heap;

use gpui::{
    ScrollDelta, ScrollEvent, ScrollHandle, TestAppContext, div, point, prelude::*, px, size,
};
use rui::{
    Store,
    native::{Root, Scope, View},
};
use std::{cell::Cell, rc::Rc};

#[derive(Default)]
struct Page {
    sources: Vec<Store<u32>>,
    sum: Cell<u32>,
    builds: Cell<usize>,
    handle: ScrollHandle,
}

fn page(_: &mut Scope, input: Rc<Page>) -> View {
    input
        .sum
        .set(input.sources.iter().map(|s| s.select(|v| *v)).sum());
    viewport(&input)
}

struct Native(Rc<Page>);

impl gpui::Render for Native {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        viewport(&self.0)
    }
}

fn viewport(input: &Page) -> View {
    input.builds.update(|n| n + 1);
    div()
        .size_full()
        .id("viewport")
        .overflow_y_scroll()
        .track_scroll(&input.handle)
        .child(div().h(px(8000.)).w_full().flex_shrink_0())
        .into_any_element()
}

fn main() {
    let mut app = TestAppContext::single();
    app.update(rui::native::init);
    for (mode, n) in [
        ("native", 0),
        ("bare", 0),
        ("mounted", 0),
        ("mounted", 1),
        ("mounted", 2),
        ("mounted", 16),
    ] {
        let input = Rc::new(Page {
            sources: (0..n).map(Store::new).collect(),
            ..Default::default()
        });
        let cx = match mode {
            "native" => app.add_window_view(|_, _| Native(input.clone())).1,
            "bare" => {
                app.add_window_view(|_, _| Root::with_props(page, input.clone()))
                    .1
            }
            _ => {
                app.add_window_view(|w, cx| Root::mount_with(page, input.clone(), w, cx))
                    .1
            }
        };
        cx.simulate_resize(size(px(400.), px(240.)));
        cx.run_until_parked();
        let mut samples = Vec::with_capacity(100);
        let expected = (0..n).sum::<u32>();
        for i in 1..=110 {
            let builds = input.builds.get();
            let mark = heap::Mark::now();
            cx.simulate_event(ScrollEvent {
                position: point(px(100.), px(100.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(-32.))),
                ..Default::default()
            });
            cx.run_until_parked();
            if i > 10 {
                samples.push(mark.delta());
            }
            assert_eq!(input.handle.offset().y, px(-32. * i as f32));
            assert_eq!(input.builds.get(), builds + 1);
            assert_eq!(input.sum.get(), expected);
        }
        for (i, source) in input.sources.iter().enumerate() {
            source.set(i as u32 + 1);
            cx.run_until_parked();
            assert_eq!(input.sum.get(), expected + i as u32 + 1);
        }
        samples.sort_unstable_by_key(|s| s.0);
        let calls = samples[49].0;
        samples.sort_unstable_by_key(|s| s.1);
        println!(
            "mode={mode} stores={n} calls={calls} bytes={}",
            samples[49].1
        );
        cx.update(|w, _| w.remove_window());
    }
    app.quit();
}
