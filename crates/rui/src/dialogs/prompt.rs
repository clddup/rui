use super::{DialogError, Task, supported};
use gpui::{App, PromptButton, PromptLevel, WindowId};
use std::collections::HashSet;

// GPUI's has_active_prompt only reports in-window prompts, not native sheets.
// Keep the reservation across unmounts of the component which asked the question.
#[derive(Default)]
struct Prompts(HashSet<WindowId>);
impl gpui::Global for Prompts {}

pub(crate) fn is_pending(window: &gpui::Window, cx: &App) -> bool {
    window.has_active_prompt()
        || cx
            .try_global::<Prompts>()
            .is_some_and(|prompts| prompts.0.contains(&window.window_handle().window_id()))
}

/// Show an informational prompt in the requesting component's window.
/// The platform may use GPUI's in-window fallback instead of a native sheet.
pub fn message<S: 'static, R: Into<Task<S>>>(
    text: impl Into<String>,
    acknowledge: impl Into<String>,
    apply: impl FnOnce(&mut S, Result<(), DialogError>) -> R + 'static,
) -> Task<S> {
    prompt(
        text.into(),
        acknowledge.into(),
        None,
        move |state, answer| apply(state, answer.map(|_| ())),
    )
}

/// Ask a question in the requesting window. Only an explicit affirmative
/// answer returns `Ok(true)`; cancellation is `Ok(false)`, not an error.
pub fn confirm<S: 'static, R: Into<Task<S>>>(
    text: impl Into<String>,
    accept: impl Into<String>,
    cancel: impl Into<String>,
    apply: impl FnOnce(&mut S, Result<bool, DialogError>) -> R + 'static,
) -> Task<S> {
    prompt(text.into(), accept.into(), Some(cancel.into()), apply)
}

fn prompt<S: 'static, R: Into<Task<S>>>(
    text: String,
    accept: String,
    cancel: Option<String>,
    apply: impl FnOnce(&mut S, Result<bool, DialogError>) -> R + 'static,
) -> Task<S> {
    Task::in_window(
        DialogError::Unavailable,
        move |window, cx| {
            let id = window.window_handle().window_id();
            let request = (|| {
                if !supported() {
                    return Err(DialogError::Unsupported);
                }
                if text.trim().is_empty()
                    || accept.trim().is_empty()
                    || cancel.as_ref().is_some_and(|label| {
                        label.trim().is_empty() || label.trim() == accept.trim()
                    })
                {
                    return Err(DialogError::InvalidPrompt);
                }
                if is_pending(window, cx) {
                    return Err(DialogError::Busy);
                }
                let (level, buttons) = match cancel {
                    Some(label) => (
                        PromptLevel::Warning,
                        vec![PromptButton::cancel(label), PromptButton::ok(accept)],
                    ),
                    None => (PromptLevel::Info, vec![PromptButton::ok(accept)]),
                };
                cx.default_global::<Prompts>().0.insert(id);
                let cleanup = cx.on_window_closed(move |cx, closed| {
                    if closed == id {
                        cx.global_mut::<Prompts>().0.remove(&id);
                    }
                });
                let response = window.prompt(level, &text, None, &buttons, cx);
                Ok((response, buttons.len(), cleanup, cx.to_async()))
            })();
            async move {
                let (response, count, _cleanup, cx) = request?;
                let answer = response.await;
                cx.update(|cx| cx.global_mut::<Prompts>().0.remove(&id));
                decode(count, answer.map_err(|_| DialogError::Unavailable)?)
            }
        },
        apply,
    )
}

fn decode(buttons: usize, answer: usize) -> Result<bool, DialogError> {
    match (buttons, answer) {
        (2, 0) => Ok(false),
        (2, 1) | (1, 0) => Ok(true),
        _ => Err(DialogError::InvalidSelection),
    }
}

#[cfg(test)]
#[test]
fn only_explicit_choices_can_confirm() {
    assert_eq!(decode(2, 0), Ok(false));
    assert_eq!(decode(2, 1), Ok(true));
    assert_eq!(decode(2, 2), Err(DialogError::InvalidSelection));
    assert_eq!(decode(1, usize::MAX), Err(DialogError::InvalidSelection));
}
