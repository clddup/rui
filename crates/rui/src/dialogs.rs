//! Window prompts and single-path pickers. Selection never opens or writes a file.
mod prompt;
pub(crate) use prompt::is_pending;
pub use prompt::{confirm, message};

use crate::Task;
use std::{fmt, path::PathBuf};

/// A selected path, `Ok(None)` on cancellation, or a platform error.
pub type Selection = Result<Option<PathBuf>, DialogError>;

#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum DialogError {
    Unsupported,
    Unavailable,
    InvalidSelection,
    InvalidPrompt,
    Busy,
    InvalidName,
    Platform(String),
}

impl fmt::Display for DialogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unsupported => "dialogs are not supported on this platform",
            Self::Unavailable => "dialog closed without a response",
            Self::InvalidSelection => "invalid dialog response",
            Self::InvalidPrompt => "expected a message and distinct, non-empty button labels",
            Self::Busy => "this window already has a prompt",
            Self::InvalidName => "expected a suggested file name, not a path",
            Self::Platform(message) => message,
        })
    }
}
impl std::error::Error for DialogError {}

/// Pick an existing file. The callback may return a task to read it off the UI thread.
pub fn open_file<S: 'static, R: Into<Task<S>>>(
    apply: impl FnOnce(&mut S, Selection) -> R + 'static,
) -> Task<S> {
    pick(false, apply)
}

/// Pick one directory, without changing the process working directory.
pub fn choose_directory<S: 'static, R: Into<Task<S>>>(
    apply: impl FnOnce(&mut S, Selection) -> R + 'static,
) -> Task<S> {
    pick(true, apply)
}

fn pick<S: 'static, R: Into<Task<S>>>(
    directories: bool,
    apply: impl FnOnce(&mut S, Selection) -> R + 'static,
) -> Task<S> {
    Task::foreground(
        move |cx| {
            let request = supported().then(|| {
                cx.prompt_for_paths(gpui::PathPromptOptions {
                    files: !directories,
                    directories,
                    multiple: false,
                    prompt: None,
                })
            });
            async move {
                let result = request.ok_or(DialogError::Unsupported)?.await;
                decode(result)?.map(single).transpose()
            }
        },
        apply,
    )
}

/// Choose a destination. `suggested_name` is a single file name, not a path.
/// The caller remains responsible for write errors and overwrite policy.
pub fn save_file<S: 'static, R: Into<Task<S>>>(
    directory: impl Into<PathBuf>,
    suggested_name: Option<String>,
    apply: impl FnOnce(&mut S, Selection) -> R + 'static,
) -> Task<S> {
    let directory = directory.into();
    Task::foreground(
        move |cx| {
            let request = if !supported() {
                Err(DialogError::Unsupported)
            } else if suggested_name.as_deref().is_some_and(|name| {
                matches!(name, "" | "." | "..") || name.contains(['/', '\\', '\0', ':'])
            }) {
                Err(DialogError::InvalidName)
            } else {
                Ok(cx.prompt_for_new_path(&directory, suggested_name.as_deref()))
            };
            async move { decode(request?.await)?.map(validate).transpose() }
        },
        apply,
    )
}

fn supported() -> bool {
    cfg!(any(
        target_os = "macos",
        target_os = "windows",
        target_os = "linux"
    ))
}

fn single(paths: Vec<PathBuf>) -> Result<PathBuf, DialogError> {
    let [path]: [PathBuf; 1] = paths
        .try_into()
        .map_err(|_| DialogError::InvalidSelection)?;
    validate(path)
}

fn validate(path: PathBuf) -> Result<PathBuf, DialogError> {
    if path.as_os_str().is_empty() {
        Err(DialogError::InvalidSelection)
    } else {
        Ok(path)
    }
}

fn decode<T, E>(response: Result<gpui::Result<Option<T>>, E>) -> Result<Option<T>, DialogError> {
    response
        .map_err(|_| DialogError::Unavailable)?
        .map_err(|e| DialogError::Platform(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::task::Instance;
    use gpui::{AppContext, TestAppContext};
    use std::{cell::RefCell, rc::Rc};

    type Log = Rc<RefCell<Vec<Selection>>>;
    fn record(log: &mut Log, value: Selection) {
        log.borrow_mut().push(value);
    }

    #[test]
    fn single_selection_cancellation_and_unmount() {
        let mut app = TestAppContext::single();
        let log = Log::default();
        let owner = app.new(|_| Instance::new(log.clone(), None));
        let start = |app: &mut TestAppContext, task: Task<Log>| {
            owner.update(app, |instance, cx| task.start(instance, cx));
        };
        let path = PathBuf::from("中文 文件.json");
        start(&mut app, open_file(record));
        app.simulate_path_prompt_response(|options| {
            assert!(options.files && !options.directories && !options.multiple);
            Some(vec![path.clone()])
        });
        app.run_until_parked();
        start(&mut app, choose_directory(record));
        app.simulate_path_prompt_response(|options| {
            assert!(!options.files && options.directories && !options.multiple);
            None
        });
        app.run_until_parked();
        for invalid in [
            vec![],
            vec![path.clone(), path.clone()],
            vec![PathBuf::new()],
        ] {
            assert_eq!(single(invalid), Err(DialogError::InvalidSelection));
        }
        start(&mut app, save_file("dir", Some("note.json".into()), record));
        app.simulate_new_path_selection(|initial| {
            assert_eq!(initial, std::path::Path::new("dir"));
            Some(initial.join(&path))
        });
        app.run_until_parked();
        start(
            &mut app,
            save_file("dir", Some("../note.json".into()), record),
        );
        app.run_until_parked();
        assert!(!app.did_prompt_for_new_path());
        start(
            &mut app,
            open_file(|_: &mut Log, _| -> Task<Log> { panic!("late callback") }),
        );
        drop(owner);
        app.run_until_parked();
        app.simulate_path_prompt_response(|_| Some(vec![path.clone()]));
        app.run_until_parked();
        assert_eq!(
            *log.borrow(),
            [
                Ok(Some(path.clone())),
                Ok(None),
                Ok(Some(PathBuf::from("dir").join(path))),
                Err(DialogError::InvalidName)
            ]
        );
    }

    #[test]
    fn platform_and_channel_failures_are_not_cancellation() {
        assert_eq!(decode::<(), _>(Err(())), Err(DialogError::Unavailable));
        assert_eq!(
            decode::<(), ()>(Ok(Err(std::io::Error::other("picker").into()))),
            Err(DialogError::Platform("picker".into()))
        );
    }
}
