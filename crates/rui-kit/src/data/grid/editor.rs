//! Keep one editor outside the virtual rows: measurement can render a row
//! more than once, and scrolling must not unmount an in-progress composition.
use super::{Edit, Frame, State, line};
use gpui_base::input::{Enter, Escape};
use rui::{
    Styles,
    elements::input,
    native::{
        Scope, View, callback,
        gpui::{App, FocusHandle, Focusable, div, prelude::*, px, relative, rgb},
    },
};

pub(super) struct Draft {
    edit: Edit,
    original: String,
    headers: Vec<String>,
    pub(super) focus: Option<FocusHandle>,
}

impl Frame {
    pub(super) fn begin(&self, row: usize, column: usize, cx: &mut App) {
        let row = self.data.row(row);
        let Some(value) = row.cells.get(column) else {
            return;
        };
        self.state.update(cx, |s, cx| {
            s.draft = Some(Draft {
                edit: Edit {
                    id: row.id.clone(),
                    column,
                    value: value.clone(),
                },
                original: value.clone(),
                headers: self.headers.clone(),
                focus: None,
            });
            cx.notify();
        });
    }

    pub(super) fn valid(&self, draft: &Draft) -> bool {
        self.edit.is_some()
            && draft.headers == self.headers
            && self
                .data
                .position(&draft.edit.id)
                .and_then(|row| self.data.row(row).cells.get(draft.edit.column))
                == Some(&draft.original)
    }

    pub(super) fn editor(&self, scope: &mut Scope<'_>) -> Option<View> {
        let (label, value, focus) = scope.with_context(|_, cx| {
            let draft = self.state.read(cx).draft.as_ref()?;
            let cell = &draft.edit;
            let label = format!("{} · {}", cell.id, self.headers[cell.column]);
            Some((label, cell.value.clone(), draft.focus.is_none()))
        })?;
        let change = self.state.downgrade();
        let submit = self.state.downgrade();
        let blur = self.state.downgrade();
        let handler = self.edit.clone()?;
        let props = input::Props {
            style: Styles::default().native(|node| node.w_full().min_w_0().h(px(24.)).px(px(8.))),
            label: Some(label.clone()),
            value,
            placeholder: None,
            placeholder_color: None,
            readonly: None,
            disabled: None,
            on_input: callback(move |value, cx| {
                let _ = change.update(cx, |s, cx| {
                    if let Some(draft) = &mut s.draft {
                        draft.edit.value = value;
                        cx.notify();
                    }
                });
            }),
            on_submit: Some(callback(move |(), cx| {
                let _ = submit.update(cx, |s, cx| {
                    if let Some(draft) = s.close(true, cx)
                        && draft.edit.value != draft.original
                    {
                        handler.emit(draft.edit, cx);
                    }
                });
            })),
        };
        let (view, input) = scope.single_line_editor(
            1,
            props,
            callback(move |(), cx| {
                let _ = blur.update(cx, |s, cx| {
                    s.close(false, cx);
                });
            }),
        );
        let input = input?;
        if focus {
            scope.with_context(|w, cx| {
                let handle = input.focus_handle(cx);
                self.state.update(cx, |s, _| {
                    if let Some(draft) = &mut s.draft {
                        draft.focus = Some(handle.clone());
                    }
                });
                handle.focus(w, cx);
                input.update(cx, |e, cx| e.select_all(w, cx));
            });
        }
        let state = self.state.clone();
        Some(
            line(div())
                .border_1()
                .border_color(rgb(self.colors.ring_color))
                .child(
                    div()
                        .max_w(relative(0.5))
                        .px(px(6.))
                        .truncate()
                        .child(label),
                )
                .child(div().flex_1().min_w_0().child(view))
                .on_action(|_: &Enter, _, cx| cx.stop_propagation())
                .on_action(move |_: &Escape, _, cx| {
                    if !input.read(cx).is_composing() {
                        state.update(cx, |s, cx| {
                            s.close(true, cx);
                        });
                    }
                    cx.stop_propagation();
                })
                .into_any_element(),
        )
    }
}

impl State {
    fn close(&mut self, return_focus: bool, cx: &mut Context<Self>) -> Option<Draft> {
        let draft = self.draft.take()?;
        self.return_focus = return_focus;
        cx.notify();
        Some(draft)
    }
}
