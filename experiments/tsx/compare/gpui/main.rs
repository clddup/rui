// Direct GPUI control. This crate does not depend on Rui, Kit, gpui-base or JS.
use gpui::{
    App, BoxShadow, Context, Role, ScrollStrategy, SharedString, UniformListScrollHandle, Window,
    div,
    prelude::{
        FluentBuilder, InteractiveElement, IntoElement, ParentElement, Render,
        StatefulInteractiveElement, Styled,
    },
    rgb, uniform_list,
};

include!("../scroll/driver.rs");

fn js_calls() -> usize {
    0
}
fn init(_: &mut App) {}
fn script_mode(kind: &str) -> bool {
    assert_eq!(kind, "gpui");
    false
}

struct Row {
    id: String,
    cells: Vec<String>,
}
impl Row {
    fn new(id: String, cells: [String; 3]) -> Self {
        Self {
            id,
            cells: cells.into_iter().collect(),
        }
    }
}
type Rows = RustRows;
fn dataset(n: usize, _: &str, _: bool) -> (Rows, Option<ModelRef>) {
    let rows = store(n);
    (rows.clone(), Some(rows))
}
struct Grid {
    rows: Rows,
    selected: String,
    scroll: UniformListScrollHandle,
}
impl Grid {
    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        let data = self.rows.borrow();
        let id = &data.row(i).id;
        if *id != self.selected {
            self.selected = id.clone();
            selected(id);
            self.scroll.scroll_to_item(i, ScrollStrategy::Nearest);
            cx.notify();
        }
    }
}

fn line<T: Styled>(node: T) -> T {
    node.w_full()
        .h(px(32.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .overflow_hidden()
}
fn cell(i: usize, content: String, role: Role) -> impl IntoElement {
    div()
        .id(i)
        .role(role)
        .aria_column_index(i + 1)
        .flex_1()
        .min_w_0()
        .px(px(10.))
        .truncate()
        .child(content)
}

impl Render for Grid {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows.clone();
        let count = rows.count();
        let current = rows.position(&self.selected);
        let weak = cx.weak_entity();
        let header = line(div().id("header").role(Role::Row).aria_row_index(1))
            .bg(rgb(0xf5f5f5))
            .text_color(rgb(0x737373))
            .relative()
            .children(
                headers()
                    .into_iter()
                    .enumerate()
                    .map(|(i, t)| cell(i, t, Role::ColumnHeader)),
            );
        let body = uniform_list("body", count, move |range, _, _| {
            range_probe::record(&range);
            let rows = rows.borrow();
            range
                .map(|i| {
                    let row = rows.row(i);
                    let active = i == current;
                    let owner = weak.clone();
                    line(
                        div()
                            .id(SharedString::from(row.id.clone()))
                            .role(Role::Row)
                            .aria_row_index(i + 2),
                    )
                    .cursor_pointer()
                    .aria_selected(active)
                    .when(active, |d| d.aria_active_descendant())
                    .bg(rgb(if active { 0x171717 } else { 0xffffff }))
                    .text_color(rgb(if active { 0xfafafa } else { 0x0a0a0a }))
                    .when(!active, |d| d.hover(|s| s.bg(rgb(0xe5e5e5))))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        if !active {
                            let _ = owner.update(cx, |this, cx| this.select(i, cx));
                        }
                    })
                    .children(
                        row.cells
                            .iter()
                            .enumerate()
                            .map(|(j, t)| cell(j, t.clone(), Role::Cell)),
                    )
                })
                .collect()
        })
        .track_scroll(&self.scroll)
        .w_full()
        .h(px(512.))
        .flex_shrink_0();
        let table = div()
            .id("records")
            .role(Role::Table)
            .aria_row_count(count + 1)
            .aria_column_count(3)
            .w_full()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .overflow_hidden()
            .rounded(px(6.))
            .text_size(px(14.))
            .bg(rgb(0xffffff))
            .tab_index(0)
            .focus_visible(|s| {
                s.shadow(vec![
                    BoxShadow::new(px(0.), px(0.), rgb(0xa3a3a3).into()).spread_radius(px(3.)),
                    BoxShadow::new(px(0.), px(0.), rgb(0xffffff).into()).spread_radius(px(1.)),
                ])
            })
            .on_key_down(cx.listener(move |this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let dest = match event.keystroke.key.as_str() {
                    "up" => current.saturating_sub(1),
                    "down" => (current + 1).min(count - 1),
                    "home" => 0,
                    "end" => count - 1,
                    "pageup" => current.saturating_sub(16),
                    "pagedown" => (current + 16).min(count - 1),
                    _ => return,
                };
                cx.stop_propagation();
                this.select(dest, cx);
            }))
            .child(header)
            .child(body);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0xffffff))
            .text_color(rgb(0x1d1d1d))
            .child(
                div()
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .px(px(12.))
                    .text_size(px(14.))
                    .child(format!("当前记录   {}", self.selected)),
            )
            .child(table)
    }
}
fn open(
    cx: &mut HeadlessAppContext,
    bounds: gpui::Size<gpui::Pixels>,
    rows: Rows,
    _: bool,
) -> Result<AnyWindowHandle> {
    Ok(cx
        .open_window(bounds, |_, cx| {
            cx.new(|_| Grid {
                rows,
                selected: "R-00001".into(),
                scroll: UniformListScrollHandle::default(),
            })
        })?
        .into())
}
pub mod range_probe {
    use std::{cell::Cell, ops::Range};
    #[derive(Clone, Copy, Default, Debug)]
    pub struct Stats {
        pub start: usize,
        pub end: usize,
        pub ranges: usize,
        pub measurements: usize,
        pub built: usize,
    }

    thread_local! {
        static COUNTS: Cell<Stats> = Cell::default();
    }
    pub(crate) fn record(range: &Range<usize>) {
        COUNTS.with(|counter| {
            let mut s = counter.get();
            s.built += range.len();
            if range.len() == 1 {
                s.measurements += 1;
            } else {
                s.ranges += 1;
                s.start = range.start;
                s.end = range.end;
            }
            counter.set(s);
        });
    }
    pub fn take() -> Stats {
        COUNTS.with(Cell::take)
    }
}
