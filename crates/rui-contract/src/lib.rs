//! Shared control vocabulary. Types remain unexpanded tokens in build scripts.
//! The optional prefix is the path to the runtime modules in the consuming crate.

/// Portable reverse-DNS application identifier, shared with system services.
pub fn valid_identifier(value: &str) -> bool {
    value.len() <= 255
        && value.contains('.')
        && value.split('.').all(|part| {
            part.starts_with(|c: char| c.is_ascii_alphanumeric())
                && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
        })
}

#[cfg(feature = "manifest")]
pub mod manifest;

/// Portable, relative resource keys. Check every segment, including directories.
pub fn valid_asset_key(key: &str) -> bool {
    !key.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
        && !key.chars().any(char::is_control)
        && key.split('/').all(|part| {
            if part.is_empty() || part.ends_with([' ', '.']) {
                return false;
            }
            let stem = part
                .split('.')
                .next()
                .unwrap()
                .trim_end_matches(' ')
                .to_ascii_uppercase();
            !matches!(
                stem.as_str(),
                "AUX" | "CON" | "PRN" | "NUL" | "CONIN$" | "CONOUT$"
            ) && !stem
                .strip_prefix("COM")
                .or_else(|| stem.strip_prefix("LPT"))
                .is_some_and(|n| {
                    !n.is_empty()
                        && "123456789¹²³"
                            .chars()
                            .any(|ch| n.starts_with(ch) && n.len() == ch.len_utf8())
                })
        })
}

/// Only for collision detection; lookups are always exact.
pub fn fold_asset_key(key: &str) -> String {
    key.to_uppercase()
}

/// Document commands routed through the focused subtree, not global hotkeys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Command {
    New,
    Open,
    Save,
    SaveAs,
}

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
                commands: optional(&'static [$crate::Command]),
                on_command: optional_event($crate::Command),
                on_drop_files: optional_event(Vec<::std::path::PathBuf>),
                drag_over_color: optional(u32),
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
                placeholder_color: optional(u32),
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
