//! Shared control vocabulary. Types remain unexpanded tokens in build scripts.
//! The optional prefix is the path to the runtime modules in the consuming crate.
#[macro_export]
macro_rules! builtins {
    ($($apply:ident)::+ $(, $prefix:literal)?) => {
        $crate::builtins! { @expand [$($apply)::+] [$($prefix)?] input textarea }
    };
    (@expand [$($apply:ident)::+] [$($prefix:literal)?] $($editor:ident)+) => {
        $($apply)::+! {
            $($prefix;)?
            container[div, text] {
                style: styles,
                children: children,
                on_click: optional_event(()),
            }
            button[button] {
                style: styles,
                label: optional_text,
                children: children,
                on_click: optional_event(()),
                disabled: optional(bool),
            }
            $($editor[$editor] {
                style: styles,
                value: text,
                label: optional_text,
                placeholder: optional_text,
                disabled: optional(bool),
                readonly: optional(bool),
                on_input: event(String),
                on_submit: optional_event(()),
            })+
            scroll[scroll] {
                style: styles,
                children: children,
            }
        }
    };
}
