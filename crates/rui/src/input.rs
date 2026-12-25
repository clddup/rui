//! Keep the native editor (selection, undo, focus and IME) alive across renders.
use super::{Callback, Scope};
use crate::elements::input::Props;
use gpui::{AnyElement, Entity, Focusable, SharedString, Subscription, prelude::*};
use gpui_base::A11yDisabledExt as _;
use gpui_base::input::{
    Input, InputAccessibility, InputBaseState, InputEvent, InputMode, InputModeKind, InputState,
    Textarea, TextareaMode, TextareaState,
};

pub(crate) trait Mode: InputModeKind {
    const ROLE: gpui::Role;
    const KEY: &'static str;
    fn create(w: &mut gpui::Window, cx: &mut Context<InputBaseState<Self>>)
    -> InputBaseState<Self>;
    fn element(editor: &Entity<InputBaseState<Self>>) -> AnyElement;
    // Both props and editor changes already own a String. Reuse its storage
    // before comparing values: redundant set_value resets selection and undo.
    fn normalize(value: &mut String);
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
    fn normalize(value: &mut String) {
        value.retain(|ch| !matches!(ch, '\r' | '\n' | '\t'));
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
    fn normalize(value: &mut String) {
        // Compact only the suffix containing CR or CRLF. The write cursor
        // never overtakes the read cursor, and all non-ASCII bytes pass through.
        let Some(first) = value.find('\r') else {
            return;
        };
        let mut bytes = std::mem::take(value).into_bytes();
        let mut read = first;
        let mut write = first;
        while read < bytes.len() {
            let byte = bytes[read];
            read += 1;
            bytes[write] = if byte == b'\r' {
                if bytes.get(read) == Some(&b'\n') {
                    read += 1;
                }
                b'\n'
            } else {
                byte
            };
            write += 1;
        }
        bytes.truncate(write);
        *value = String::from_utf8(bytes).expect("normalizing ASCII line endings preserves UTF-8");
    }
}

fn accessibility<M: Mode>(label: Option<&str>, placeholder: &str) -> InputAccessibility {
    let hint = (!placeholder.trim().is_empty()).then(|| SharedString::from(placeholder));
    let name = label
        .filter(|s| !s.trim().is_empty())
        .map(SharedString::from);
    InputAccessibility::new(Some(M::ROLE))
        .with_label(name.or_else(|| hint.clone()))
        .with_placeholder(hint)
}

struct Field<M: Mode> {
    editor: Entity<InputBaseState<M>>,
    label: Option<String>,
    placeholder: String,
    placeholder_color: Option<u32>,
    model: String,
    pending_external: bool,
    restrictions: (bool, bool),
    edit: Option<Callback<String>>,
    submit: Option<Callback>,
    blur: Option<Callback>,
    _subscriptions: [Subscription; 2],
    _menu_focus: Option<Subscription>,
}

fn editor_node<M: Mode>(
    node: gpui::Div,
    editor: Entity<InputBaseState<M>>,
    cx: &gpui::App,
) -> gpui::Div {
    // Only the editor is a Tab destination. Registering the same stop on
    // both elements makes Shift-Tab return to the editor forever. GPUI clones
    // the shared metadata in track_focus, so restore it after that call.
    let focus = editor.read(cx).focus_handle(cx);
    let tab_stop = focus.tab_stop;
    let wrapper = focus.tab_stop(false);
    let node = node.track_focus(&wrapper);
    wrapper.tab_stop(tab_stop);
    node.child(M::element(&editor))
        .on_key_down(move |event, _, cx| {
            // Modified keys don't carry GPUI's normal IME-in-progress hint.
            // Query the live editor, not the state from the previous frame.
            if crate::command::from_key(event).is_some() && editor.read(cx).is_composing() {
                cx.stop_propagation();
            }
        })
}

impl Scope<'_> {
    pub(crate) fn input<M: Mode>(&mut self, site: usize, props: Props) -> AnyElement {
        self.input_parts::<M>(site, props, None).0
    }

    /// Embed the standard single-line field in a composite native control.
    /// Mount the returned view once: it owns keyboard/IME protection. Disabled
    /// fields still synchronize but expose no interactive editor. Blur is only
    /// delivered for an editable field without a pending composition or reset.
    pub fn single_line_editor(
        &mut self,
        site: usize,
        props: Props,
        on_blur: Callback,
    ) -> (AnyElement, Option<Entity<InputState>>) {
        self.input_parts::<InputMode>(site, props, Some(on_blur))
    }

    fn input_parts<M: Mode>(
        &mut self,
        site: usize,
        mut props: Props,
        blur: Option<Callback>,
    ) -> (AnyElement, Option<Entity<InputBaseState<M>>>) {
        crate::store::require_render();
        let editor = self.editor::<M>(site, &mut props, blur);
        let (node, presentation) = props.style.apply_in(self, site, gpui::div());
        let state = editor.read(self.cx);
        if props.disabled.unwrap_or_default() {
            // The base editor installs a tab stop and focus action even when
            // disabled. Keep the entity, but expose only an inert value here.
            let value = state.value();
            let hint = props.placeholder.unwrap_or_default();
            let label = props
                .label
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| hint.clone());
            return (
                presentation.wrap(
                    node.id(self.click_id(site))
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
                                .when_some(
                                    props.placeholder_color.filter(|_| value.is_empty()),
                                    |el, color| el.text_color(gpui::rgb(color)),
                                )
                                .child(if value.is_empty() { hint.into() } else { value }),
                        )
                        .a11y_disabled(true),
                ),
                None,
            );
        }
        // GPUI 0.3 replays cloned focus handles with shared tab_stop metadata.
        // The wrapper's local false would become true again, trapping Shift-Tab
        // at the editor. Keep this template boundary live, not its siblings.
        (
            presentation.wrap(editor_node(node, editor.clone(), self.cx)),
            Some(editor),
        )
    }

    fn editor<M: Mode>(
        &mut self,
        site: usize,
        props: &mut Props,
        blur: Option<Callback>,
    ) -> Entity<InputBaseState<M>> {
        let label = &props.label;
        let placeholder = props.placeholder.as_deref().unwrap_or_default();
        let disabled = props.disabled.unwrap_or_default();
        let readonly = props.readonly.unwrap_or_default();
        M::normalize(&mut props.value);
        let value = props.value.as_str();
        let id = super::element_key(format_args!("{}/{}/{site}", self.path, M::KEY));
        let field = self.keyed(id, |window, cx: &mut Context<Field<M>>| {
            let editor = cx.new(|cx| {
                let mut state = M::create(window, cx)
                    .default_value(value)
                    .placeholder(placeholder);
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
                        if input.text() == field.model.as_str() {
                            return;
                        }
                        let mut value = input.text().to_string();
                        M::normalize(&mut value);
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
                    InputEvent::Blur => {
                        if let Some(blur) = &field.blur {
                            blur.emit((), cx);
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
            // Only menu-enabled apps need to check IME state outside
            // keyboard dispatch. A weak probe cannot retain a field.
            let menu_focus = cx.has_global::<crate::window::menu::Installed>().then(|| {
                let handle = editor.read(cx).focus_handle(cx);
                cx.on_focus(&handle, window, |field, window, cx| {
                    let weak = field.editor.downgrade();
                    crate::window::menu::focused_editor(
                        window,
                        cx,
                        Box::new(move |window, cx| {
                            weak.upgrade().is_some_and(|entity| {
                                let state = entity.read(cx);
                                state.focus_handle(cx).is_focused(window) && state.is_composing()
                            })
                        }),
                    );
                })
            });
            Field {
                _menu_focus: menu_focus,
                editor,
                label: label.clone(),
                placeholder: placeholder.into(),
                placeholder_color: None,
                model: value.into(),
                pending_external: false,
                restrictions: (false, false),
                edit: None,
                submit: None,
                blur: None,
                _subscriptions: [events, composition],
            }
        });
        field.update(self.cx, |field, cx| {
            field.edit = Some(props.on_input.clone());
            field.submit = props.on_submit.clone();
            field.blur = blur;
            if field.restrictions != (disabled, readonly) {
                field.restrictions = (disabled, readonly);
                field.editor.update(cx, |editor, cx| {
                    // A pending preedit cannot complete after editing is locked.
                    // Restore the latest model silently, including any pending reset.
                    if (disabled || readonly) && editor.is_composing() {
                        editor.set_value(value, self.window, cx);
                    }
                    editor.set_readonly(readonly, cx);
                    editor.set_disabled(disabled, cx);
                    if disabled && editor.focus_handle(cx).is_focused(self.window) {
                        self.window.blur(cx);
                    }
                });
            }
            // Project onto this editor only. A palette change must not rebuild
            // the entity, reset selection or override a sibling's palette.
            if field.placeholder_color != props.placeholder_color {
                field.placeholder_color = props.placeholder_color;
                field.editor.update(cx, |editor, cx| {
                    let mut style = gpui_base::input::InputEditorStyle::default();
                    if let Some(color) = props.placeholder_color {
                        style.muted_foreground = gpui::rgb(color).into();
                    }
                    editor.set_editor_style(style);
                    cx.notify();
                });
            }
            let hint_changed = field.placeholder != placeholder;
            if hint_changed || &field.label != label {
                field.editor.update(cx, |editor, cx| {
                    editor.set_accessibility(accessibility::<M>(label.as_deref(), placeholder));
                    if hint_changed {
                        editor.set_placeholder(placeholder, self.window, cx);
                    }
                    cx.notify();
                });
                field.label.clone_from(label);
                placeholder.clone_into(&mut field.placeholder);
            }
            // Keep a controlled field mounted across display:none, but never
            // revive marked text from a previously missing focus node.
            let editor = field.editor.read(cx);
            if editor.is_composing() && !editor.focus_handle(cx).is_rendered(self.window) {
                field
                    .editor
                    .update(cx, |editor, cx| editor.set_value(value, self.window, cx));
            }
            if field.editor.read(cx).is_composing() {
                // Defer external clears until the native input method has finished.
                field.pending_external = field.model != value;
            } else {
                field.pending_external = false;
                if field.model != value {
                    value.clone_into(&mut field.model);
                }
                // Compare the actual rope, not only the last accepted model:
                // a parent may reject an edit, or an IME may have cancelled.
                if field.editor.read(cx).text() != value {
                    field
                        .editor
                        .update(cx, |editor, cx| editor.set_value(value, self.window, cx));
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

    #[test]
    fn normalization_matches_editor_rules_without_replacing_the_buffer() {
        fn check<M: Mode>(source: &str, expected: &str) {
            let mut text = source.to_owned();
            let buffer = text.as_ptr();
            let capacity = text.capacity();
            M::normalize(&mut text);
            assert_eq!(text, expected, "source={source:?}");
            assert_eq!(text.as_ptr(), buffer);
            assert_eq!(text.capacity(), capacity);
        }
        fn visit(source: &mut String, remaining: usize) {
            check::<InputMode>(source, &source.replace(['\r', '\n', '\t'], ""));
            check::<TextareaMode>(source, &source.replace("\r\n", "\n").replace('\r', "\n"));
            if remaining > 0 {
                for ch in ['\r', '\n', '\t', 'x', '中', '🦀'] {
                    source.push(ch);
                    visit(source, remaining - 1);
                    source.pop();
                }
            }
        }
        visit(&mut String::new(), 5);
    }

    #[test]
    fn reverse_tab_leaves_retained_editor_after_parent_redraws() {
        use crate::native::{Root, View};
        fn field<M: Mode>(scope: &mut Scope, _: ()) -> View {
            scope.input::<M>(
                0,
                Props {
                    style: Default::default(),
                    value: String::new(),
                    label: None,
                    placeholder: None,
                    placeholder_color: None,
                    disabled: None,
                    readonly: None,
                    on_input: Callback::new(|_| {}),
                    on_submit: None,
                },
            )
        }
        for editor in [
            field::<InputMode> as crate::runtime::Component<()>,
            field::<TextareaMode>,
        ] {
            let mut app = TestAppContext::single();
            app.update(gpui_base::init);
            let (root, cx) = app.add_window_view(|w, cx| {
                Root::mount_with(
                    |scope, render| {
                        gpui::div()
                            .child(scope.retained_component(80., render, ()))
                            .child(gpui::div().id("next").tab_index(0).child("next"))
                            .into_any_element()
                    },
                    editor,
                    w,
                    cx,
                )
            });
            let focused = cx.update(|w, cx| {
                w.activate_window();
                w.focus_next(cx);
                w.focused(cx).unwrap()
            });
            cx.run_until_parked();
            for _ in 0..3 {
                cx.update(|_, cx| cx.notify(root.entity_id()));
                cx.run_until_parked();
            }
            cx.update(|w, cx| {
                assert!(focused.is_focused(w));
                w.focus_prev(cx);
                assert!(!focused.is_focused(w), "duplicate editor tab stop");
                w.focus_next(cx);
                assert!(focused.is_focused(w));
            });
        }
    }

    struct Fixture<M: Mode> {
        model: String,
        changes: Vec<String>,
        saves: usize,
        hidden: bool,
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
                saves: 0,
                hidden: false,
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
                path: &mut "host".to_owned(),
                epoch: &Default::default(),
                mounts: None,
                pointer: &Default::default(),
                hover: &mut Default::default(),
                root: false,
                inside_boundary: false,
                in_slot: false,
            }
            .editor::<M>(
                0,
                &mut Props {
                    style: Default::default(),
                    value: self.model.clone(),
                    label: None,
                    placeholder: None,
                    placeholder_color: None,
                    disabled: Some(self.disabled),
                    readonly: Some(self.readonly),
                    on_input: edit,
                    on_submit: None,
                },
                None,
            );
            self.editor = Some(editor.clone());
            let owner = cx.weak_entity();
            let handler = Callback(Rc::new(move |_, cx| {
                owner.update(cx, |host, _| host.saves += 1).unwrap();
            }));
            let node = gpui::div()
                .when(self.hidden, |node| node.hidden())
                .child(editor_node(gpui::div(), editor, cx));
            crate::command::bind(
                &mut Scope {
                    window,
                    cx,
                    path: &mut "test".to_owned(),
                    epoch: &Default::default(),
                    mounts: None,
                    pointer: &Default::default(),
                    hover: &mut Default::default(),
                    root: false,
                    inside_boundary: false,
                    in_slot: false,
                },
                node,
                &[crate::Command::Save],
                handler,
            )
        }
    }

    #[test]
    fn composing_editor_keeps_document_shortcuts_out_of_its_parent() {
        use crate::window::menu;
        let mut app = TestAppContext::single();
        app.update(|cx| {
            gpui_base::init(cx);
            menu::install(cx, vec![crate::Menu::new("App")], vec![]);
        });
        let (host, cx) = app.add_window_view(|_, _| Host::default());
        let editor = cx.update(|w, cx| {
            w.activate_window();
            let editor = host.read(cx).editor.clone().unwrap();
            editor.read(cx).focus_handle(cx).focus(w, cx);
            editor
        });
        cx.run_until_parked();
        let key = if cfg!(target_os = "macos") {
            "cmd-s"
        } else {
            "ctrl-s"
        };
        cx.update(|w, cx| {
            editor.update(cx, |input, cx| {
                input.replace_and_mark_text_in_range(None, "ni", None, w, cx);
                assert!(input.is_composing());
            })
        });
        let menu_save = |cx: &mut gpui::VisualTestContext| {
            cx.update(|w, cx| {
                let save = menu::action(crate::Command::Save);
                assert!(w.is_action_available(save, cx));
                assert!(!w.is_action_available(menu::action(crate::Command::Open), cx));
                w.dispatch_action(save.boxed_clone(), cx);
            });
            cx.run_until_parked();
        };
        menu_save(cx);
        cx.simulate_keystrokes(key);
        cx.update(|w, cx| {
            assert_eq!(host.read(cx).saves, 0);
            editor.update(cx, |input, cx| {
                input.replace_text_in_range(None, "你", w, cx)
            });
        });
        cx.run_until_parked();
        for (is_held, prefer_character_input) in [(true, false), (false, true)] {
            cx.simulate_event(gpui::KeyDownEvent {
                keystroke: gpui::Keystroke::parse(key).unwrap(),
                is_held,
                prefer_character_input,
            });
        }
        cx.update(|_, cx| assert_eq!(host.read(cx).saves, 0));
        cx.simulate_keystrokes(key);
        cx.update(|_, cx| {
            assert_eq!(host.read(cx).saves, 1);
            assert_eq!(host.read(cx).model, "你");
        });
        menu_save(cx);
        cx.update(|_, cx| assert_eq!(host.read(cx).saves, 2));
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
    fn long_controlled_values_compare_across_rope_chunks_and_restore_last_character() {
        fn check<M: Mode>() {
            let mut app = TestAppContext::single();
            app.update(gpui_base::init);
            let model = "中🦀文\r\n".repeat(1024) + "尾";
            let mut normalized = model.clone();
            M::normalize(&mut normalized);
            let (host, cx) = app.add_window_view(|_, _| Fixture::<M> {
                model,
                reject: true,
                ..Default::default()
            });
            let editor = cx.update(|_, cx| host.read(cx).editor.clone().unwrap());
            let edited = normalized.replace('尾', "末");
            cx.update(|w, cx| {
                assert_eq!(editor.read(cx).text(), normalized.as_str());
                editor.update(cx, |input, cx| input.replace_all(&edited, w, cx));
            });
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert_eq!(host.read(cx).changes, [edited]);
                assert_eq!(editor.read(cx).text(), normalized.as_str());
                host.update(cx, |host, cx| {
                    host.model.push('新');
                    cx.notify();
                });
            });
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert_eq!(editor.read(cx).text(), (normalized + "新").as_str());
                assert_eq!(host.read(cx).changes.len(), 1);
            });
        }
        check::<InputMode>();
        check::<TextareaMode>();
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
    fn ime_preserves_utf16_selection_across_scaling_and_resolves_pending_values() {
        fn check<M: Mode>() {
            let mut app = TestAppContext::single();
            app.update(gpui_base::init);
            let (host, cx) = app.add_window_view(|_, _| Fixture::<M> {
                model: "🦀旧文".into(),
                ..Default::default()
            });
            let editor = cx.update(|w, cx| {
                w.activate_window();
                let editor = host.read(cx).editor.clone().unwrap();
                editor.read(cx).focus_handle(cx).focus(w, cx);
                editor
            });
            cx.run_until_parked();
            cx.update(|w, cx| {
                editor.update(cx, |input, cx| {
                    input.replace_and_mark_text_in_range(Some(2..3), "xin", Some(1..3), w, cx);
                })
            });
            for scale in [1.25, 1.5, 2., 1.] {
                cx.simulate_scale_factor_change(scale);
                cx.update(|_, cx| host.update(cx, |_, cx| cx.notify()));
                cx.run_until_parked();
                cx.update(|w, cx| {
                    assert_eq!(w.scale_factor(), scale);
                    assert_eq!(host.read(cx).editor.as_ref(), Some(&editor));
                    assert!(host.read(cx).changes.is_empty());
                    editor.update(cx, |input, cx| {
                        assert_eq!(input.value().as_ref(), "🦀xin文");
                        assert_eq!(input.marked_text_range(w, cx), Some(2..5));
                        assert_eq!(input.selected_text_range(false, w, cx).unwrap().range, 3..5);
                    });
                });
            }
            cx.update(|w, cx| {
                editor.update(cx, |input, cx| {
                    input.replace_text_in_range(None, "新", w, cx);
                })
            });
            cx.run_until_parked();
            cx.update(|w, cx| {
                assert_eq!(host.read(cx).changes, ["🦀新文"]);
                editor.update(cx, |input, cx| {
                    input.replace_and_mark_text_in_range(Some(4..4), "zi", None, w, cx)
                });
            });
            for value in ["第一版", "最终版"] {
                cx.update(|_, cx| {
                    host.update(cx, |h, cx| {
                        h.model = value.into();
                        cx.notify();
                    })
                });
                cx.run_until_parked();
            }
            cx.update(|w, cx| {
                editor.update(cx, |input, cx| {
                    assert_eq!(input.value().as_ref(), "🦀新文zi");
                    // Empty marked text cancels without a Change event.
                    input.replace_and_mark_text_in_range(None, "", None, w, cx);
                })
            });
            cx.run_until_parked();
            cx.update(|w, cx| {
                assert_eq!(host.read(cx).changes, ["🦀新文"]);
                assert_eq!(editor.read(cx).value().as_ref(), "最终版");
                editor.update(cx, |input, cx| {
                    input.replace_and_mark_text_in_range(Some(3..3), "本", None, w, cx)
                });
            });
            cx.run_until_parked();
            cx.update(|w, cx| w.blur(cx));
            cx.run_until_parked();
            cx.update(|_, cx| {
                assert!(!editor.read(cx).is_composing());
                assert_eq!(host.read(cx).changes, ["🦀新文", "最终版本"]);
            });
        }
        check::<InputMode>();
        check::<TextareaMode>();
    }

    #[test]
    fn restoring_an_unpainted_editor_drops_stale_preedit_not_its_model() {
        let mut app = TestAppContext::single();
        app.update(gpui_base::init);
        let (host, cx) = app.add_window_view(|_, _| Host::default());
        let editor = cx.update(|_, cx| host.read(cx).editor.clone().unwrap());
        cx.update(|window, cx| {
            editor.update(cx, |input, cx| {
                input.replace_and_mark_text_in_range(None, "ni", None, window, cx);
            });
            host.update(cx, |host, cx| {
                host.hidden = true;
                host.model = "replacement".into();
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|window, cx| {
            assert!(!editor.read(cx).focus_handle(cx).is_rendered(window));
            host.update(cx, |host, cx| {
                host.hidden = false;
                cx.notify();
            });
        });
        cx.run_until_parked();
        cx.update(|_, cx| {
            assert_eq!(host.read(cx).editor.as_ref(), Some(&editor));
            assert!(host.read(cx).changes.is_empty());
            assert!(!editor.read(cx).is_composing());
            assert_eq!(editor.read(cx).value().as_ref(), "replacement");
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
