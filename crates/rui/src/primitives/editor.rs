//! Single-line editing, with optional typed chrome and IME-safe actions.
use crate::{
    Callback, Children, Part, Styles,
    elements::input,
    native::{Scope, View},
};
use gpui::{AnyWindowHandle, App, Focusable, WeakEntity, Window, div, prelude::*, px};
use gpui_base::input::{Escape, InputState};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

type Target = (AnyWindowHandle, WeakEntity<InputState>);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorStatus {
    pub focused: bool,
    pub composing: bool,
    pub editable: bool,
    /// UTF-8 byte offsets. A collapsed selection is the current caret.
    pub selection: (usize, usize),
    pub reversed: bool,
}

/// One handle per editor. Retaining it never keeps a window or editor alive.
#[derive(Clone, Default)]
pub struct EditorHandle(Rc<RefCell<Weak<Target>>>);

// The mount, not a caller holding an old handle, owns the binding. Replacing
// the handle revokes pending requests even when the input entity survives.
#[derive(Default)]
struct Session {
    local: EditorHandle,
    binding: Option<(EditorHandle, Rc<Target>)>,
}

impl Session {
    fn bind(&mut self, handle: Option<EditorHandle>, target: Option<Target>) -> EditorHandle {
        let handle = handle.unwrap_or_else(|| self.local.clone());
        if let Some(target) = target {
            if let Some((previous, current)) = &self.binding
                && Rc::ptr_eq(&previous.0, &handle.0)
                && current.0.window_id() == target.0.window_id()
                && current.1.entity_id() == target.1.entity_id()
            {
                return handle;
            }
            let target = Rc::new(target);
            *handle.0.borrow_mut() = Rc::downgrade(&target);
            self.binding = Some((handle.clone(), target));
        } else {
            self.binding = None;
        }
        handle
    }
}

impl EditorHandle {
    /// Request focus from a State method; stale and disabled handles are inert.
    pub fn focus<S: 'static>(&self) -> crate::Task<S> {
        let target = self.0.borrow().clone();
        crate::Task::defer_for_window(move |origin, cx| {
            if let Some(target) = target.upgrade()
                && origin == Some(target.0)
            {
                let (window, weak) = &*target;
                let _ = window.update(cx, |_, w, cx| {
                    if let Some(input) = weak.upgrade() {
                        let state = input.read(cx);
                        let handle = state.focus_handle(cx);
                        if super::modal::can_focus(&handle, w, cx) {
                            handle.focus(w, cx);
                        }
                    }
                });
            }
        })
    }

    /// Read the live input session after the handler releases State. A hidden,
    /// disabled or unmounted target yields None. The reply is weakly bound.
    pub fn inspect<S: 'static, R: Into<crate::Task<S>> + 'static>(
        &self,
        receive: fn(&mut S, Option<EditorStatus>) -> R,
    ) -> crate::Task<S> {
        let target = self.0.borrow().clone();
        crate::Task::with_callback(receive, move |reply| {
            crate::Task::defer_for_window(move |origin, cx| {
                let status = target
                    .upgrade()
                    .filter(|t| origin == Some(t.0))
                    .and_then(|target| {
                        let (window, weak) = &*target;
                        window
                            .update(cx, |_, w, cx| {
                                let input = weak.upgrade()?;
                                let state = input.read(cx);
                                let handle = state.focus_handle(cx);
                                handle.is_rendered(w).then(|| EditorStatus {
                                    focused: handle.is_focused(w),
                                    composing: state.is_composing(),
                                    editable: state.is_editable(),
                                    selection: {
                                        let range = state.selected_range();
                                        (range.start, range.end)
                                    },
                                    reversed: state.is_selection_reversed(),
                                })
                            })
                            .ok()
                            .flatten()
                    });
                reply.emit(status, cx);
            })
        })
    }

    pub(super) fn activate(
        &self,
        w: &mut Window,
        cx: &mut App,
        action: &Callback,
        restore: bool,
    ) -> bool {
        let Some(target) = self.0.borrow().upgrade() else {
            return false;
        };
        let (window, weak) = &*target;
        let Some(input) = weak.upgrade() else {
            return false;
        };
        let state = input.read(cx);
        let handle = state.focus_handle(cx);
        if window.window_id() != w.window_handle().window_id()
            || !super::modal::can_focus(&handle, w, cx)
            || !state.is_editable()
            || state.is_composing()
            || (!restore && !handle.is_focused(w))
        {
            return false;
        }
        if restore {
            handle.focus(w, cx);
        }
        action.emit((), cx);
        true
    }
}

pub struct EditorContent {
    pub handle: EditorHandle,
    pub focused: bool,
    pub children: Children,
}

pub mod field {
    use super::*;
    pub use crate::native::builder_props as Props;
    #[derive(typed_builder::TypedBuilder)]
    #[builder(build_method(name = finish_props))]
    pub struct Props {
        pub label: String,
        pub value: String,
        pub on_input: Callback<String>,
        #[builder(default)]
        pub select_on_focus: bool,
        #[builder(default, setter(into))]
        pub on_press: Option<Callback>,
        #[builder(default, setter(into))]
        pub handle: Option<EditorHandle>,
        #[builder(default)]
        pub placeholder: String,
        #[builder(default, setter(into))]
        pub placeholder_color: Option<u32>,
        #[builder(default)]
        pub disabled: bool,
        #[builder(default)]
        pub readonly: bool,
        #[builder(default, setter(into))]
        pub on_submit: Option<Callback>,
        #[builder(default, setter(into))]
        pub on_escape: Option<Callback>,
        #[builder(default = true)]
        pub escape_enabled: bool,
        #[builder(default)]
        pub keys: &'static [&'static str],
        #[builder(default, setter(into))]
        pub on_key: Option<Callback<String>>,
        #[builder(default, setter(into))]
        pub on_blur: Option<Callback>,
        #[builder(default, setter(into))]
        pub frame: Option<Part<EditorContent>>,
    }

    pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
        let (view, editor) = scope.single_line_editor(
            0,
            input::Props {
                label: Some(p.label),
                value: p.value,
                placeholder: Some(p.placeholder),
                placeholder_color: p.placeholder_color,
                disabled: Some(p.disabled),
                readonly: Some(p.readonly),
                on_input: p.on_input,
                on_submit: p.on_submit,
                style: Styles::default().native(|n| {
                    n.w_full()
                        .min_w_0()
                        .h(px(24.))
                        .px(px(8.))
                        .text_size(px(14.))
                }),
            },
            p.on_blur.unwrap_or_else(|| Callback::new(|_| {})),
        );
        let (target, focused) = scope.with_context(|w, cx| {
            let target = editor.as_ref().map(|e| (w.window_handle(), e.downgrade()));
            (
                target,
                editor.is_some_and(|e| e.read(cx).focus_handle(cx).is_focused(w)),
            )
        });
        let select = p.select_on_focus && focused && !p.readonly && !p.disabled;
        let (_, changed) = scope.native_slot(
            3,
            |_, _| false,
            |previous| std::mem::replace(previous, select) != select,
        );
        if select
            && changed
            && let Some((_, weak)) = &target
            && let Some(input) = weak.upgrade()
        {
            scope.with_context(|w, cx| {
                input.update(cx, |i, cx| {
                    if !i.is_composing() {
                        i.select_all(w, cx)
                    }
                })
            });
        }
        let (_, handle) =
            scope.native_slot(2, |_, _| Session::default(), |s| s.bind(p.handle, target));
        let view = if let Some(frame) = p.frame {
            let mut children = Children::default();
            children.push(view);
            frame.build(
                scope,
                1,
                EditorContent {
                    handle: handle.clone(),
                    focused,
                    children,
                },
            )
        } else {
            view
        };
        let view = if let Some(press) = p.on_press.filter(|_| !p.disabled && !p.readonly) {
            let target = handle.clone();
            div()
                .w_full()
                .min_w_0()
                .child(view)
                .on_mouse_down(gpui::MouseButton::Left, move |_, w, cx| {
                    target.activate(w, cx, &press, true);
                })
                .on_action(|_: &gpui_base::input::Enter, _, cx| cx.stop_propagation())
                .into_any_element()
        } else {
            view
        };
        let view = if let Some(key) = p.on_key.filter(|_| !p.disabled && !p.readonly) {
            let target = handle.clone();
            div()
                .w_full()
                .min_w_0()
                .child(view)
                .capture_key_down(move |event, w, cx| {
                    let k = &event.keystroke;
                    if !event.prefer_character_input
                        && !k.modifiers.modified()
                        && p.keys.contains(&k.key.as_str())
                    {
                        let name = k.key.clone();
                        if target.activate(w, cx, &key.map_input(move |()| name.clone()), false) {
                            w.prevent_default();
                            cx.stop_propagation();
                        }
                    }
                })
                .into_any_element()
        } else {
            view
        };
        if let Some(action) = p.on_escape.filter(|_| p.escape_enabled) {
            div()
                .w_full()
                .min_w_0()
                .child(view)
                .on_action(move |_: &Escape, w, cx| {
                    if !handle.activate(w, cx, &action, false) {
                        cx.propagate();
                    }
                })
                .into_any_element()
        } else {
            view
        }
    }
}
