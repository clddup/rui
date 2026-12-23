use super::{Snapshot, columns::Columns, table::Sort, virtual_list::Props};
use crate::{Arrow, Theme, theme};
use gpui_base::{Table, TableCell, TableHead, TableRow};
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{
            Role, ScrollStrategy, SharedString, UniformListScrollHandle, div, prelude::*, px, rgb,
            uniform_list,
        },
    },
};
use std::rc::Rc;

const ROW_HEIGHT: f32 = 32.;
pub(super) const DEFAULT_HEIGHT: f32 = ROW_HEIGHT * 8.;

#[derive(Default)]
struct Viewport {
    scroll: UniformListScrollHandle,
    revealed: Option<(String, usize)>,
}

/// Only the current render's data travels into GPUI's deferred range callback.
#[derive(Clone)]
struct Frame {
    data: Snapshot,
    selected: Option<usize>,
    on_change: Callback<String>,
    colors: Theme,
    widths: Option<Rc<[f32]>>,
}

pub(super) struct Header {
    pub labels: Vec<String>,
    pub resizable: bool,
    pub sort: Option<Sort>,
    pub on_sort: Option<Callback<Sort>>,
}

impl Header {
    fn render(self, colors: Theme, columns: Option<Columns>) -> TableRow {
        let mut start = 0.;
        let cells = self.labels.into_iter().enumerate().map(|(i, label)| {
            let mut head = TableHead::new(i, i + 1);
            let title = label.clone();
            let current = self.sort.filter(|sort| sort.column() == i);
            if current.is_none() && self.on_sort.is_none() {
                head = cell(head, label);
            } else {
                let (marker, arrow, next) = match current {
                    Some(Sort::Ascending(_)) => ("↑", Arrow::Ascending, Sort::Descending(i)),
                    Some(Sort::Descending(_)) => ("↓", Arrow::Descending, Sort::Ascending(i)),
                    None => ("↕", Arrow::Unsorted, Sort::Ascending(i)),
                };
                head = head
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .px(px(10.))
                    .aria_label(format!("{label} {marker}"))
                    .when(current.is_some(), |head| head.text_color(rgb(colors.ink)))
                    .child(div().flex_1().min_w_0().truncate().child(label))
                    .child(arrow.render(if current.is_some() {
                        colors.ink
                    } else {
                        colors.muted
                    }))
                    .when_some(self.on_sort.clone(), |head, on_sort| {
                        head.tab_index(0)
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(colors.subtle_hover)))
                            .focus_visible(|style| {
                                style.border_b_2().border_color(rgb(colors.ring_color))
                            })
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                on_sort.emit(next, cx);
                            })
                    });
            }
            if let Some(columns) = &columns {
                let node = columns.head(i, title, head.flex_none().w_full().h_full(), start);
                start += columns.widths[i];
                node
            } else {
                head.into_any_element()
            }
        });
        let measure = columns.as_ref().map(Columns::measure);
        line(TableRow::new("header", 1))
            .bg(rgb(colors.subtle))
            .text_color(rgb(colors.muted))
            .relative()
            .children(cells)
            .children(measure)
    }
}

pub(super) fn render(scope: &mut Scope<'_>, props: Props, header: Option<Header>) -> View {
    let colors = Theme::current();
    let diagnostic = |message: String| {
        div()
            .text_color(rgb(colors.danger))
            .child(message)
            .into_any_element()
    };
    let data = match props.rows.0 {
        Ok(data) => data,
        Err(message) => return diagnostic(message),
    };
    if header
        .as_ref()
        .is_some_and(|header| header.labels.is_empty())
    {
        return diagnostic("Rui: Table requires at least one header".into());
    }
    let height = if props.height.is_finite() {
        props.height.clamp(ROW_HEIGHT, 4096.)
    } else {
        DEFAULT_HEIGHT
    };
    let count = data.len();
    let selected = data.position(&props.value);
    let viewport = scope.native_state(0, |_, _| Viewport::default());
    let scroll = scope.with_context(|_, cx| {
        viewport.update(cx, |state, _| {
            // Reveal only an accepted selection or a moved key. Reapplying this on
            // every render would prevent scrolling away from the selected row.
            let target = selected.map(|index| (props.value, index));
            if state.revealed != target {
                if let Some(index) = selected {
                    state.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
                }
                state.revealed = target;
            }
            state.scroll.clone()
        })
    });

    let sizing = header
        .as_ref()
        .filter(|h| h.resizable && h.labels.len() > 1)
        .map(|h| Columns::new(scope, &h.labels));
    let frame = Frame {
        widths: sizing.as_ref().map(|s| s.widths.clone()),
        data,
        selected,
        on_change: props.on_change,
        colors,
    };
    let rows = frame.clone();
    let columns = header.as_ref().map(|header| header.labels.len());
    let body = uniform_list("body", count, move |range, _, _| {
        #[cfg(feature = "range-probe")]
        crate::range_probe::record(&range);
        #[cfg(feature = "range-probe")]
        if let Some(probe) = &rows.data.probe {
            let mut items = Vec::with_capacity(range.len());
            probe.visit(range, &mut |index, row| {
                items.push(rows.item(index, columns, row))
            });
            return items;
        }
        range
            .map(|index| rows.item(index, columns, rows.data.row(index)))
            .collect()
    })
    .track_scroll(&scroll)
    .w_full()
    .h(px(height))
    .flex_shrink_0();

    let id = scope.click_id(0);
    if let Some(header) = header {
        let table = Table::new(id)
            .row_count(count + 1)
            .column_count(header.labels.len());
        frame
            .container(table, height)
            .child(header.render(colors, sizing))
            .child(body)
            .into_any_element()
    } else {
        let list = div().id(id).role(Role::ListBox).aria_size_of_set(count);
        frame.container(list, height).child(body).into_any_element()
    }
}

fn line<T: Styled>(node: T) -> T {
    node.w_full()
        .h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .overflow_hidden()
}

fn cell<T: Styled + ParentElement>(node: T, text: String) -> T {
    node.flex_1().min_w_0().px(px(10.)).truncate().child(text)
}

impl Frame {
    fn container<T: Styled + StatefulInteractiveElement>(self, node: T, height: f32) -> T {
        let page = (height / ROW_HEIGHT) as usize;
        node.w_full()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .overflow_hidden()
            .rounded(px(self.colors.radius))
            .text_size(px(14.))
            .bg(rgb(self.colors.surface))
            .tab_index(0)
            .focus_visible(theme::ring)
            .on_key_down(move |event, _, cx| {
                let key = &event.keystroke;
                if key.modifiers.modified() || self.data.len() == 0 {
                    return;
                }
                let last = self.data.len() - 1;
                let next = match key.key.as_str() {
                    "home" => 0,
                    "end" => last,
                    "up" => self.selected.map_or(last, |i| i.saturating_sub(1)),
                    "down" => self.selected.map_or(0, |i| (i + 1).min(last)),
                    "pageup" => self.selected.map_or(last, |i| i.saturating_sub(page)),
                    "pagedown" => self.selected.map_or(0, |i| (i + page).min(last)),
                    _ => return,
                };
                cx.stop_propagation();
                if self.selected != Some(next) {
                    #[cfg(feature = "range-probe")]
                    if let Some(probe) = &self.data.probe {
                        probe.visit(next..next + 1, &mut |_, row| {
                            self.on_change.emit(row.id.clone(), cx)
                        });
                        return;
                    }
                    self.on_change.emit(self.data.row(next).id.clone(), cx);
                }
            })
    }

    fn item(&self, index: usize, columns: Option<usize>, row: &super::Row) -> View {
        let key = SharedString::from(row.id.clone());
        let selected = self.selected == Some(index);
        if let Some(count) = columns {
            let node = TableRow::new(key.clone(), index + 2).children((0..count).map(|i| {
                let cell = cell(
                    TableCell::new(i, i + 1),
                    row.cells.get(i).cloned().unwrap_or_default(),
                );
                if let Some(widths) = &self.widths {
                    Columns::cell(widths[i], cell.flex_none().w_full())
                        .when(!selected && i + 1 < count, |node| {
                            node.child(
                                div()
                                    .absolute()
                                    .right_0()
                                    .w(px(1.))
                                    .h_full()
                                    .bg(rgb(self.colors.edge)),
                            )
                        })
                        .into_any_element()
                } else {
                    cell.into_any_element()
                }
            }));
            self.interactive(node, key, selected).into_any_element()
        } else {
            let label = row.cells.first().cloned().unwrap_or_default();
            let node = div()
                .id(key.clone())
                .role(Role::ListBoxOption)
                .aria_label(label.clone())
                .aria_position_in_set(index + 1)
                .aria_size_of_set(self.data.len())
                .child(cell(div(), label));
            self.interactive(node, key, selected).into_any_element()
        }
    }

    fn interactive<T: Styled + StatefulInteractiveElement + FluentBuilder>(
        &self,
        node: T,
        key: SharedString,
        selected: bool,
    ) -> T {
        let colors = self.colors;
        let on_change = self.on_change.clone();
        line(node)
            .cursor_pointer()
            .aria_selected(selected)
            .when(selected, |node| node.aria_active_descendant())
            .bg(rgb(if selected {
                colors.accent
            } else {
                colors.surface
            }))
            .text_color(rgb(if selected {
                colors.on_accent
            } else {
                colors.ink
            }))
            .when(!selected, |node| {
                node.hover(|style| style.bg(rgb(colors.subtle_hover)))
            })
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                if !selected {
                    on_change.emit(key.to_string(), cx);
                }
            })
    }
}
