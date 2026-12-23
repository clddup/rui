use super::*;
use crate::{
    Application, CloseGuard, Window as Options,
    runtime::{Scope, View},
};
use gpui::{Modifiers, OwnedMenuItem, TestAppContext, VisualTestContext, point, prelude::*, px};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone)]
struct Document {
    enabled: &'static [Command],
    log: Rc<RefCell<Vec<Command>>>,
}

fn root(scope: &mut Scope, doc: Document) -> View {
    scope.returned(0, container, doc)
}

fn container(scope: &mut Scope, doc: Document) -> View {
    let callback = Callback::new(move |command| doc.log.borrow_mut().push(command));
    crate::command::bind(scope, gpui::div().size_full(), doc.enabled, callback).into_any_element()
}

#[test]
fn business_actions_are_global_but_disabled_items_cannot_be_reenabled_by_appkit() {
    let app = TestAppContext::single();
    let log = Rc::new(RefCell::new(Vec::new()));
    let record = log.clone();
    let item = MenuItem::action("Preferences", "settings").checked(true);
    let config = Application::new()
        .menus([Menu::new("App").items([
            item.clone(),
            item.disabled(true),
            MenuItem::quit("Quit").disabled(true),
        ])])
        .on_action(move |id, _| record.borrow_mut().push(id.to_owned()));
    app.update(|cx| {
        cx.set_global(Lifecycle::default());
        desktop::install(cx, config.actions.unwrap());
        install(cx, config.menus, config.dock);
        let menus = cx.get_menus().unwrap();
        for (index, item) in menus[0].items.iter().enumerate() {
            let OwnedMenuItem::Action {
                action,
                checked,
                disabled,
                ..
            } = item
            else {
                panic!()
            };
            assert_eq!(*checked, index < 2);
            assert_eq!(*disabled, index != 0);
            assert_eq!(cx.is_action_available(action.as_ref()), index == 0);
            cx.dispatch_action(action.as_ref());
        }
        assert!(log.borrow().is_empty());
        cx.global_mut::<Lifecycle>().started = true;
        for item in &menus[0].items {
            let OwnedMenuItem::Action { action, .. } = item else {
                panic!()
            };
            cx.dispatch_action(action.as_ref());
        }
        assert!(!cx.global::<Lifecycle>().quit_requested);
        cx.global_mut::<Lifecycle>().quit_requested = true;
        desktop::dispatch(cx, "late");
    });
    assert_eq!(*log.borrow(), ["settings"]);
}

#[test]
fn dock_alone_can_open_a_window_and_keeps_close_guards() {
    let app = TestAppContext::single();
    let guard = CloseGuard::default();
    guard.set_blocked(true);
    let config = Application::new()
        .dock_menu([MenuItem::action("New", "new")])
        .on_action(move |id, desk| {
            assert_eq!(id, "new");
            // A later open supersedes a hide in the same callback.
            desk.hide();
            desk.open(Options::new("new").close_guard(guard.clone()), |_, ()| {
                gpui::div().into_any_element()
            });
        });
    app.update(|cx| {
        gpui_base::init(cx);
        cx.set_global(Lifecycle {
            started: true,
            ..Default::default()
        });
        desktop::install(cx, config.actions.unwrap());
        install(cx, config.menus, config.dock);
        cx.dispatch_action(&Invoke { id: "new".into() });
        assert_eq!(cx.global::<Lifecycle>().pending, 1);
        cx.dispatch_action(&Quit);
        assert!(!cx.global::<Lifecycle>().quit_requested);
    });
    app.run_until_parked();
    assert_eq!(app.windows().len(), 1);
    app.update(|cx| {
        assert_eq!(cx.global::<Lifecycle>().guards.len(), 1);
        cx.dispatch_action(&Quit);
    });
    app.run_until_parked();
    app.update(|cx| assert!(!cx.global::<Lifecycle>().quit_requested));
}

#[test]
fn save_before_first_focus_goes_to_the_returned_container_not_its_first_child() {
    let mut app = TestAppContext::single();
    let focus = app.update(|cx| {
        gpui_base::init(cx);
        install(
            cx,
            vec![Menu::new("文件").items([MenuItem::command("保存", Command::Save)])],
            vec![],
        );
        cx.focus_handle()
    });
    let log = Rc::new(RefCell::new(Vec::new()));
    let args = (log.clone(), focus.clone());
    let window = app.open_window(gpui::size(px(400.), px(200.)), |w, cx| {
        crate::native::Root::mount_with(
            |scope, (log, focus)| {
                // As in a template, children are evaluated in the declaring scope first.
                let nested = scope.child(
                    1,
                    |scope, (log, focus)| {
                        let node = gpui::div().child(gpui::div().track_focus(&focus));
                        let save = Callback::new(move |_| log.borrow_mut().push("child"));
                        crate::command::bind(scope, node, &[Command::Save], save).into_any_element()
                    },
                    (log.clone(), focus),
                );
                scope.returned(
                    0,
                    |scope, (log, nested)| {
                        let node = gpui::div().child(nested);
                        let save = Callback::new(move |_| log.borrow_mut().push("root"));
                        crate::command::bind(scope, node, &[Command::Save], save).into_any_element()
                    },
                    (log, nested),
                )
            },
            args,
            w,
            cx,
        )
    });
    let mut view = VisualTestContext::from_window(*window, &app);
    view.update(|w, _| w.activate_window());
    app.run_until_parked();
    let save = || {
        app.update(|cx| cx.dispatch_action(action(Command::Save)));
        app.run_until_parked();
    };
    save();
    assert_eq!(*log.borrow(), ["root"]);
    view.update(|w, cx| w.focus(&focus, cx));
    app.run_until_parked();
    save();
    assert_eq!(*log.borrow(), ["root", "child"]);
}

#[test]
fn quit_protects_startup_documents_without_an_application_menu() {
    let app = TestAppContext::single();
    let guard = CloseGuard::default();
    guard.set_blocked(true);
    let config = Application::new().window_with(
        Options::new("unsaved").close_guard(guard.clone()),
        root,
        Document {
            enabled: &[],
            log: Default::default(),
        },
    );
    app.update(|cx| {
        gpui_base::init(cx);
        install(cx, config.menus, config.dock);
        cx.set_global(tray::Tracking::default());
        super::super::start(cx, config.windows, Default::default());
        Lifecycle::request_quit(cx);
        assert!(!cx.global::<Lifecycle>().quit_requested);
    });
    app.run_until_parked();
    app.update(|cx| {
        assert!(!cx.has_global::<Installed>());
        Lifecycle::request_quit(cx);
        assert!(!cx.global::<Lifecycle>().quit_requested);
        guard.set_blocked(false);
        Lifecycle::request_quit(cx);
        assert!(cx.global::<Lifecycle>().quit_requested);
    });
}

#[test]
fn tray_and_menu_share_guards_and_drop_late_actions() {
    let app = TestAppContext::single();
    let guard = CloseGuard::default();
    guard.set_blocked(true);
    let doc = Document {
        enabled: &[],
        log: Default::default(),
    };
    let config = Application::new()
        .menus([Menu::new("App").items([MenuItem::quit("Quit")])])
        .window_with(Options::new("left"), root, doc.clone())
        .window_with(Options::new("right").close_guard(guard.clone()), root, doc);
    app.update(|cx| {
        gpui_base::init(cx);
        install(cx, config.menus, config.dock);
        cx.set_global(tray::Tracking::default());
        super::super::start(cx, config.windows, Default::default());
    });
    app.run_until_parked();
    let windows = app.windows();
    let guarded = app.update(|cx| {
        windows
            .iter()
            .copied()
            .find(|w| cx.global::<Lifecycle>().guards.contains_key(&w.window_id()))
            .unwrap()
    });
    let other = *windows.iter().find(|w| **w != guarded).unwrap();
    app.update(|cx| other.update(cx, |_, w, _| w.activate_window()).unwrap());
    app.run_until_parked();
    app.update(|cx| {
        cx.global_mut::<tray::Tracking>().last = Some(guarded);
        tray::reopen(cx);
        assert_eq!(cx.active_window(), Some(other));
    });
    app.run_until_parked();
    app.update(|cx| {
        assert_eq!(cx.active_window(), Some(guarded));
        cx.dispatch_action(&Quit);
        tray::post(&cx.to_async(), Lifecycle::request_quit);
    });
    app.run_until_parked();
    app.update(|cx| {
        assert!(!cx.global::<Lifecycle>().quit_requested);
        guard.set_blocked(false);
        tray::post(&cx.to_async(), Lifecycle::request_quit);
        cx.remove_global::<tray::Tracking>();
    });
    app.run_until_parked();
    app.update(|cx| assert!(!cx.global::<Lifecycle>().quit_requested));
}

#[test]
fn native_actions_follow_focus_and_quit_consults_background_documents() {
    let app = TestAppContext::single();
    let left = Document {
        enabled: &[Command::Open],
        log: Default::default(),
    };
    let right = Document {
        enabled: &[Command::Save],
        log: Default::default(),
    };
    let guard = CloseGuard::default();
    guard.set_blocked(true);
    let config = Application::new()
        .menus([
            Menu::new("应用").items([
                MenuItem::hide("隐藏"),
                MenuItem::separator(),
                MenuItem::quit("退出"),
            ]),
            Menu::new("文件").items([
                MenuItem::command("打开", Command::Open),
                MenuItem::command("保存", Command::Save),
            ]),
        ])
        .window_with(Options::new("left"), root, left.clone())
        .window_with(
            Options::new("right").close_guard(guard.clone()),
            root,
            right.clone(),
        );
    app.update(|cx| {
        gpui_base::init(cx);
        install(cx, config.menus, config.dock);
        super::super::start(cx, config.windows, Default::default());
    });
    app.run_until_parked();
    let menus = app.update(|cx| cx.get_menus().unwrap());
    let get = |menu: usize, index: usize| {
        let OwnedMenuItem::Action { action, .. } = &menus[menu].items[index] else {
            panic!("expected action")
        };
        action.as_ref()
    };
    let (open, save, quit) = (get(1, 0), get(1, 1), get(0, 2));
    let windows = app.windows();
    let activate = |title: &str| {
        let mut view = windows
            .iter()
            .find_map(|&w| {
                let mut view = VisualTestContext::from_window(w, &app);
                (view.window_title().as_deref() == Some(title)).then_some(view)
            })
            .unwrap();
        view.update(|window, _| window.activate_window());
        app.run_until_parked();
        view
    };
    let invoke = |action: &dyn Action| {
        app.update(|cx| cx.dispatch_action(action));
        app.run_until_parked();
    };
    let mut view = activate("left");
    app.update(|cx| {
        assert!(cx.is_action_available(open));
        assert!(!cx.is_action_available(save));
    });
    view.simulate_click(point(px(250.), px(200.)), Modifiers::none());
    view.run_until_parked();
    invoke(open);
    invoke(save);
    assert_eq!(*left.log.borrow(), [Command::Open]);
    invoke(quit);
    app.update(|cx| {
        assert!(!cx.global::<Lifecycle>().quit_requested);
        assert!(!cx.is_action_available(open));
        assert!(cx.is_action_available(save));
    });
    invoke(save);
    assert_eq!(*right.log.borrow(), [Command::Save]);
    invoke(quit);
    app.update(|cx| assert!(!cx.global::<Lifecycle>().quit_requested));
    guard.set_blocked(false);
    app.update(|cx| cx.global_mut::<Lifecycle>().pending = 1);
    invoke(quit);
    app.update(|cx| {
        assert!(!cx.global::<Lifecycle>().quit_requested);
        cx.global_mut::<Lifecycle>().pending = 0;
    });
    invoke(quit);
    app.update(|cx| assert!(cx.global::<Lifecycle>().quit_requested));
}
