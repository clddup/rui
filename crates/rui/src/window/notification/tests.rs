use super::*;
use crate::{CloseGuard, Window, task::Instance};
use gpui::{AppContext, IntoElement, SystemNotificationResponse, TestAppContext};
use std::cell::RefCell;

const ID: AppIdentity = AppIdentity {
    identifier: "org.example.inbox",
    name: "收件箱",
};

#[test]
fn opt_in_and_validation_before_delivery() {
    let app = TestAppContext::single();
    assert!(app.app_identity().is_none());
    assert!(
        Application::new()
            .on_notification(|_, _, _| ())
            .validate_notifications()
            .is_err()
    );
    for bad in ["foo", "example.bad id", "example..org", "example/app.name"] {
        assert!(
            Application::new()
                .notifications(AppIdentity {
                    identifier: bad,
                    ..ID
                })
                .validate_notifications()
                .is_err()
        );
    }
    app.update(|cx| {
        let note = Notification::new("job", "完成");
        assert_eq!(
            note.clone().submit(cx).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
        cx.set_global(Lifecycle {
            started: true,
            ..Default::default()
        });
        install(cx, ID, None);
        assert!(note.clone().action("Open", "read").submit(cx).is_err());
        note.submit(cx).unwrap();
        install(cx, ID, Some(Rc::new(|_, _, _| ())));
        for invalid in [
            Notification::new("", "test"),
            Notification::new("job", "\n"),
            Notification::new("job", "ok").body("a\0b"),
            Notification::new("job", "ok")
                .action("Read", "read")
                .action("Copy", "read"),
            Notification::new("job", "ok").action("", "read"),
        ] {
            assert_eq!(
                invalid.submit(cx).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
        }
        assert_eq!(
            Window::new("test").options(cx).app_id.as_deref(),
            Some(ID.identifier)
        );
    });
    assert_eq!(app.shown_system_notifications().len(), 1);
    assert_eq!(
        app.app_identity(),
        Some((ID.identifier.into(), ID.name.into()))
    );
}

#[cfg(target_os = "macos")]
#[test]
fn missing_bundle_rejects_valid_requests_before_platform_dispatch() {
    let app = TestAppContext::single();
    app.update(|cx| {
        install(cx, ID, None);
        cx.global_mut::<Service>().missing_bundle = true;
        let note = Notification::new("job", "Done");
        assert_eq!(
            note.clone().submit(cx).unwrap_err().kind(),
            io::ErrorKind::NotConnected
        );
        cx.set_global(Lifecycle {
            started: true,
            ..Default::default()
        });
        assert_eq!(
            Notification::new("job", "").submit(cx).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(
            dismiss(cx, "").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        for error in [
            note.submit(cx).unwrap_err(),
            dismiss(cx, "job").unwrap_err(),
        ] {
            assert_eq!(error.kind(), io::ErrorKind::Unsupported);
            assert!(error.to_string().contains("cargo rui bundle"));
        }
    });
    assert!(app.shown_system_notifications().is_empty());
    assert!(app.dismissed_system_notifications().is_empty());
}

#[test]
fn notification_limits_and_shutdown_drop_queued_callbacks() {
    const LONG_ID: &str = concat!(
        "org.",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbx"
    );
    assert_eq!(LONG_ID.len(), 129);
    for (identifier, valid) in [(&LONG_ID[..128], true), (LONG_ID, false)] {
        assert_eq!(
            Application::new()
                .notifications(AppIdentity { identifier, ..ID })
                .validate_notifications()
                .is_ok(),
            valid
        );
    }
    let app = TestAppContext::single();
    app.update(|cx| {
        install(cx, ID, Some(Rc::new(|_, _, _| panic!("late response"))));
        assert_eq!(
            dismiss(cx, "job").unwrap_err().kind(),
            io::ErrorKind::NotConnected
        );
        cx.set_global(Lifecycle {
            started: true,
            ..Default::default()
        });
        assert_eq!(
            dismiss(cx, "\n").unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
        let four = (0..4).fold(Notification::new("job", "Title"), |n, i| {
            n.action("Open", i.to_string())
        });
        four.clone().submit(cx).unwrap();
        assert_eq!(
            four.action("More", "extra").submit(cx).unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    });
    app.simulate_system_notification_response(SystemNotificationResponse {
        tag: "job".into(),
        action_id: None,
    });
    app.update(|cx| cx.global_mut::<Lifecycle>().quit_requested = true);
    app.run_until_parked();
    assert_eq!(app.shown_system_notifications().len(), 1);
    assert!(app.dismissed_system_notifications().is_empty());
}

#[test]
fn tasks_and_external_responses_share_guards_without_a_menu_or_tray() {
    let mut app = TestAppContext::single();
    let log = Rc::new(RefCell::new(Vec::new()));
    let record = log.clone();
    let guard = CloseGuard::default();
    guard.set_blocked(true);
    let mut config = Application::new()
        .notifications(ID)
        .on_action(|_, _| panic!("a notification must never invoke a menu action"))
        .on_notification(move |tag, action, desk| {
            record
                .borrow_mut()
                .push((tag.to_owned(), action.map(str::to_owned)));
            if action.is_some() {
                desk.dismiss_notification(tag).unwrap();
                desk.request_quit();
            } else {
                desk.notify(Notification::new(tag, "Read")).unwrap();
            }
        })
        .window(Window::new("Editor").close_guard(guard.clone()), |_, ()| {
            gpui::div().into_any_element()
        });
    app.update(|cx| {
        gpui_base::init(cx);
        desktop::install(cx, config.actions.take().unwrap());
        install(cx, ID, config.response.take());
        super::super::start(cx, config.windows, Default::default());
    });
    let click = |action: Option<&'static str>| SystemNotificationResponse {
        tag: "job".into(),
        action_id: action.map(Into::into),
    };
    app.simulate_system_notification_response(click(None));
    app.run_until_parked();
    assert!(log.borrow().is_empty());
    let owner = app.new(|_| Instance::new(0u8, None));
    let submitted = |n: &mut u8, result: io::Result<()>| {
        result.unwrap();
        *n += 1;
    };
    owner.update(&mut app, |state, cx| {
        Notification::new("job", "Ready")
            .body("Line 1\nLine 2")
            .action("Quit", "quit")
            .show(submitted)
            .start(state, cx);
    });
    app.run_until_parked();
    let delivery = app.delivered_system_notifications();
    assert_eq!(delivery.len(), 1);
    assert_eq!(delivery[0].body, "Line 1\nLine 2");
    assert_eq!(delivery[0].actions[0].id, "quit");
    app.simulate_system_notification_response(click(None));
    app.run_until_parked();
    assert_eq!(app.shown_system_notifications().len(), 2);
    let delivery = app.delivered_system_notifications();
    assert_eq!(delivery.len(), 1);
    assert_eq!(delivery[0].title, "Read");
    app.simulate_system_notification_response(click(Some("quit")));
    app.run_until_parked();
    assert!(app.delivered_system_notifications().is_empty());
    app.update(|cx| assert!(!cx.global::<Lifecycle>().quit_requested));
    owner.update(&mut app, |state, cx| {
        Notification::dismiss("other", submitted).start(state, cx)
    });
    app.run_until_parked();
    assert_eq!(app.dismissed_system_notifications().len(), 2);
    assert_eq!(owner.read_with(&app, |state, _| state.state), 2);
    guard.set_blocked(false);
    app.simulate_system_notification_response(click(Some("quit")));
    app.run_until_parked();
    app.update(|cx| assert!(cx.global::<Lifecycle>().quit_requested));
    app.simulate_system_notification_response(click(None));
    app.run_until_parked();
    assert_eq!(
        *log.borrow(),
        [
            ("job".into(), None),
            ("job".into(), Some("quit".into())),
            ("job".into(), Some("quit".into()))
        ]
    );
}
