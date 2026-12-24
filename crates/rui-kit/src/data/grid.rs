//! Virtualized grid with controlled row selection and optional cell editing.
mod editor;
mod heights;
use heights::Layout;
pub use heights::RowHeights;

use super::{
    Row, Rows, Snapshot,
    viewport::{DEFAULT_HEIGHT, ROW_HEIGHT, body_height, fixed_rows, line},
};
use crate::{Theme, theme};
use gpui_base::{A11yDisabledExt, TableCell, TableHead, TableRow, actions::Confirm};
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{
            App, Bounds, Entity, FocusHandle, Modifiers, Pixels, Role, ScrollHandle,
            ScrollStrategy, SharedString, UniformListScrollHandle, canvas, div, prelude::*, px,
            rgb,
        },
    },
};
use std::{collections::BTreeSet, ops::Range, rc::Rc};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

/// Requested replacement for an existing cell. Column indices start at zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub id: String,
    pub column: usize,
    pub value: String,
}

const WIDTH: f32 = 160.;

/// Borrowed display context. Column indices are absolute and zero-based.
pub struct Cell<'a> {
    pub row: &'a Row,
    pub column: usize,
    pub header: &'a str,
    /// None for a missing cell; Some("") for an existing empty one.
    pub text: Option<&'a str>,
    pub selected: bool,
    /// Logical selection and cursor survive while interaction is disabled.
    pub disabled: bool,
    pub current: bool,
    pub theme: Theme,
}

/// A pure, non-interactive visual override. Return None to keep the plain cell.
/// May run for buffered columns or repeated layout attempts.
#[derive(Clone)]
pub struct CellRenderer(Rc<dyn Fn(Cell<'_>) -> Option<View>>);

impl CellRenderer {
    pub fn new(render: impl Fn(Cell<'_>) -> Option<View> + 'static) -> Self {
        Self(Rc::new(render))
    }
}

#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub rows: Rows,
    pub headers: Vec<String>,
    #[builder(default)]
    pub label: String,
    /// Disable selection and editing, discarding any uncommitted cell draft.
    #[builder(default)]
    pub disabled: bool,
    /// Minimum width of each equal column, in logical pixels.
    #[builder(default = WIDTH)]
    pub column_width: f32,
    /// Optional height overrides keyed by business ID.
    #[builder(default)]
    pub row_heights: RowHeights,
    /// Customize presentation without changing the editable value or AX label.
    #[builder(default, setter(into))]
    pub cell_renderer: Option<CellRenderer>,
    #[builder(default = DEFAULT_HEIGHT)]
    pub height: f32,
    /// Selected business keys. Independent of the local keyboard cursor.
    pub value: BTreeSet<String>,
    pub on_change: Callback<BTreeSet<String>>,
    /// Enables double-click and Enter to edit. The caller updates the rows.
    #[builder(default, setter(into))]
    pub on_edit: Option<Callback<Edit>>,
}

struct State {
    cursor: Option<(String, usize)>,
    pending: Option<Reveal>,
    anchor: Option<String>,
    focus: FocusHandle,
    horizontal: ScrollHandle,
    vertical: UniformListScrollHandle,
    layout: Option<Rc<Layout>>,
    draft: Option<editor::Draft>,
    return_focus: bool,
}

#[derive(Clone, Copy)]
enum Reveal {
    KeepVisible,
    EnterRow,
}

// Keep small tables on the direct layout path. For wide ones both the
// header and each painted row use the same absolute indices.
const DIRECT_COLUMNS: usize = 8;

#[derive(Clone)]
struct Band {
    columns: Range<usize>,
    width: Option<Pixels>,
}

impl Band {
    fn clipped(count: usize, table: Bounds<Pixels>, clip: Bounds<Pixels>) -> Self {
        let width = table.size.width / count as f32;
        // The parent has already applied the current scroll offset. Overscan
        // one column on each side for fractional clipping and pixel snapping.
        let start = ((clip.left() - table.left()) / width).floor() as usize;
        let end = ((clip.right() - table.left()) / width).ceil() as usize;
        Self {
            columns: start.min(count).saturating_sub(1)..end.saturating_add(1).min(count),
            width: Some(width),
        }
    }

    fn row(&self, row: TableRow) -> TableRow {
        line(row).when_some(self.width, |row, width| {
            row.pl(width * self.columns.start as f32)
        })
    }
}

struct Frame {
    state: Entity<State>,
    disabled: bool,
    data: Snapshot,
    headers: Vec<String>,
    renderer: Option<CellRenderer>,
    layout: Option<Rc<Layout>>,
    width: f32,
    height: f32,
    colors: Theme,
    value: BTreeSet<String>,
    change: Callback<BTreeSet<String>>,
    edit: Option<Callback<Edit>>,
}

impl Frame {
    fn sync(&mut self, scope: &mut Scope<'_>, heights: &RowHeights) {
        self.layout = scope.with_context(|w, cx| {
            self.state.update(cx, |s, cx| {
                let resolved = heights.resolve(&self.data, &mut s.layout);
                if self.disabled {
                    s.pending = None;
                    s.return_focus = false;
                    let editor = s.draft.take().and_then(|draft| draft.focus);
                    if s.focus.is_focused(w) || editor.is_some_and(|focus| focus.is_focused(w)) {
                        super::release_focus(w, cx);
                    }
                }
                self.sync_cursor(s, resolved.as_deref());
                if s.anchor
                    .as_deref()
                    .is_some_and(|id| self.data.position(id).is_none())
                {
                    s.anchor = None;
                }
                if s.draft.as_ref().is_some_and(|draft| !self.valid(draft)) {
                    s.draft = None;
                    s.return_focus = true;
                }
                if std::mem::take(&mut s.return_focus) {
                    s.focus.focus(w, cx);
                }
                resolved
            })
        });
    }

    // onChange can reorder or resize rows; reveal once against the latest
    // snapshot, never after unrelated updates or ordinary wheel scrolling.
    fn sync_cursor(&self, s: &mut State, layout: Option<&Layout>) {
        let pending = s.pending.take();
        let Some((id, col)) = &mut s.cursor else {
            return;
        };
        let Some(row) = self.data.position(id) else {
            s.cursor = None;
            return;
        };
        *col = (*col).min(self.headers.len() - 1);
        let Some(reason) = pending else { return };
        if let Some(layout) = layout {
            layout.reveal(&s.vertical.0.borrow().base_handle, row, self.height, reason);
        } else {
            s.vertical.scroll_to_item(row, ScrollStrategy::Nearest);
        }
        let mut offset = s.horizontal.offset();
        let visible = s.horizontal.bounds().size.width;
        let left = px(self.width * *col as f32);
        let right = left + px(self.width).min(visible);
        offset.x = offset.x.max(-left).min(visible - right);
        s.horizontal.set_offset(offset);
    }

    fn navigate(&self, row: usize, col: usize, reason: Reveal, cx: &mut App) {
        self.state.update(cx, |s, cx| {
            s.cursor = Some((self.data.row(row).id.clone(), col));
            s.pending = Some(reason);
            cx.notify();
        });
    }

    fn select(&self, row: usize, modifiers: Modifiers, cx: &mut App) {
        let additive = modifiers.platform || modifiers.control;
        let mut next = if additive {
            self.value.clone()
        } else {
            BTreeSet::new()
        };
        let anchor = self.state.update(cx, |s, _| {
            if modifiers.shift
                && let Some(index) = s.anchor.as_deref().and_then(|id| self.data.position(id))
            {
                return index;
            }
            s.anchor = Some(self.data.row(row).id.clone());
            row
        });
        if modifiers.shift {
            next.extend((row.min(anchor)..=row.max(anchor)).map(|i| self.data.row(i).id.clone()));
        } else {
            let id = &self.data.row(row).id;
            if !next.remove(id) {
                next.insert(id.clone());
            }
        }
        if next != self.value {
            self.change.emit(next, cx);
        }
    }

    fn key(&self, key: &str, mut modifiers: Modifiers, cx: &mut App) {
        if modifiers.alt || modifiers.control || modifiers.platform || self.data.len() == 0 {
            return;
        }
        let last = self.data.len() - 1;
        let page = |row: usize, delta: f32| {
            if let Some(layout) = &self.layout {
                layout.page(row, delta)
            } else {
                row.saturating_add_signed((delta / ROW_HEIGHT) as isize)
                    .min(last)
            }
        };
        let cursor = self
            .state
            .read(cx)
            .cursor
            .as_ref()
            .and_then(|(id, col)| self.data.position(id).map(|row| (row, *col)));
        let (mut row, mut col) = cursor.unwrap_or_default();
        let mut select = true;
        match key {
            "home" => row = 0,
            "end" => row = last,
            "up" => row = cursor.map_or(last, |_| row.saturating_sub(1)),
            "down" => row = cursor.map_or(0, |_| (row + 1).min(last)),
            "pageup" => row = cursor.map_or(last, |_| page(row, -self.height)),
            "pagedown" => row = cursor.map_or(0, |_| page(row, self.height)),
            "space" => modifiers.control = !modifiers.shift,
            "left" | "right" => {
                select = false;
                col = if key == "left" {
                    col.saturating_sub(1)
                } else {
                    (col + 1).min(self.headers.len() - 1)
                };
            }
            "enter" if self.edit.is_some() && !modifiers.shift => {
                self.begin(row, col, cx);
                select = false;
            }
            _ => return,
        }
        cx.stop_propagation();
        let reason = if cursor.is_some_and(|(old, _)| old == row) {
            Reveal::KeepVisible
        } else {
            Reveal::EnterRow
        };
        self.navigate(row, col, reason, cx);
        if select {
            self.select(row, modifiers, cx);
        }
    }

    fn viewport_content(self: &Rc<Self>, label: String, cx: &App) -> View {
        let count = self.headers.len();
        if count <= DIRECT_COLUMNS {
            return self.table(
                label,
                Band {
                    columns: 0..count,
                    width: None,
                },
                cx,
            );
        }
        let frame = self.clone();
        // Reserve the full scroll extent, then resolve the band during this
        // frame's prepaint, after resize and scroll clamping (not last frame).
        canvas(
            move |bounds, w, cx| {
                let band = Band::clipped(count, bounds, w.content_mask().bounds);
                let mut table = frame.table(label, band, cx);
                table.prepaint_as_root(bounds.origin, bounds.size.into(), w, cx);
                table
            },
            |_, mut table, w, cx| table.paint(w, cx),
        )
        .w_full()
        .min_w(px(self.width * count as f32))
        .h(px(ROW_HEIGHT + self.height))
        .flex_shrink_0()
        .into_any_element()
    }

    fn table(self: &Rc<Self>, label: String, band: Band, cx: &App) -> View {
        let header = band
            .row(TableRow::new("header", 1))
            .bg(rgb(self.colors.subtle))
            .text_color(rgb(if self.disabled {
                self.colors.disabled
            } else {
                self.colors.muted
            }))
            .children(band.columns.clone().map(|i| {
                let text = SharedString::from(self.headers[i].as_str());
                cell(TableHead::new(i, i + 1).aria_label(text.clone()), text)
                    .when_some(band.width, |head, width| head.flex_none().w(width))
            }));
        let body = self.body(band, cx);
        super::viewport::table_root("grid", label, self.data.len(), self.headers.len())
            .w_full()
            .min_w(px(self.width * self.headers.len() as f32))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(header)
            .child(body)
            .a11y_disabled(self.disabled)
            .into_any_element()
    }

    fn body(self: &Rc<Self>, band: Band, cx: &App) -> View {
        let rows = self.clone();
        let vertical = &self.state.read(cx).vertical;
        if let Some(layout) = &self.layout {
            return layout.body(rows, band, vertical.0.borrow().base_handle.clone());
        }
        let mut body = fixed_rows("body", self.data.len(), ROW_HEIGHT, move |range, w, cx| {
            let focused = rows.state.read(cx).focus.is_focused(w);
            range
                .map(|index| rows.item(index, &band, None, focused, cx))
                .collect()
        })
        .track_scroll(vertical)
        .w_full()
        .h(px(self.height))
        .flex_shrink_0();
        // GPUI otherwise applies an orthogonal wheel delta to both scrollers.
        body.style().restrict_scroll_to_axis = Some(true);
        body.into_any_element()
    }

    fn item(
        self: &Rc<Self>,
        index: usize,
        band: &Band,
        height: Option<Pixels>,
        focused: bool,
        cx: &App,
    ) -> View {
        let row = self.data.row(index);
        let selected = self.value.contains(&row.id);
        let cursor = self
            .state
            .read(cx)
            .cursor
            .as_ref()
            .filter(|(id, _)| id == &row.id)
            .map(|(_, col)| *col);
        let colors = self.colors;
        let cells = band.columns.clone().map(|column| {
            let raw = row.cells.get(column).map(String::as_str);
            let text = SharedString::from(raw.unwrap_or_default());
            let custom = self.renderer.as_ref().and_then(|render| {
                (render.0)(Cell {
                    row,
                    column,
                    header: &self.headers[column],
                    text: raw,
                    selected,
                    disabled: self.disabled,
                    current: cursor == Some(column),
                    theme: colors,
                })
            });
            let frame = self.clone();
            let node = TableCell::new(column, column + 1).aria_label(text.clone());
            let cell = match custom {
                Some(view) => cell_box(node).overflow_hidden().child(view),
                None => cell(node, text),
            }
            .when_some(band.width, |cell, width| cell.flex_none().w(width));
            if self.disabled {
                return cell;
            }
            cell.cursor_pointer()
                .when(cursor == Some(column), |cell| {
                    cell.when(focused, |cell| cell.aria_active_descendant())
                        .border_1()
                        .border_color(rgb(if selected {
                            colors.on_accent
                        } else {
                            colors.ring_color
                        }))
                })
                .on_click(move |event, w, cx| {
                    cx.stop_propagation();
                    frame.state.read(cx).focus.clone().focus(w, cx);
                    frame.navigate(index, column, Reveal::KeepVisible, cx);
                    if event.click_count() == 2 && frame.edit.is_some() {
                        frame.begin(index, column, cx);
                    } else {
                        frame.select(index, event.modifiers(), cx);
                    }
                })
        });
        band.row(TableRow::new(SharedString::from(row.id.clone()), index + 2))
            .when_some(height, |row, height| row.h(height))
            .aria_selected(selected)
            .bg(rgb(if selected && self.disabled {
                colors.disabled_surface
            } else if selected {
                colors.accent
            } else {
                colors.surface
            }))
            .text_color(rgb(if self.disabled {
                colors.disabled
            } else if selected {
                colors.on_accent
            } else {
                colors.ink
            }))
            .when(!self.disabled && !selected, |row| {
                row.hover(|style| style.bg(rgb(colors.subtle_hover)))
            })
            .children(cells)
            .into_any_element()
    }
}

fn cell<T: Styled + ParentElement>(node: T, text: SharedString) -> T {
    cell_box(node).child(div().min_w_0().truncate().child(text))
}

fn cell_box<T: Styled>(node: T) -> T {
    node.flex_1()
        .min_w_0()
        .h_full()
        .px(px(10.))
        .flex()
        .items_center()
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let colors = Theme::current();
    let diagnostic = |message: String| {
        div()
            .text_color(rgb(colors.danger))
            .child(message)
            .into_any_element()
    };
    let data = match props.rows.0 {
        Err(message) => return diagnostic(message),
        Ok(data) => data,
    };
    if props.headers.is_empty() {
        return diagnostic("Rui: DataGrid requires at least one header".into());
    }
    let state = scope.native_state(0, |_, cx| State {
        cursor: None,
        pending: None,
        anchor: None,
        focus: cx.focus_handle().tab_stop(true),
        horizontal: ScrollHandle::new(),
        vertical: UniformListScrollHandle::new(),
        layout: None,
        draft: None,
        return_focus: false,
    });
    let mut frame = Frame {
        state,
        disabled: props.disabled,
        data,
        headers: props.headers,
        renderer: props.cell_renderer,
        layout: None,
        width: if props.column_width.is_finite() {
            props.column_width.clamp(64., 4096.)
        } else {
            WIDTH
        },
        height: body_height(props.height),
        colors,
        value: props.value,
        change: props.on_change,
        edit: props.on_edit.filter(|_| !props.disabled),
    };
    frame.sync(scope, &props.row_heights);
    let frame = Rc::new(frame);
    let editor = frame.editor(scope);
    let id = scope.click_id(0);
    scope.with_context(|_, cx| {
        let table = frame.viewport_content(props.label, cx);
        let state = frame.state.read(cx);
        let keys = frame.clone();
        let viewport = div()
            .id(id)
            // GPUI only forwards the active cell through a focus owner with an AX node.
            .role(Role::Group)
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .when(props.disabled, |node| {
                crate::choice::inert(node, colors.disabled)
            })
            .when(!props.disabled, |node| {
                node.track_focus(&state.focus)
                    .tab_index(0)
                    .focus_visible(theme::ring)
                    // A surrounding Dialog binds Enter to Confirm before raw key dispatch.
                    .when(frame.edit.is_some() && frame.data.len() > 0, |node| {
                        let edit = frame.clone();
                        node.on_action(move |action: &Confirm, _, cx| {
                            if action.secondary {
                                cx.propagate();
                            } else {
                                edit.key("enter", Modifiers::none(), cx);
                            }
                        })
                    })
                    .on_key_down(move |event, _, cx| {
                        if !event.prefer_character_input {
                            keys.key(&event.keystroke.key, event.keystroke.modifiers, cx);
                        }
                    })
            })
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&state.horizontal)
            .child(table);
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .flex_shrink_0()
            .text_size(px(14.))
            .bg(rgb(colors.surface))
            .text_color(rgb(colors.ink))
            .child(viewport)
            .children(editor)
            .into_any_element()
    })
}
