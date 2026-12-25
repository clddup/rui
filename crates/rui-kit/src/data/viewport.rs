use super::{Snapshot, columns::Columns, table::Sort, virtual_list::Props};
use crate::{Arrow, Theme, theme};
use gpui_base::{A11yDisabledExt, TableCell, TableHead, TableRow};
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{
            App, Bounds, Context, Div, ElementId, FocusHandle, ListHorizontalSizingBehavior,
            ListSizingBehavior, Pixels, Point, Role, ScrollStrategy, SharedString, Stateful,
            StyleRefinement, UniformList, UniformListDecoration, UniformListScrollHandle, Window,
            canvas, div, prelude::*, px, rgb, uniform_list,
        },
    },
};
use std::{cell::Cell, ops::Range, rc::Rc};

#[cfg(test)]
mod tests;

pub(super) const ROW_HEIGHT: f32 = 32.;
pub(super) const DEFAULT_HEIGHT: f32 = ROW_HEIGHT * 8.;

pub(super) fn body_height(height: f32) -> f32 {
    if height.is_finite() {
        height.clamp(ROW_HEIGHT, 4096.)
    } else {
        DEFAULT_HEIGHT
    }
}

/// Only for fixed-height rows filling the available width. With Auto + FitList
/// the list needs the first row's height, never its intrinsic width. GPUI asks
/// for 0..1 during measurement but may also paint that exact range. Defer the
/// real subtree until prepaint rather than guessing from callback order.
pub(super) fn fixed_rows(
    id: &'static str,
    count: usize,
    height: f32,
    render: impl Fn(Range<usize>, &Window, &App) -> Vec<View> + Clone + 'static,
) -> UniformList {
    uniform_list(id, count, move |range, w, cx| {
        if range != (0..1) {
            return render(range, w, cx);
        }
        let render = render.clone();
        let first = canvas(
            move |bounds, w, cx| {
                let mut first = render(0..1, w, cx);
                debug_assert_eq!(first.len(), 1);
                let mut row = first.pop().expect("one fixed row");
                row.prepaint_as_root(bounds.origin, bounds.size.into(), w, cx);
                row
            },
            |_, mut row, w, cx| row.paint(w, cx),
        )
        .w_full()
        .h(px(height))
        .flex_shrink_0();
        vec![first.into_any_element()]
    })
    .with_sizing_behavior(ListSizingBehavior::Auto)
    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::FitList)
}

struct Viewport {
    scroll: UniformListScrollHandle,
    frame: Frame,
    painted: Painted,
}

// Only the range that actually reached paint can justify replay. The item
// callback also runs for measurement and prepaint may be retried. Keep no
// references to rows, elements or the viewport entity in the decoration.
#[derive(Clone, Default)]
struct Painted(Rc<Cell<Option<(usize, usize)>>>);

impl UniformListDecoration for Painted {
    fn compute(
        &self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: Point<Pixels>,
        _: Pixels,
        _: usize,
        _: &mut Window,
        _: &mut App,
    ) -> View {
        let painted = self.0.clone();
        canvas(
            |_, _, _| (),
            move |_, (), _, _| {
                if !range.is_empty() {
                    #[cfg(test)]
                    tests::PAINTED.update(|n| n + range.len());
                    painted.update(|last| {
                        Some(match last {
                            Some((a, b)) => (a.min(range.start), b.max(range.end)),
                            None => (range.start, range.end),
                        })
                    });
                }
            },
        )
        .into_any_element()
    }
}

/// Only the current render's data travels into GPUI's deferred range callback.
#[derive(Clone)]
struct Frame {
    focus: FocusHandle,
    data: Snapshot,
    selected: Option<usize>,
    // None is a disabled viewport, including for callbacks from retained rows.
    on_change: Option<Callback<String>>,
    colors: Theme,
    widths: Option<Rc<[f32]>>,
    border_rules: bool,
    columns: Option<usize>,
    height: f32,
}

impl Render for Viewport {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        tests::RENDERS.update(|n| n + 1);
        self.painted.0.set(None);
        let mut rows = self.frame.clone();
        if rows.on_change.is_some() {
            rows.on_change = Some(super::route_change(cx.weak_entity(), |owner| {
                owner.frame.on_change.as_ref()
            }));
        }
        let rows = Rc::new(rows);
        fixed_rows("body", rows.data.len(), ROW_HEIGHT, move |range, w, _| {
            let focused = rows.focus.is_focused(w);
            range.map(|index| rows.item(index, focused)).collect()
        })
        .track_scroll(&self.scroll)
        .with_decoration(self.painted.clone())
        .w_full()
        .h(px(self.frame.height))
        .flex_shrink_0()
    }
}

pub(super) struct Header {
    pub labels: Vec<String>,
    pub resizable: bool,
    pub sort: Option<Sort>,
    pub on_sort: Option<Callback<Sort>>,
}

impl Header {
    fn render(mut self, colors: Theme, columns: Option<Columns>, disabled: bool) -> TableRow {
        if disabled {
            self.on_sort = None;
        }
        let mut start = 0.;
        let cells = self.labels.into_iter().enumerate().map(|(i, label)| {
            let mut head = TableHead::new(i, i + 1);
            let title = SharedString::from(&label);
            let current = self.sort.filter(|sort| sort.column() == i);
            if current.is_none() && self.on_sort.is_none() {
                head = cell(head.aria_label(title.clone()), title);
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
                    .when(current.is_some() && !disabled, |head| {
                        head.text_color(rgb(colors.ink))
                    })
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(arrow.render(if disabled {
                        colors.disabled
                    } else if current.is_some() {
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
                let node = columns.head(
                    i,
                    label,
                    head.flex_none().w_full().h_full(),
                    start,
                    disabled,
                );
                start += columns.widths[i];
                node
            } else {
                head.into_any_element()
            }
        });
        let measure = columns.as_ref().map(Columns::measure);
        line(TableRow::new("header", 1))
            .bg(rgb(colors.subtle))
            .text_color(rgb(if disabled {
                colors.disabled
            } else {
                colors.muted
            }))
            .relative()
            .children(cells)
            .children(measure)
    }
}

// A11yDisabledExt needs an Element rather than gpui-base Table's RenderOnce.
// Both grid and table expose the full logical dimensions, not the rendered band.
pub(super) fn table_root(
    id: impl Into<ElementId>,
    label: String,
    rows: usize,
    columns: usize,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Table)
        .when(!label.is_empty(), |node| node.aria_label(label))
        .aria_row_count(rows + 1)
        .aria_column_count(columns)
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
    let height = body_height(props.height);
    let count = data.len();
    let selected = data.position(&props.value);
    let sizing = header
        .as_ref()
        .filter(|h| h.resizable && h.labels.len() > 1)
        .map(|h| Columns::new(scope, &h.labels));
    let frame = Frame {
        focus: super::data_focus(scope, props.disabled),
        widths: sizing.as_ref().map(|s| s.widths.clone()),
        // At fractional scales, snapping a stroke and snapping the two
        // edges of an absolute rectangle need not give the same pixels.
        border_rules: sizing.as_ref().is_some_and(Columns::fits_minima)
            && scope.with_context(|w, _| w.scale_factor().fract() == 0.),
        data,
        selected,
        on_change: (!props.disabled).then_some(props.on_change),
        colors,
        columns: header.as_ref().map(|h| h.labels.len()),
        height,
    };
    let body = frame.body(scope);

    let id = scope.click_id(0);
    if let Some(header) = header {
        let table = table_root(id, props.label, count, header.labels.len());
        frame
            .container(table)
            .child(header.render(colors, sizing, props.disabled))
            .child(body)
            .a11y_disabled(props.disabled)
            .into_any_element()
    } else {
        let list = div()
            .id(id)
            .role(Role::ListBox)
            .aria_size_of_set(count)
            .when(!props.label.is_empty(), |node| node.aria_label(props.label));
        frame
            .container(list)
            .child(body)
            .a11y_disabled(props.disabled)
            .into_any_element()
    }
}

pub(super) fn line<T: Styled>(node: T) -> T {
    node.w_full()
        .h(px(ROW_HEIGHT))
        .flex_shrink_0()
        .flex()
        .items_center()
        .overflow_hidden()
}

fn cell<T: Styled + ParentElement>(node: T, text: SharedString) -> T {
    node.flex_1().min_w_0().px(px(10.)).truncate().child(text)
}

impl Frame {
    fn selection(&self) -> Option<(usize, &str)> {
        self.selected
            .map(|index| (index, self.data.row(index).id.as_str()))
    }

    fn same_rows(&self, next: &Self, painted: &Painted) -> bool {
        self.selection() == next.selection()
            && self.on_change.is_some() == next.on_change.is_some()
            && self.columns == next.columns
            && self.height == next.height
            && self.widths == next.widths
            && self.border_rules == next.border_rules
            && self.colors == next.colors
            && (self.data.same_view(&next.data) || self.same_region(next, painted))
    }

    fn same_region(&self, next: &Self, painted: &Painted) -> bool {
        let Some((start, end)) = painted.0.get() else {
            return false;
        };
        // At most a viewport plus fractional edges. Never scan the gap
        // between distant paint attempts.
        if self.data.len() != next.data.len()
            || end > self.data.len()
            || end - start > (self.height / ROW_HEIGHT).ceil() as usize + 1
        {
            return false;
        }
        // Match item(): the list reads one cell and the table reads one per
        // header, including clipped columns. Keep the hit target's ID too.
        let columns = self.columns.unwrap_or(1);
        (start..end).all(|index| {
            let a = self.data.row(index);
            let b = next.data.row(index);
            std::ptr::eq(a, b)
                || (a.id == b.id
                    && a.cells[..columns.min(a.cells.len())]
                        == b.cells[..columns.min(b.cells.len())])
        })
    }

    fn body(&self, scope: &mut Scope<'_>) -> View {
        let layout = StyleRefinement::default()
            .w_full()
            .h(px(self.height))
            .flex_shrink_0();
        scope.retained(
            0,
            layout,
            |_, _| {
                let scroll = UniformListScrollHandle::default();
                if let Some(index) = self.selected {
                    scroll.scroll_to_item(index, ScrollStrategy::Nearest);
                }
                Viewport {
                    scroll,
                    frame: self.clone(),
                    painted: Painted::default(),
                }
            },
            |state| {
                // Reapplying the same selection would prevent scrolling away.
                if let Some(index) = self.selected
                    && self.selection() != state.frame.selection()
                {
                    state.scroll.scroll_to_item(index, ScrollStrategy::Nearest);
                }
                let changed = !state.frame.same_rows(self, &state.painted);
                if changed {
                    state.painted.0.set(None);
                }
                state.frame = self.clone();
                changed
            },
        )
    }

    fn container<T: Styled + StatefulInteractiveElement>(self, node: T) -> T {
        let page = (self.height / ROW_HEIGHT) as usize;
        let node = node
            .w_full()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .overflow_hidden()
            .rounded(px(self.colors.radius))
            .text_size(px(14.))
            .bg(rgb(self.colors.surface));
        let Some(on_change) = self.on_change else {
            return crate::choice::inert(node, self.colors.disabled);
        };
        node.track_focus(&self.focus)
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
                    on_change.emit(self.data.row(next).id.clone(), cx);
                }
            })
    }

    fn item(&self, index: usize, focused: bool) -> View {
        #[cfg(test)]
        tests::ITEMS.update(|n| n + 1);
        let row = self.data.row(index);
        #[cfg(test)]
        if let Some(label) = tests::EXPECT.get()
            && row.cells.first().is_some_and(|text| text == label)
        {
            tests::EXPECT.set(None);
        }
        let key = SharedString::from(&row.id);
        let selected = self.selected == Some(index);
        if let Some(count) = self.columns {
            let node = TableRow::new(key.clone(), index + 2).children((0..count).map(|i| {
                let text = row.cells.get(i).map(SharedString::from).unwrap_or_default();
                let cell = cell(TableCell::new(i, i + 1).aria_label(text.clone()), text);
                if let Some(widths) = &self.widths {
                    let divider = !selected && i + 1 < count;
                    let cell = cell.flex_none().w_full();
                    if divider && self.border_rules {
                        // Grow into the border so text and the accessible
                        // TableCell keep the full header-aligned width.
                        Columns::cell(widths[i], cell.flex_grow_1().mr(px(-1.)))
                            .border_r_1()
                            .border_color(rgb(self.colors.edge))
                            .into_any_element()
                    } else {
                        Columns::cell(widths[i], cell)
                            .when(divider, |node| {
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
                    }
                } else {
                    cell.into_any_element()
                }
            }));
            self.interactive(node, key, selected, focused)
                .into_any_element()
        } else {
            let label = row
                .cells
                .first()
                .map(SharedString::from)
                .unwrap_or_default();
            let node = div()
                .id(key.clone())
                .role(Role::ListBoxOption)
                .aria_label(label.clone())
                .aria_position_in_set(index + 1)
                .aria_size_of_set(self.data.len())
                // The cell clips to the inherited line height, not the full
                // 32 px hit target. Flattening it changes short-line glyphs.
                .child(cell(div(), label));
            self.interactive(node, key, selected, focused)
                .into_any_element()
        }
    }

    fn interactive<T: Styled + StatefulInteractiveElement + FluentBuilder>(
        &self,
        node: T,
        key: SharedString,
        selected: bool,
        focused: bool,
    ) -> T {
        let colors = self.colors;
        let node = line(node).aria_selected(selected);
        let Some(on_change) = self.on_change.clone() else {
            return node.text_color(rgb(colors.disabled)).bg(rgb(if selected {
                colors.disabled_surface
            } else {
                colors.surface
            }));
        };
        node.cursor_pointer()
            .when(focused && selected, |node| node.aria_active_descendant())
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
