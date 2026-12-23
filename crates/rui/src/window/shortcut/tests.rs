use super::*;
use gpui::TestAppContext;
use std::cell::Cell;

#[test]
fn modified_keys_use_host_conventions_and_protect_documents() {
    for os in [
        OperatingSystem::Mac,
        OperatingSystem::Linux,
        OperatingSystem::Windows,
    ] {
        for key in [
            "k",
            "ctrl",
            "shift-k",
            "ctrl-fn-1",
            "ctrl-alt-π",
            "secondary-s",
            "secondary-n",
            "secondary-shift-s",
            "secondary-o",
            "ctrl-k->q",
        ] {
            assert!(GlobalShortcut::new(key, "go").parse(os).is_err(), "{key}");
        }
        for key in ["ctrl-alt-k", "secondary-alt-space", "alt-0"] {
            assert!(GlobalShortcut::new(key, "go").parse(os).is_ok());
        }
        assert!(GlobalShortcut::new("ctrl-k", " ").parse(os).is_err());
    }
}

#[test]
fn closing_a_component_cancels_pending_consent_and_releases_the_key() {
    use gpui::AppContext;
    let app = TestAppContext::single();
    let request = || GlobalShortcut::new("ctrl-alt-k", "open");
    let view = app.update(|cx| {
        cx.set_global(Lifecycle {
            started: true,
            ..Default::default()
        });
        desktop::install(cx, Rc::new(|_, _| {}));
        let view = cx.new(|_| crate::task::Instance::new((), None));
        view.update(cx, |instance, cx| {
            Task::scoped_foreground(
                move |cx| {
                    let reservation = request().reserve(cx).unwrap();
                    async move {
                        std::future::pending::<()>().await;
                        drop(reservation);
                    }
                },
                |_, ()| -> () { panic!("must not complete") },
            )
            .start(instance, cx);
        });
        view
    });
    app.run_until_parked();
    app.update(|cx| assert!(request().reserve(cx).is_err()));
    drop(view);
    app.update(|_| {});
    app.run_until_parked();
    app.update(|cx| assert!(request().reserve(cx).is_ok()));
}

#[test]
fn held_registration_ignores_released_events_and_shutdown_without_a_tray() {
    let app = TestAppContext::single();
    let count = Rc::new(Cell::new(0));
    let request = GlobalShortcut::new("ctrl-alt-k", "quick");
    let released = Rc::new(Cell::new(0));
    let lease = || {
        let released = released.clone();
        Lease {
            label: Some("chosen".into()),
            cleanup: Some(Box::new(move || released.set(released.get() + 1))),
        }
    };
    let (tx, rx) = async_channel::bounded(10);
    let first = app.update(|cx| {
        cx.set_global(Lifecycle {
            started: true,
            ..Default::default()
        });
        assert!(request.reserve(cx).is_err());
        let count = count.clone();
        desktop::install(
            cx,
            Rc::new(move |action, _| {
                assert_eq!(action, "quick");
                count.set(count.get() + 1);
            }),
        );
        let pending = request.reserve(cx).unwrap();
        assert_eq!(
            GlobalShortcut::new("alt-ctrl-k", "other")
                .reserve(cx)
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        pending.attach(cx, lease(), rx).unwrap()
    });
    assert_eq!(first.trigger(), "chosen");
    tx.try_send(Event::Pressed).unwrap();
    tx.try_send(Event::Changed("other".into())).unwrap();
    app.run_until_parked();
    assert_eq!(first.trigger(), "other");
    assert_eq!(count.get(), 1);
    tx.try_send(Event::Pressed).unwrap();
    first.unregister();
    assert_eq!(released.get(), 1);
    let (next, rx) = async_channel::bounded(10);
    let second = app.update(|cx| {
        request
            .reserve(cx)
            .unwrap()
            .attach(cx, lease(), rx)
            .unwrap()
    });
    app.run_until_parked();
    assert_eq!(count.get(), 1);
    drop(next);
    app.run_until_parked();
    assert!(!second.is_active());
    drop(second);
    assert_eq!(released.get(), 2);
    let (next, rx) = async_channel::bounded(10);
    let third = app.update(|cx| {
        request
            .reserve(cx)
            .unwrap()
            .attach(cx, lease(), rx)
            .unwrap()
    });
    next.try_send(Event::Pressed).unwrap();
    app.update(Lifecycle::request_quit);
    app.run_until_parked();
    assert_eq!(count.get(), 1);
    drop(third);
    assert_eq!(released.get(), 3);
}
