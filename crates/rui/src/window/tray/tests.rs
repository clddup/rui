use super::*;
use crate::{Application, Command, Menu, Window as Options};
use gpui::{IntoElement, TestAppContext};
use std::{cell::Cell, rc::Rc};

#[test]
fn desktop_reports_missing_tray_after_dispatch_and_discards_callback_after_quit() {
    let app = TestAppContext::single();
    let called = Rc::new(Cell::new(false));
    app.update(|cx| {
        cx.set_global(Lifecycle {
            started: true,
            ..Default::default()
        });
        desktop::with_desktop(cx, |desktop| {
            let received = called.clone();
            desktop.request_tray(Tray::new("Desk"), move |result, _| {
                assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotFound);
                received.set(true);
            });
        });
        assert!(!called.get());
    });
    app.run_until_parked();
    assert!(called.get());
    app.update(|cx| {
        desktop::with_desktop(cx, |desktop| {
            desktop.request_tray(Tray::new("Desk"), |_, _| panic!("after quit"));
        });
        cx.global_mut::<Lifecycle>().quit_requested = true;
    });
    app.run_until_parked();
}

#[test]
fn validate_nested_tray_commands_and_require_an_escape_for_resident_apps() {
    let nested = |item| {
        Tray::new("Desk").menu([
            MenuItem::show("Show"),
            MenuItem::submenu(Menu::new("More").items([item])),
        ])
    };
    let quit = MenuItem::quit("Quit");
    nested(quit.clone()).validate_content(false, true).unwrap();
    let mut cases = vec![
        nested(MenuItem::command("Save", Command::Save)),
        nested(MenuItem::action("A", "settings")),
        nested(MenuItem::action("A", "\n")),
        Tray::new("").icon([]),
        Tray::new("Desk").tooltip("\n"),
    ];
    for tray in cases.drain(..) {
        assert!(tray.validate_content(false, false).is_err());
    }
    nested(MenuItem::action("A", "settings"))
        .validate_content(true, false)
        .unwrap();
    let disabled_parent = MenuItem::submenu(Menu::new("More").items([quit.clone()])).disabled(true);
    for tray in [
        nested(quit.clone().disabled(true)),
        Tray::new("Desk").menu([MenuItem::show("Show"), disabled_parent]),
        Tray::new("Desk").menu([quit]),
    ] {
        assert!(tray.validate_content(true, true).is_err());
        tray.validate_content(true, false).unwrap();
    }
}

#[test]
fn persistent_modes_reject_missing_trays_before_starting() {
    let root = |_: &mut crate::native::Scope, ()| gpui::div().into_any_element();
    for app in [
        Application::new().resident_window(Options::new("Desk"), root),
        Application::new()
            .optional_tray(Tray::new("Desk"))
            .resident_window(Options::new("Desk"), root),
        Application::new()
            .hide_on_last_close(true)
            .window(Options::new("Desk"), root),
    ] {
        assert_eq!(
            app.try_run().unwrap_err().kind(),
            io::ErrorKind::InvalidInput
        );
    }
}

#[test]
fn lost_tray_recreates_at_most_one_root_and_restores_normal_exit() {
    let app = TestAppContext::single();
    let root = |_: &mut crate::native::Scope, ()| gpui::div().into_any_element();
    let config = Application::new().resident_window(Options::new("resident"), root);
    app.update(|cx| {
        gpui_base::init(cx);
        let first = config.resident.as_ref().unwrap()();
        cx.set_global(Tracking {
            hide_last: true,
            resident: config.resident,
            ..Default::default()
        });
        super::super::start(cx, vec![first], Default::default());
    });
    app.run_until_parked();
    let first = app.windows()[0];
    app.update(|cx| first.update(cx, |_, w, _| w.remove_window()).unwrap());
    app.run_until_parked();
    assert!(app.windows().is_empty());
    app.update(|cx| {
        cx.global_mut::<Lifecycle>().hide_requested = true;
        unavailable(cx);
        unavailable(cx);
        assert!(!cx.global::<Tracking>().hide_last);
        assert!(!cx.global::<Lifecycle>().hide_requested);
        assert_eq!(cx.global::<Lifecycle>().pending, 1);
    });
    app.run_until_parked();
    let restored = app.windows()[0];
    assert_eq!(app.windows().len(), 1);
    app.update(|cx| restored.update(cx, |_, w, _| w.remove_window()).unwrap());
    app.run_until_parked();
    app.update(|cx| assert!(cx.global::<Lifecycle>().quit_requested));
}

#[cfg(all(target_os = "linux", feature = "linux-tray"))]
#[test]
fn wayland_never_exposes_hide_or_residency() {
    let normal = Tray::new("Desk");
    normal.validate(false, false).unwrap();
    assert_eq!(
        normal.validate(false, true).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
    let nested = normal.menu([MenuItem::submenu(
        Menu::new("View").items([MenuItem::hide("Hide")]),
    )]);
    assert_eq!(
        nested.validate(false, false).unwrap_err().kind(),
        io::ErrorKind::Unsupported
    );
}

#[test]
fn last_close_reopens_a_fresh_root_once_and_still_allows_quit() {
    let app = TestAppContext::single();
    let mounts = Rc::new(Cell::new(0));
    let config = Application::new().resident_window_with(
        Options::new("resident"),
        |scope, count: Rc<Cell<u32>>| {
            scope.with_state(
                count,
                |count| count.set(count.get() + 1),
                |_, _, _, _| gpui::div().into_any_element(),
            )
        },
        mounts.clone(),
    );
    app.update(|cx| {
        gpui_base::init(cx);
        let first = config.resident.as_ref().unwrap()();
        cx.set_global(Tracking {
            resident: config.resident,
            ..Default::default()
        });
        super::super::start(cx, vec![first], Default::default());
    });
    app.run_until_parked();
    let original = app.windows()[0];
    app.update(|cx| original.update(cx, |_, w, _| w.remove_window()).unwrap());
    app.run_until_parked();
    assert!(app.windows().is_empty());
    app.update(|cx| {
        desktop::install(
            cx,
            Rc::new(|_, desk| {
                desk.hide();
                desk.show();
            }),
        );
        desktop::dispatch(cx, "restore");
    });
    app.update(|cx| {
        assert!(!cx.global::<Lifecycle>().quit_requested);
        assert_eq!(cx.global::<Lifecycle>().pending, 1);
        show(cx);
        show(cx);
        reopen(cx);
        assert_eq!(cx.global::<Lifecycle>().pending, 1);
    });
    app.run_until_parked();
    assert_eq!(app.windows().len(), 1);
    assert_ne!(app.windows()[0], original);
    assert_eq!(mounts.get(), 2);
    app.update(|cx| {
        Lifecycle::request_quit(cx);
        assert!(cx.global::<Lifecycle>().quit_requested);
    });
}
