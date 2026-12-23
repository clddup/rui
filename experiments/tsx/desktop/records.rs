use crate::gpui::{
    App, Context, Entity, ScrollStrategy, UniformListScrollHandle, Window, div, prelude::*, px,
    rgb, uniform_list,
};
pub use rui::native::builder_props as Props;
use std::{cell::Cell, rc::Rc};
#[derive(rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub data: Entity<List>,
}
const HEIGHT: f32 = 312.;
pub const COUNT: usize = 100_000;
pub struct Row {
    id: String,
    source: &'static str,
    batch: String,
}
pub fn dataset() -> Rc<Vec<Row>> {
    Rc::new(
        (1..=COUNT)
            .map(|i| Row {
                id: format!("R-{i:06}"),
                source: ["工程", "设计", "支持"][i % 3],
                batch: format!("批次 {:04}", i.div_ceil(100)),
            })
            .collect(),
    )
}
#[derive(Default)]
pub struct Stats {
    pub builds: Cell<u64>,
    pub end: Cell<usize>,
    pub largest: Cell<usize>,
    pub max_rows: Cell<usize>,
    pub ranges: Cell<u64>,
}
pub struct List {
    rows: Rc<Vec<Row>>,
    pub stats: Rc<Stats>,
    scroll: UniformListScrollHandle,
}
impl List {
    pub fn make(data: Rc<Vec<Row>>, cx: &mut App) -> Entity<Self> {
        cx.new(|_| Self {
            rows: data,
            stats: Rc::default(),
            scroll: Default::default(),
        })
    }
    pub fn jump(&self, index: usize, cx: &mut Context<Self>) {
        self.scroll
            .scroll_to_item_strict(index, ScrollStrategy::Top);
        cx.notify();
    }
}
impl Render for List {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let data = self.rows.clone();
        let stats = self.stats.clone();
        stats.builds.set(stats.builds.get() + 1);
        uniform_list("system-log", data.len(), move |range, _, _| {
            if range.len() > 1 {
                stats.end.set(range.end);
                stats.largest.set(stats.largest.get().max(range.end));
                stats.max_rows.set(stats.max_rows.get().max(range.len()));
                stats.ranges.set(stats.ranges.get() + 1);
            }
            range
                .map(|i| {
                    let r = &data[i];
                    div()
                        .id(i)
                        .h(px(26.))
                        .w_full()
                        .flex()
                        .items_center()
                        .px(px(10.))
                        .bg(rgb(if i % 2 == 0 { 0xffffff } else { 0xf0f1f2 }))
                        .child(div().flex_1().child(r.id.clone()))
                        .child(div().flex_1().child(r.source))
                        .child(r.batch.clone())
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .w_full()
        .h(px(HEIGHT))
        .flex_shrink_0()
    }
}
pub fn render(_: &mut rui::native::Scope<'_>, props: Props) -> rui::native::View {
    if crate::cache_enabled() {
        props
            .data
            .cached(div().w_full().h(px(HEIGHT)).flex_shrink_0().style().clone())
            .into_any_element()
    } else {
        props.data.into_any_element()
    }
}
