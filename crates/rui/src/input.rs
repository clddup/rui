//! Keep the native editor (selection, undo, focus and IME) alive across renders.
use super::{Callback, Scope};
use crate::elements::input::Props;
use gpui::{AnyElement, Entity, Focusable, SharedString, Subscription, prelude::*};
use gpui_base::A11yDisabledExt as _;
use gpui_base::input::{
    Input, InputAccessibility, InputBaseState, InputEvent, InputMode, InputModeKind, InputState,
    Textarea, TextareaMode, TextareaState,
};
use std::borrow::Cow;

// Match InputState's single-line normalization before comparing model and
// editor values. Calling set_value on every render resets selection and undo.
fn single_line(value: &str) -> Cow<'_, str> {
    const BREAKS: [char; 3] = ['\r', '\n', '\t'];
    if value.contains(BREAKS) {
        Cow::Owned(value.replace(BREAKS, ""))
    } else {
        Cow::Borrowed(value)
    }
}

pub(crate) trait Mode: InputModeKind {
    const ROLE: gpui::Role;
    const KEY: &'static str;
    fn create(w: &mut gpui::Window, cx: &mut Context<InputBaseState<Self>>)
    -> InputBaseState<Self>;
    fn element(editor: &Entity<InputBaseState<Self>>) -> AnyElement;
    fn normalize(value: &str) -> Cow<'_, str>;
}

impl Mode for InputMode {
    const ROLE: gpui::Role = gpui::Role::TextInput;
    const KEY: &'static str = "input";
    fn create(w: &mut gpui::Window, cx: &mut Context<InputState>) -> InputState {
        InputState::new(w, cx)
    }
    fn element(editor: &Entity<InputState>) -> AnyElement {
        Input::new(editor).into_any_element()
    }
    fn normalize(value: &str) -> Cow<'_, str> {
        single_line(value)
    }
}

impl Mode for TextareaMode {
    const ROLE: gpui::Role = gpui::Role::MultilineTextInput;
    const KEY: &'static str = "textarea";
    fn create(w: &mut gpui::Window, cx: &mut Context<TextareaState>) -> TextareaState {
        TextareaState::new(w, cx)
    }
    fn element(editor: &Entity<TextareaState>) -> AnyElement {
        Textarea::new(editor).into_any_element()
    }
    fn normalize(value: &str) -> Cow<'_, str> {
        if value.contains('\r') {
            Cow::Owned(value.replace("\r\n", "\n").replace('\r', "\n"))
        } else {
            Cow::Borrowed(value)
        }
    }
}

fn accessibility<M: Mode>(label: Option<&str>, placeholder: &str) -> InputAccessibility {
    let hint = (!placeholder.trim().is_empty()).then(|| SharedString::from(placeholder.to_owned()));
    let name = label
        .filter(|s| !s.trim().is_empty())
        .map(|s| SharedString::from(s.to_owned()));
    InputAccessibility::new(Some(M::ROLE))
        .with_label(name.or_else(|| hint.clone()))
        .with_placeholder(hint)
}

struct Field<M: Mode> {
    editor: Entity<InputBaseState<M>>,
    label: Option<String>,
    placeholder: String,
    model: String,
    pending_external: bool,
    restrictions: (bool, bool),
    edit: Option<Callback<String>>,
    submit: Option<Callback>,
    _subscriptions: [Subscription; 2],
}

impl Scope<'_> {
    pub(crate) fn input<M: Mode>(&mut self, site: usize, props: Props) -> AnyElement {
        let editor = self.editor::<M>(site, &props);
        let node = props.style.apply(gpui::div());
        let state = editor.read(self.cx);
        if props.disabled.unwrap_or_default() {
            // The base editor installs a tab stop and focus action even when
            // disabled. Keep the entity, but expose only an inert value here.
            let value = state.value().to_string();
            let hint = props.placeholder.unwrap_or_default();
            let label = props
                .label
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| hint.clone());
            return node
                .id(self.click_id(site))
                .role(M::ROLE)
                .aria_label(label)
                .aria_value(value.clone())
                .capture_any_mouse_down(|e, w, cx| {
                    if e.button == gpui::MouseButton::Left {
                        w.prevent_default();
                        cx.stop_propagation();
                    }
                })
                .child(
                    gpui::div()
                        .when(state.is_single_line(), |el| {
                            el.flex().items_center().whitespace_nowrap()
                        })
                        .h_full()
                        .overflow_hidden()
                        .child(if value.is_empty() { hint } else { value }),
                )
                .a11y_disabled(true)
                .into_any_element();
        }
        node.track_focus(&state.focus_handle(self.cx))
            .child(M::element(&editor))
            .into_any_element()
    }

    fn editor<M: Mode>(&mut self, site: usize, props: &Props) -> Entity<InputBaseState<M>> {
        let label = &props.label;
        let placeholder = props.placeholder.as_deref().unwrap_or_default();
        let disabled = props.disabled.unwrap_or_default();
        let readonly = props.readonly.unwrap_or_default();
        let normalized = M::normalize(&props.value);
        let value = normalized.as_ref();
        let id = SharedString::from(format!("{}/{}/{site}", self.path, M::KEY));
        let field =
            self.window
                .use_keyed_state(id, self.cx, |window, cx: &mut Context<Field<M>>| {
                    let editor = cx.new(|cx| {
                        let mut state = M::create(window, cx)
                            .default_value(value.to_owned())
                            .placeholder(placeholder.to_owned());
                        state.set_accessibility(accessibility::<M>(label.as_deref(), placeholder));
                        state
                    });
                    let events = cx.subscribe(&editor, |field, editor, event: &InputEvent, cx| {
                        let input = editor.read(cx);
                        if !input.is_editable() || input.is_composing() || field.pending_external {
                            return;
                        }
                        match event {
                            InputEvent::Change => {
                                let text = input.value();
                                let value = M::normalize(&text).into_owned();
                                // A submitted newline can produce a no-op Change before the
                                // next render. Never replay that value over a parent reset.
                                if field.model == value {
                                    return;
                                }
                                field.model.clone_from(&value);
                                if let Some(edit) = &field.edit {
                                    edit.emit(value, cx);
                                }
                            }
                            InputEvent::PressEnter { secondary, .. }
                                if *secondary || input.is_single_line() =>
                            {
                                if let Some(submit) = &field.submit {
                                    submit.emit((), cx);
                                }
                            }
                            _ => {}
                        }
                    });
                    // A cancelled composition can end without a Change event.
                    let composition = cx.observe(&editor, |field, editor, cx| {
                        if field.pending_external && !editor.read(cx).is_composing() {
                            cx.notify();
                        }
                    });
                    Field {
                        editor,
                        label: label.clone(),
                        placeholder: placeholder.into(),
                        model: value.into(),
                        pending_external: false,
                        restrictions: (false, false),
                        edit: None,
                        submit: None,
                        _subscriptions: [events, composition],
                    }
                });
        field.update(self.cx, |field, cx| {
            field.edit = Some(props.on_input.clone());
            field.submit = props.on_submit.clone();
            if field.restrictions != (disabled, readonly) {
                field.restrictions = (disabled, readonly);
                field.editor.update(cx, |editor, cx| {
                    // A pending preedit cannot complete after editing is locked.
                    // Restore the latest model silently, including any pending reset.
                    if (disabled || readonly) && editor.is_composing() {
                        editor.set_value(value.to_owned(), self.window, cx);
                    }
                    editor.set_readonly(readonly, cx);
                    editor.set_disabled(disabled, cx);
                    if disabled && editor.focus_handle(cx).is_focused(self.window) {
                        self.window.blur(cx);
                    }
                });
            }
            let hint_changed = field.placeholder != placeholder;
            if hint_changed || &field.label != label {
                field.editor.update(cx, |editor, cx| {
                    editor.set_accessibility(accessibility::<M>(label.as_deref(), placeholder));
                    if hint_changed {
                        editor.set_placeholder(placeholder.to_owned(), self.window, cx);
                    }
                    cx.notify();
                });
                field.label.clone_from(label);
                placeholder.clone_into(&mut field.placeholder);
            }
            if field.editor.read(cx).is_composing() {
                // Defer external clears until the native input method has finished.
                field.pending_external = field.model != value;
            } else {
                field.pending_external = false;
                value.clone_into(&mut field.model);
                if field.editor.read(cx).value().as_ref() != value {
                    field.editor.update(cx, |editor, cx| {
                        editor.set_value(value.to_owned(), self.window, cx)
                    });
                }
            }
            field.editor.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{EntityInputHandler, TestAppContext};
    use std::rc::Rc;

    type Host = Fixture<InputMode>;

    struct Fixture<M: Mode> {
        model: String,
        changes: Vec<String>,
        reject: bool,
        disabled: bool,
        readonly: bool,
        editor: Option<Entity<InputBaseState<M>>>,
    }

    impl<M: Mode> Default for Fixture<M> {
        fn default() -> Self {
            Self {
                model: String::new(),
                changes: Vec::new(),
                reject: false,
                disabled: false,
                readonly: false,
                editor: None,
            }
        }
    }

    impl<M: Mode> Render for Fixture<M> {
        fn render(
            &mut self,
            window: &mut gpui::Window,
            cx: &mut Context<Self>,
        ) -> impl IntoElement {
            let owner = cx.weak_entity();
            let edit = Callback(Rc::new(move |value: String, cx| {
                owner
                    .update(cx, |host, cx| {
                        if !host.reject {
                            host.model.clone_from(&value);
                        }
                        host.changes.push(value);
                        cx.notify();
                    })
                    .unwrap();
            }));
            let editor = Scope {
                window,
                cx,
                path: "host",
            }
            .editor::<M>(
                0,
                &Props {
                    style: Default::default(),
                    value: self.model.clone(),
                    label: None,
                    placeholder: None,
                    disabled: Some(self.disabled),
                    readonly: Some(self.readonly),
                    on_input: edit,
                    on_submit: None,
                },
            );
            self.editor = Some(editor.clone());
            M::element(&editor)
        }
    }

    #[test]
    fn textarea_normalizes_line_endings_and_restores_declined_edits() {
        let mut app = TestAppContext::single();
        app.update(gpui_base::init);
        let (host, cx) = app.add_window_view(|_, _| Fixture::<TextareaMode> {
            model: "a\r\nb\t中\rc".into(),
            reject: true,
            ..Fixture::default()
        });
        let editor = cx.update(|_, cx| host.read(cx).editor.clone().unwrap());
        cx.update(|w, cx| {
            assert_eq!(editor.read(cx).value().as_ref(), "a\nb\t中\nc");
            editor.update(cx, |input, cx| input.replace_all("X\r\nY", w, cx));
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(host.read(cx).changes, ["X\nY"]);
            assert_eq!(editor.read(cx).value().as_ref(), "a\nb\t中\nc");
        });
    }

    #[test]
    fn single_line_normalization_preserves_the_caret_on_parent_render() {
        let mut app = TestAppContext::single();
        app.update(gpui_base::init);
        let (host, cx) = app.add_window_view(|_, _| Host {
            model: "a\r\n\tb".into(),
            ..Host::default()
        });
        let editor = cx.update(|_, cx| host.read(cx).editor.clone().unwrap());
        cx.update(|_, cx| {
            assert_eq!(editor.read(cx).value().as_ref(), "ab");
            editor.update(cx, |input, cx| input.set_selected_range(1..1, cx));
            host.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(host.read(cx).changes.is_empty());
            editor.update(cx, |input, cx| {
                input.replace_text_in_range(None, "X", window, cx);
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| assert_eq!(host.read(cx).changes, ["aXb"]));
    }

    #[test]
    fn editing_locks_keep_identity_and_cancel_preedit_before_external_reset() {
        assert_locks::<InputMode>();
        assert_locks::<TextareaMode>();
    }

    fn assert_locks<M: Mode>() {
        for disabled in [false, true] {
            let mut app = TestAppContext::single();
            app.update(gpui_base::init);
            let (host, cx) = app.add_window_view(|_, _| Fixture::<M> {
                model: "abc".into(),
                ..Fixture::default()
            });
            let editor = cx.update(|_, cx| host.read(cx).editor.clone().unwrap());
            let set_lock = |cx: &mut gpui::VisualTestContext, locked| {
                cx.update(|_, cx| {
                    host.update(cx, |host, cx| {
                        host.disabled = disabled && locked;
                        host.readonly = !disabled && locked;
                        cx.notify();
                    })
                });
                cx.run_until_parked();
            };
            cx.update(|_, cx| editor.update(cx, |input, cx| input.set_selected_range(1..2, cx)));
            set_lock(cx, true);
            cx.update(|w, cx| {
                let input = editor.read(cx);
                assert!(!input.is_editable());
                assert_eq!(input.selected_range(), 1..2);
                editor.update(cx, |input, cx| {
                    input.replace_text_in_range(None, "ignored", w, cx)
                });
                assert_eq!(editor.read(cx).value().as_ref(), "abc");
            });
            set_lock(cx, false);
            cx.update(|w, cx| {
                assert_eq!(editor.read(cx).selected_range(), 1..2);
                editor.update(cx, |input, cx| {
                    input.replace_and_mark_text_in_range(None, "ni", None, w, cx)
                });
                assert!(editor.read(cx).is_composing());
                host.update(cx, |host, cx| {
                    host.model.clear();
                    cx.notify();
                });
            });
            cx.run_until_parked();
            set_lock(cx, true);
            cx.update(|_, cx| {
                assert!(!editor.read(cx).is_composing());
                assert!(editor.read(cx).value().is_empty());
                host.update(cx, |host, cx| {
                    host.model = "parent".into();
                    cx.notify();
                });
            });
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert_eq!(editor.read(cx).value().as_ref(), "parent");
                assert_eq!(host.read(cx).editor.as_ref(), Some(&editor));
                assert!(host.read(cx).changes.is_empty());
            });
        }
    }

    #[test]
    fn rejected_whole_text_replacement_restores_the_controlled_value() {
        let mut app = TestAppContext::single();
        app.update(gpui_base::init);
        let (host, cx) = app.add_window_view(|_, _| Host {
            model: "kept".into(),
            reject: true,
            ..Host::default()
        });
        let editor = cx.update(|_, cx| host.read(cx).editor.clone().unwrap());
        cx.update(|window, cx| {
            editor.update(cx, |input, cx| input.replace_all("ignored", window, cx));
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(host.read(cx).changes, ["ignored"]);
            assert_eq!(editor.read(cx).value().as_ref(), "kept");
        });
    }

    #[test]
    fn whole_text_replacement_reports_once_and_respects_a_pending_reset() {
        let mut app = TestAppContext::single();
        app.update(gpui_base::init);
        let (host, cx) = app.add_window_view(|_, _| Host::default());
        let editor = cx.update(|_, cx| host.read(cx).editor.clone().unwrap());
        // The native accessibility SetValue action uses replace_all.
        cx.update(|window, cx| {
            editor.update(cx, |input, cx| input.replace_all("a\nb", window, cx));
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert_eq!(host.read(cx).changes, ["ab"]);
            editor.update(cx, |input, cx| {
                input.replace_and_mark_text_in_range(None, "ni", None, window, cx);
            });
            host.update(cx, |host, cx| {
                host.model.clear();
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(editor.read(cx).is_composing());
            editor.update(cx, |input, cx| input.replace_all("stale", window, cx));
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(host.read(cx).changes, ["ab"]);
            assert!(editor.read(cx).value().is_empty());
        });
    }

    #[test]
    fn composition_survives_render_and_defers_external_clear() {
        let mut app = TestAppContext::single();
        app.update(gpui_base::init);
        let (host, cx) = app.add_window_view(|_, _| Host::default());
        let editor = cx.update(|_, cx| host.read(cx).editor.clone().unwrap());
        cx.update(|window, cx| {
            editor.update(cx, |input, cx| {
                input.replace_and_mark_text_in_range(None, "ni", None, window, cx);
            });
            host.update(cx, |_, cx| cx.notify());
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(host.read(cx).changes.is_empty());
            assert!(editor.read(cx).is_composing());
            assert_eq!(editor.read(cx).value().as_ref(), "ni");
            editor.update(cx, |input, cx| {
                input.replace_text_in_range(None, "你", window, cx)
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert_eq!(host.read(cx).changes, ["你"]);
            editor.update(cx, |input, cx| {
                input.replace_and_mark_text_in_range(None, "hao", None, window, cx);
            });
            host.update(cx, |host, cx| {
                host.model.clear();
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(editor.read(cx).is_composing());
            assert_eq!(editor.read(cx).value().as_ref(), "你hao");
            editor.update(cx, |input, cx| {
                input.replace_text_in_range(None, "好", window, cx)
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(host.read(cx).changes, ["你"]);
            assert!(host.read(cx).model.is_empty());
            assert!(editor.read(cx).value().is_empty());
        });
    }
}
