mod effects;

use super::*;
use crate::runtime::{Scope, View, bind, listener};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, prelude::*};
use std::cell::RefCell;

#[derive(Clone, Copy, Default)]
enum Command {
    #[default]
    Open,
    OpenTransparent(Option<(f32, f32)>),
    OpenBadTitle,
    RenameBadTitle,
    ToggleOwn,
    ToggleChild,
    #[cfg(windows)]
    Pin(bool),
    Focus,
    Close,
    Invalid,
    Fail,
}

#[derive(Default)]
struct Probe {
    guard: CloseGuard,
    command: Cell<Command>,
    dispatch: RefCell<Option<crate::Callback>>,
    results: RefCell<Vec<Result<(), io::ErrorKind>>>,
    mounted: Cell<bool>,
}

#[derive(Default)]
struct State(Option<WindowHandle>);

fn child(_: &mut Scope, probe: Rc<Probe>) -> View {
    probe.mounted.set(true);
    gpui::div().into_any_element()
}

fn invoke(state: &mut State, probe: Rc<Probe>) -> Task<State> {
    let record = probe.clone();
    let done = move |_: &mut State, result: io::Result<()>| {
        record
            .results
            .borrow_mut()
            .push(result.map_err(|e| e.kind()));
    };
    let record_open = done.clone();
    let opened = move |state: &mut State, result: io::Result<WindowHandle>| {
        let result = result.map(|handle| state.0 = Some(handle));
        record_open(state, result);
    };
    match probe.command.get() {
        Command::Open => Window::new("child")
            .close_guard(probe.guard.clone())
            .open_with(child, probe, opened),
        Command::OpenTransparent(position) => Window::new("overlay")
            .transparent_titlebar(position)
            .open_with(child, probe, opened),
        Command::OpenBadTitle => Window::new("原\0标题").open_with(child, probe, opened),
        Command::RenameBadTitle => Window::set_title("新\0标题", done),
        Command::ToggleOwn => Window::toggle_fullscreen(done),
        Command::ToggleChild => state.0.as_ref().unwrap().toggle_fullscreen(done),
        #[cfg(windows)]
        Command::Pin(pinned) => Window::set_always_on_top(pinned, done),
        Command::Focus => state.0.as_ref().unwrap().focus(done),
        Command::Close => state.0.as_ref().unwrap().close(done),
        Command::Invalid => Window::new("invalid")
            .min_size(0., 1.)
            .open(|_, ()| unreachable!(), opened),
        Command::Fail => Pending {
            window: Window::new("failed"),
            open: Box::new(|_, _| gpui::Task::ready(Err(io::Error::other("no display").into()))),
        }
        .task(opened),
    }
}

fn parent(scope: &mut Scope, probe: Rc<Probe>) -> View {
    scope.with_state(
        probe,
        |_| State::default(),
        |_, probe, _, owner| {
            let click = bind(
                &owner,
                |state: &mut State, probe: std::rc::Weak<Probe>| {
                    invoke(state, probe.upgrade().unwrap())
                },
                (Rc::downgrade(&probe),),
            );
            probe.dispatch.replace(Some(click.clone()));
            gpui::div()
                .id("trigger")
                .size_full()
                .on_click(listener(click))
                .into_any_element()
        },
    )
}

fn setup() -> (TestAppContext, Rc<Probe>, gpui::AnyWindowHandle) {
    let app = TestAppContext::single();
    let probe = Rc::new(Probe::default());
    app.update(|cx| {
        gpui_base::init(cx);
        let windows = Application::new()
            .window_with(Window::new("parent"), parent, probe.clone())
            .windows;
        start(cx, windows, Default::default());
    });
    app.run_until_parked();
    let window = app.windows()[0];
    (app, probe, window)
}

fn dispatch(app: &TestAppContext, probe: &Probe, command: Command) -> Result<(), io::ErrorKind> {
    probe.command.set(command);
    let callback = probe.dispatch.borrow().clone().unwrap();
    app.update(|cx| callback.emit((), cx));
    app.run_until_parked();
    let results = probe.results.take();
    assert_eq!(results.len(), 1);
    results[0]
}

#[cfg(windows)]
#[test]
fn pinning_requires_a_native_handle_and_a_live_owner() {
    // GPUI TestWindow has no HWND: neither direction may report success.
    let (app, probe, parent) = setup();
    for pinned in [true, false] {
        assert_eq!(
            dispatch(&app, &probe, Command::Pin(pinned)),
            Err(io::ErrorKind::NotFound)
        );
    }
    // Keep the event loop alive while the originating window goes away.
    dispatch(&app, &probe, Command::Open).unwrap();
    let child = app.windows().into_iter().find(|w| *w != parent).unwrap();
    probe.command.set(Command::Pin(true));
    let callback = probe.dispatch.borrow().clone().unwrap();
    app.update(|cx| {
        callback.emit((), cx);
        parent.update(cx, |_, w, _| w.remove_window()).unwrap();
    });
    app.run_until_parked();
    assert_eq!(app.windows(), [child]);
    assert!(probe.results.borrow().is_empty());
}

#[test]
fn tray_without_app_menu_protects_dynamic_documents_and_restores_focus() {
    let (app, probe, parent) = setup();
    app.update(|cx| {
        assert!(!cx.has_global::<menu::Installed>());
        cx.set_global(tray::Tracking::default());
    });
    dispatch(&app, &probe, Command::Open).unwrap();
    let child = app.windows().into_iter().find(|w| *w != parent).unwrap();
    let activate = |handle: gpui::AnyWindowHandle| {
        app.update(|cx| handle.update(cx, |_, w, _| w.activate_window()).unwrap());
        app.run_until_parked();
    };
    activate(parent);
    activate(child);
    probe.guard.set_blocked(true);
    app.update(|cx| {
        assert_eq!(cx.global::<tray::Tracking>().last, Some(child));
        assert!(
            cx.global::<Lifecycle>()
                .guards
                .contains_key(&child.window_id())
        );
    });
    activate(parent);
    app.update(|cx| tray::post(&cx.to_async(), Lifecycle::request_quit));
    app.run_until_parked();
    app.update(|cx| {
        assert!(!cx.global::<Lifecycle>().quit_requested);
        assert_eq!(cx.active_window(), Some(child));
    });
    probe.guard.set_blocked(false);
    dispatch(&app, &probe, Command::Close).unwrap();
    app.update(|cx| {
        assert!(cx.global::<Lifecycle>().guards.is_empty());
        assert_eq!(tray::restore_target(cx), Some(parent));
        assert!(!cx.has_global::<menu::Installed>());
        parent.update(cx, |_, w, _| w.remove_window()).unwrap();
    });
    app.run_until_parked();
    app.update(|cx| {
        assert!(cx.global::<Lifecycle>().quit_requested);
        assert!(tray::restore_target(cx).is_none());
    });
}

#[test]
fn nul_titles_are_rejected_before_open_or_rename() {
    assert_eq!(
        Window::new("初\0始").validate().unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    let (app, probe, parent) = setup();
    for action in [Command::OpenBadTitle, Command::RenameBadTitle] {
        assert_eq!(
            dispatch(&app, &probe, action),
            Err(io::ErrorKind::InvalidInput)
        );
        assert_eq!(app.windows(), [parent]);
        assert!(!probe.mounted.get());
        let mut cx = VisualTestContext::from_window(parent, &app);
        assert_eq!(cx.window_title().as_deref(), Some("parent"));
    }
}

#[test]
fn dynamic_windows_validate_titlebars_before_mount() {
    let (app, probe, parent) = setup();
    let open = |position| dispatch(&app, &probe, Command::OpenTransparent(position));
    assert_eq!(open(Some((0., -1.))), Err(io::ErrorKind::InvalidInput));
    assert_eq!(app.windows(), [parent]);
    assert!(!probe.mounted.get());
    if cfg!(target_os = "macos") {
        open(None).unwrap();
        assert!(probe.mounted.get());
    } else {
        assert_eq!(open(None), Err(io::ErrorKind::Unsupported));
        assert_eq!(app.windows(), [parent]);
        assert!(!probe.mounted.get());
    }
}

#[test]
fn fullscreen_targets_the_origin_or_handle_regardless_of_focus() {
    let (app, probe, parent) = setup();
    let send = |command| dispatch(&app, &probe, command);
    send(Command::Open).unwrap();
    let child = app.windows().into_iter().find(|&w| w != parent).unwrap();
    let fullscreen = |handle| {
        VisualTestContext::from_window(handle, &app).update(|window, _| window.is_fullscreen())
    };
    for (command, target, other) in [
        (Command::ToggleOwn, parent, child),
        (Command::ToggleChild, child, parent),
    ] {
        VisualTestContext::from_window(other, &app).update(|window, _| window.activate_window());
        app.run_until_parked();
        app.update(|cx| assert_eq!(cx.active_window(), Some(other)));
        for expected in [true, false] {
            send(command).unwrap();
            assert_eq!(fullscreen(target), expected);
            assert!(!fullscreen(other));
        }
    }
    send(Command::Close).unwrap();
    assert_eq!(send(Command::ToggleChild), Err(io::ErrorKind::NotFound));
    assert!(!fullscreen(parent));
}

#[test]
fn click_opens_focuses_and_respects_the_live_guard_and_stale_handle() {
    let (app, probe, parent) = setup();
    let mut view = VisualTestContext::from_window(parent, &app);
    let mut click = |command| {
        probe.command.set(command);
        view.simulate_click(point(px(10.), px(10.)), Modifiers::none());
        view.run_until_parked();
    };
    click(Command::Invalid);
    assert_eq!(app.windows().len(), 1);
    click(Command::Open);
    assert!(probe.mounted.get());
    let child = app.windows().into_iter().find(|&w| w != parent).unwrap();
    let mut child_view = VisualTestContext::from_window(child, &app);
    assert_eq!(child_view.window_title().as_deref(), Some("child"));
    app.update(|cx| {
        parent
            .update(cx, |_, window, _| window.activate_window())
            .unwrap()
    });
    click(Command::Focus);
    app.update(|cx| assert_eq!(cx.active_window(), Some(child)));
    probe.guard.set_blocked(true);
    assert!(!child_view.simulate_close());
    click(Command::Close);
    assert_eq!(app.windows().len(), 2);
    probe.guard.set_blocked(false);
    click(Command::Close);
    assert_eq!(app.windows(), [parent]);
    click(Command::Focus);
    click(Command::Close);
    use io::ErrorKind::*;
    assert_eq!(
        *probe.results.borrow(),
        [
            Err(InvalidInput),
            Ok(()),
            Ok(()),
            Err(PermissionDenied),
            Ok(()),
            Err(NotFound),
            Err(NotFound)
        ]
    );
}

#[test]
fn closing_the_last_window_does_not_cancel_its_open_or_retain_its_state() {
    let (app, probe, parent) = setup();
    app.update(|cx| {
        probe.dispatch.borrow().as_ref().unwrap().emit((), cx);
        parent
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
        assert!(cx.windows().is_empty());
        assert_eq!(cx.global::<Lifecycle>().pending, 1);
        assert!(!cx.global::<Lifecycle>().quit_requested);
    });
    app.run_until_parked();
    assert!(probe.mounted.get());
    assert!(probe.results.borrow().is_empty());
    app.update(|cx| {
        assert_eq!(cx.global::<Lifecycle>().pending, 0);
        assert!(!cx.global::<Lifecycle>().quit_requested);
        cx.windows()[0]
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
        assert!(cx.global::<Lifecycle>().quit_requested);
    });
}

#[test]
fn failed_and_cancelled_opens_release_the_last_window_reservations() {
    let (app, probe, parent) = setup();
    probe.command.set(Command::Fail);
    app.update(|cx| {
        probe.dispatch.borrow().as_ref().unwrap().emit((), cx);
        let cancelled =
            Pending::new(Window::new("cancelled"), Root::new(|_, ()| unreachable!())).reserve(cx);
        assert_eq!(cx.global::<Lifecycle>().pending, 2);
        parent
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
        drop(cancelled);
        assert!(!cx.global::<Lifecycle>().quit_requested);
    });
    app.run_until_parked();
    app.update(|cx| {
        assert_eq!(cx.global::<Lifecycle>().pending, 0);
        assert!(cx.global::<Lifecycle>().quit_requested);
    });
}
