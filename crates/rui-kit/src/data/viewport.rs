use super::{Snapshot, table::Sort, virtual_list::Props};
use crate::{Theme, theme};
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
    data: Rc<Snapshot>,
    selected: Option<usize>,
    on_change: Callback<String>,
    colors: Theme,
}

pub(super) struct Header {
    pub labels: Vec<String>,
    pub sort: Option<Sort>,
    pub on_sort: Option<Callback<Sort>>,
}

impl Header {
    fn render(self, colors: Theme) -> TableRow {
        let cells = self.labels.into_iter().enumerate().map(|(i, label)| {
            let head = TableHead::new(i, i + 1);
            let current = self.sort.filter(|sort| sort.column() == i);
            if current.is_none() && self.on_sort.is_none() {
                return cell(head, label);
            }
            let (marker, next) = match current {
                Some(Sort::Ascending(_)) => ("↑", Sort::Descending(i)),
                Some(Sort::Descending(_)) => ("↓", Sort::Ascending(i)),
                None => ("↕", Sort::Ascending(i)),
            };
            head.flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .overflow_hidden()
                .px(px(10.))
                .aria_label(format!("{label} {marker}"))
                .when(current.is_some(), |head| head.text_color(rgb(colors.ink)))
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(marker)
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
                })
        });
        line(TableRow::new("header", 1))
            .bg(rgb(colors.subtle))
            .text_color(rgb(colors.muted))
            .children(cells)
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
    let count = data.rows.len();
    let selected = data.by_id.get(&props.value).copied();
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

    let frame = Frame {
        data,
        selected,
        on_change: props.on_change,
        colors,
    };
    let rows = frame.clone();
    let columns = header.as_ref().map(|header| header.labels.len());
    let body = uniform_list("body", count, move |range, _, _| {
        range.map(|index| rows.item(index, columns)).collect()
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
            .child(header.render(colors))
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
                if key.modifiers.modified() || self.data.rows.is_empty() {
                    return;
                }
                let last = self.data.rows.len() - 1;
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
                    self.on_change.emit(self.data.rows[next].id.clone(), cx);
                }
            })
    }

    fn item(&self, index: usize, columns: Option<usize>) -> View {
        let row = &self.data.rows[index];
        let key = SharedString::from(row.id.clone());
        let selected = self.selected == Some(index);
        if let Some(count) = columns {
            let node = TableRow::new(key.clone(), index + 2).children((0..count).map(|i| {
                cell(
                    TableCell::new(i, i + 1),
                    row.cells.get(i).cloned().unwrap_or_default(),
                )
            }));
            self.interactive(node, key, selected).into_any_element()
        } else {
            let label = row.cells.first().cloned().unwrap_or_default();
            let node = div()
                .id(key.clone())
                .role(Role::ListBoxOption)
                .aria_label(label.clone())
                .aria_position_in_set(index + 1)
                .aria_size_of_set(self.data.rows.len())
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
