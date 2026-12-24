//! Virtualized grid with controlled row selection and optional cell editing.
mod editor;

use super::{
    Rows, Snapshot,
    viewport::{DEFAULT_HEIGHT, ROW_HEIGHT, body_height, line},
};
use crate::{Theme, theme};
use gpui_base::{Table, TableCell, TableHead, TableRow};
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{
            App, Entity, FocusHandle, Keystroke, Modifiers, ScrollHandle, ScrollStrategy,
            SharedString, UniformListScrollHandle, div, prelude::*, px, rgb, uniform_list,
        },
    },
};
use std::{collections::BTreeSet, rc::Rc};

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

#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub rows: Rows,
    pub headers: Vec<String>,
    #[builder(default)]
    pub label: String,
    /// Minimum width of each equal column, in logical pixels.
    #[builder(default = WIDTH)]
    pub column_width: f32,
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
    anchor: Option<String>,
    focus: FocusHandle,
    horizontal: ScrollHandle,
    vertical: UniformListScrollHandle,
    draft: Option<editor::Draft>,
    return_focus: bool,
}

struct Frame {
    state: Entity<State>,
    data: Snapshot,
    headers: Vec<String>,
    width: f32,
    height: f32,
    colors: Theme,
    value: BTreeSet<String>,
    change: Callback<BTreeSet<String>>,
    edit: Option<Callback<Edit>>,
}

impl Frame {
    fn sync(&self, scope: &mut Scope<'_>) {
        scope.with_context(|w, cx| {
            self.state.update(cx, |s, cx| {
                if let Some((id, col)) = &mut s.cursor {
                    if self.data.position(id).is_none() {
                        s.cursor = None;
                    } else {
                        *col = (*col).min(self.headers.len() - 1);
                    }
                }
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
            });
        });
    }

    fn navigate(&self, row: usize, col: usize, cx: &mut App) {
        self.state.update(cx, |s, cx| {
            s.cursor = Some((self.data.row(row).id.clone(), col));
            s.vertical.scroll_to_item(row, ScrollStrategy::Nearest);
            let mut offset = s.horizontal.offset();
            let visible = s.horizontal.bounds().size.width;
            let left = px(self.width * col as f32);
            let right = left + px(self.width).min(visible);
            offset.x = offset.x.max(-left).min(visible - right);
            s.horizontal.set_offset(offset);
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

    fn key(&self, key: &Keystroke, cx: &mut App) {
        let mut modifiers = key.modifiers;
        if modifiers.alt || modifiers.control || modifiers.platform || self.data.len() == 0 {
            return;
        }
        let last = self.data.len() - 1;
        let page = (self.height / ROW_HEIGHT) as usize;
        let cursor = self
            .state
            .read(cx)
            .cursor
            .as_ref()
            .and_then(|(id, col)| self.data.position(id).map(|row| (row, *col)));
        let (mut row, mut col) = cursor.unwrap_or_default();
        let mut select = true;
        match key.key.as_str() {
            "home" => row = 0,
            "end" => row = last,
            "up" => row = cursor.map_or(last, |_| row.saturating_sub(1)),
            "down" => row = cursor.map_or(0, |_| (row + 1).min(last)),
            "pageup" => row = cursor.map_or(last, |_| row.saturating_sub(page)),
            "pagedown" => row = cursor.map_or(0, |_| (row + page).min(last)),
            "space" => modifiers.control = !modifiers.shift,
            "left" | "right" => {
                select = false;
                col = if key.key == "left" {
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
        self.navigate(row, col, cx);
        if select {
            self.select(row, modifiers, cx);
        }
    }

    fn item(self: &Rc<Self>, index: usize, cx: &App) -> View {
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
        let cells = (0..self.headers.len()).map(|column| {
            let text = SharedString::from(row.cells.get(column).cloned().unwrap_or_default());
            let frame = self.clone();
            cell(
                TableCell::new(column, column + 1).aria_label(text.clone()),
                text,
            )
            .cursor_pointer()
            .when(cursor == Some(column), |cell| {
                cell.aria_active_descendant()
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
                frame.navigate(index, column, cx);
                if event.click_count() == 2 && frame.edit.is_some() {
                    frame.begin(index, column, cx);
                } else {
                    frame.select(index, event.modifiers(), cx);
                }
            })
        });
        line(TableRow::new(SharedString::from(row.id.clone()), index + 2))
            .aria_selected(selected)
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
            .when(!selected, |row| {
                row.hover(|style| style.bg(rgb(colors.subtle_hover)))
            })
            .children(cells)
            .into_any_element()
    }
}

fn cell<T: Styled + ParentElement>(node: T, text: SharedString) -> T {
    node.flex_1()
        .min_w_0()
        .h_full()
        .px(px(10.))
        .flex()
        .items_center()
        .child(div().min_w_0().truncate().child(text))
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
        anchor: None,
        focus: cx.focus_handle().tab_stop(true),
        horizontal: ScrollHandle::new(),
        vertical: UniformListScrollHandle::new(),
        draft: None,
        return_focus: false,
    });
    let frame = Rc::new(Frame {
        state,
        data,
        headers: props.headers,
        width: if props.column_width.is_finite() {
            props.column_width.clamp(64., 4096.)
        } else {
            WIDTH
        },
        height: body_height(props.height),
        colors,
        value: props.value,
        change: props.on_change,
        edit: props.on_edit,
    });
    frame.sync(scope);
    let editor = frame.editor(scope);
    let header = line(TableRow::new("header", 1))
        .bg(rgb(colors.subtle))
        .text_color(rgb(colors.muted))
        .children(frame.headers.iter().enumerate().map(|(i, label)| {
            let text = SharedString::from(label.clone());
            cell(TableHead::new(i, i + 1).aria_label(text.clone()), text)
        }));

    // Scroll the table as a unit on X, and only the virtual body on Y.
    let id = scope.click_id(0);
    scope.with_context(|_, cx| {
        let state = frame.state.read(cx);
        let keys = frame.clone();
        let rows = frame.clone();
        let mut body = uniform_list("body", frame.data.len(), move |range, _, cx| {
            range.map(|index| rows.item(index, cx)).collect()
        })
        .track_scroll(&state.vertical)
        .w_full()
        .h(px(frame.height))
        .flex_shrink_0();
        // GPUI otherwise applies an orthogonal wheel delta to both scrollers.
        body.style().restrict_scroll_to_axis = Some(true);
        let table = Table::new("grid")
            .when(!props.label.is_empty(), |t| {
                t.accessibility_label(props.label)
            })
            .row_count(frame.data.len() + 1)
            .column_count(frame.headers.len())
            .w_full()
            .min_w(px(frame.width * frame.headers.len() as f32))
            .flex()
            .flex_col()
            .flex_shrink_0()
            .child(header)
            .child(body);
        let viewport = div()
            .id(id)
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .track_focus(&state.focus)
            .tab_index(0)
            .focus_visible(theme::ring)
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&state.horizontal)
            .on_key_down(move |event, _, cx| keys.key(&event.keystroke, cx))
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
