//! Clipboard effects for component event handlers. No implicit file access.
mod image;
use crate::Task;
use gpui::{ClipboardEntry, ClipboardItem, ClipboardReadError};
pub use image::{EncodedImage, ImageFormat, read_image, write_image};
use std::fmt;

/// A failure reported by the platform while reading the clipboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReadError {
    /// The platform does not provide clipboard access in this context.
    Unavailable,
    /// Access was refused, with a platform-provided reason.
    Denied(String),
    /// The platform could not decode the clipboard contents.
    UnsupportedContent,
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("clipboard unavailable"),
            Self::Denied(reason) => write!(f, "clipboard access denied: {reason}"),
            Self::UnsupportedContent => f.write_str("unsupported clipboard contents"),
        }
    }
}

impl std::error::Error for ReadError {}

fn read_error(error: ClipboardReadError) -> ReadError {
    match error {
        ClipboardReadError::Unavailable => ReadError::Unavailable,
        ClipboardReadError::Denied(reason) => ReadError::Denied(reason),
        ClipboardReadError::UnsupportedContent => ReadError::UnsupportedContent,
    }
}

/// Request a plain-text write during UI event dispatch. The platform does not
/// confirm that the clipboard changed.
pub fn write_text<S: 'static>(text: impl Into<String>) -> Task<S> {
    let text = text.into();
    Task::dispatch(move |cx| cx.write_to_clipboard(ClipboardItem::new_string(text)))
}

/// Read plain-text entries in order, without separators. `Ok(None)` means no
/// text was returned; an empty text entry is `Ok(Some(String::new()))`.
/// The callback is skipped if the requesting component has unmounted.
pub fn read_text<S: 'static>(
    apply: impl FnOnce(&mut S, Result<Option<String>, ReadError>) + 'static,
) -> Task<S> {
    Task::foreground(
        |cx| cx.read_from_clipboard_async(),
        move |state, result| apply(state, decode(result)),
    )
}

fn decode(
    result: Result<Option<ClipboardItem>, ClipboardReadError>,
) -> Result<Option<String>, ReadError> {
    let item = result.map_err(read_error)?;
    // ClipboardItem::text drops empty strings and can substitute file paths.
    Ok(item.and_then(|item| {
        item.into_entries()
            .filter_map(|entry| match entry {
                ClipboardEntry::String(text) => Some(text.into_text()),
                _ => None,
            })
            .reduce(|mut text, next| {
                text.push_str(&next);
                text
            })
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths() -> ClipboardEntry {
        ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
            ["file.txt".into()].into_iter().collect(),
        ))
    }

    #[test]
    fn empty_text_is_distinct_from_missing_or_non_text_contents() {
        assert_eq!(decode(Ok(None)), Ok(None));
        let image = ClipboardEntry::Image(gpui::Image::empty());
        for entries in [vec![], vec![image], vec![paths()]] {
            assert_eq!(decode(Ok(Some(ClipboardItem { entries }))), Ok(None));
        }
        let entries = vec![paths(), String::new().into()];
        assert_eq!(
            decode(Ok(Some(ClipboardItem { entries }))),
            Ok(Some(String::new()))
        );
    }

    #[test]
    fn only_text_entries_are_concatenated_in_order() {
        let entries = vec![
            String::from("色笺\n").into(),
            paths(),
            ClipboardEntry::Image(gpui::Image::empty()),
            String::from("#385AFE").into(),
        ];
        assert_eq!(
            decode(Ok(Some(ClipboardItem { entries }))),
            Ok(Some("色笺\n#385AFE".into()))
        );
    }

    #[test]
    fn platform_errors_are_not_missing_text() {
        for (error, expected) in [
            (ClipboardReadError::Unavailable, ReadError::Unavailable),
            (
                ClipboardReadError::Denied("permission".into()),
                ReadError::Denied("permission".into()),
            ),
            (
                ClipboardReadError::UnsupportedContent,
                ReadError::UnsupportedContent,
            ),
        ] {
            assert_eq!(decode(Err(error)), Err(expected));
        }
    }
}
