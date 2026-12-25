//! Single-line search editor for one window-wide find box. The surrounding
//! component supplies a border, icon and clear button as appropriate.
use super::editor::Editor;
use rui::{
    Callback,
    native::{
        Scope, View, callback,
        gpui::{Focusable, Subscription},
    },
};

pub struct Props {
    pub label: String,
    pub value: String,
    pub placeholder: String,
    pub on_input: Callback<String>,
}

struct Keys {
    _subscription: Subscription,
    edit: Callback<String>,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let (view, input) = Editor {
        label: props.label,
        value: props.value,
        placeholder: Some(props.placeholder),
        disabled: false,
        readonly: false,
        edit: props.on_input.clone(),
        submit: callback(|(), _| {}),
        blur: callback(|(), _| {}),
    }
    .mount(scope);
    if let Some(input) = input {
        let keys = scope.native_state::<Keys>(1, |w, cx| {
            let id = w.window_handle().window_id();
            let owner = cx.weak_entity();
            let field = input.downgrade();
            let subscription = cx.intercept_keystrokes(move |event, window, cx| {
                if window.window_handle().window_id() != id {
                    return;
                }
                let Some(field) = field.upgrade() else { return };
                let Some(owner) = owner.upgrade() else { return };
                let key = &event.keystroke;
                let m = key.modifiers;
                if m.alt || m.shift || m.function || field.read(cx).is_composing() {
                    return;
                }
                let focus = field.focus_handle(cx);
                if key.key == "f"
                    && (if cfg!(target_os = "macos") {
                        m.platform && !m.control
                    } else {
                        m.control && !m.platform
                    })
                {
                    focus.focus(window, cx);
                    cx.stop_propagation();
                } else if key.key == "escape"
                    && !m.control
                    && !m.platform
                    && focus.is_focused(window)
                {
                    let edit = owner.read(cx).edit.clone();
                    edit.emit(String::new(), cx);
                    window.blur(cx);
                    cx.stop_propagation();
                }
            });
            Keys {
                _subscription: subscription,
                edit: props.on_input.clone(),
            }
        });
        scope.with_context(|_, cx| keys.update(cx, |keys, _| keys.edit = props.on_input));
    }
    view
}
