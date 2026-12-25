use crate::{APPLIED, DROPS, List, MOUNTS, PENDING, Requests};
use gpui::{Modifiers, TestAppContext, VisualTestContext, point, px, size};
use rui::native::{Root, init};

fn click(window: &mut VisualTestContext, x: f32, y: f32) {
    window.simulate_click(point(px(x), px(y)), Modifiers::none());
    window.run_until_parked();
}

fn exercise(cycles: usize) {
    let mut app = TestAppContext::single();
    app.update(init);
    let size = size(px(400.), px(300.));
    let anchor = app.open_window(size, |_, _| gpui::Empty);
    for cycle in 1..=cycles {
        let (mounted, dropped) = (MOUNTS.get(), DROPS.get());
        let counts = || (MOUNTS.get() - mounted, DROPS.get() - dropped);
        let list = app.open_window(size, |w, cx| {
            Root::mount_with(List::render, List::Props { ids: vec![0, 1] }, w, cx)
        });
        let requests = app.open_window(size, |w, cx| Root::mount(Requests::render, w, cx));
        let weak_list = list.root(&mut app).unwrap().downgrade();
        let weak_requests = requests.root(&mut app).unwrap().downgrade();
        let mut rows = VisualTestContext::from_window(*list, &app);
        let mut work = VisualTestContext::from_window(*requests, &app);
        app.run_until_parked();
        assert_eq!(counts(), (2, 0));
        click(&mut rows, 20., 20.); // Reverse without remounting.
        assert_eq!(counts(), (2, 0));
        click(&mut rows, 120., 180.); // Remove the row that moved down.
        assert_eq!(counts(), (2, 1));
        click(&mut rows, 20., 60.);
        assert_eq!(counts(), (3, 1));
        let take = || PENDING.with_borrow_mut(|pending| pending.pop().unwrap());
        click(&mut work, 10., 60.);
        take().send(1).unwrap();
        app.run_until_parked();
        APPLIED.with_borrow_mut(|results| {
            assert_eq!(results.as_slice(), &[1]);
            results.clear();
        });
        click(&mut work, 10., 60.);
        let cancelled = take();
        click(&mut work, 10., 100.);
        let _ = cancelled.send(2);
        app.run_until_parked();
        APPLIED.with_borrow(|results| assert!(results.is_empty()));
        click(&mut work, 10., 60.);
        let pending = take();
        rows.update(|window, _| window.remove_window());
        work.update(|window, _| window.remove_window());
        app.run_until_parked();
        let _ = pending.send(3);
        app.run_until_parked();
        assert_eq!(app.windows(), [*anchor]);
        assert!(weak_list.upgrade().is_none() && weak_requests.upgrade().is_none());
        assert_eq!(counts(), (3, 3));
        APPLIED.with_borrow(|results| assert!(results.is_empty()));
        PENDING.with_borrow(|pending| assert!(pending.is_empty()));
        #[cfg(target_os = "macos")]
        if cycle.is_multiple_of(20) {
            let output = std::process::Command::new("/bin/ps")
                .args(["-o", "rss=", "-p", &std::process::id().to_string()])
                .output()
                .unwrap();
            assert!(output.status.success());
            println!(
                "after {cycle} pairs: RSS {} KiB",
                String::from_utf8(output.stdout).unwrap().trim()
            );
        }
        #[cfg(not(target_os = "macos"))]
        let _ = cycle;
    }
    app.quit();
}

#[test]
fn changing_one_key_releases_only_its_children_and_discards_late_work() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (mounted, dropped) = (MOUNTS.get(), DROPS.get());
    let counts = || (MOUNTS.get() - mounted, DROPS.get() - dropped);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(crate::Keyed::render, w, cx));
    cx.run_until_parked();
    assert_eq!(counts(), (2, 0));
    let take = || PENDING.with_borrow_mut(|pending| pending.pop().unwrap());
    for cycle in 1..=3 {
        click(cx, 10., 60.);
        let late = take();
        click(cx, 10., 20.);
        assert_eq!(counts(), (2 + cycle, cycle));
        let _ = late.send(1);
        cx.run_until_parked();
        APPLIED.with_borrow(|results| assert!(results.is_empty()));
    }
    click(cx, 10., 60.);
    take().send(2).unwrap();
    cx.run_until_parked();
    assert_eq!(APPLIED.take(), [2]);
}

#[test]
fn closed_windows_release_keys_and_discard_late_work() {
    exercise(3);
}

#[test]
#[ignore = "run in an isolated Release test process for RSS sampling"]
fn repeated_window_lifetimes() {
    assert!(
        !std::hint::black_box(cfg!(debug_assertions)),
        "use --release"
    );
    exercise(200);
}

#[test]
fn retained_slots_survive_receiver_hiding_but_not_owner_removal() {
    use crate::{SlotLifetime, projection::sample};
    let mut app = TestAppContext::single();
    app.update(init);
    let props = SlotLifetime::Props::default();
    let source = props.source.clone();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(SlotLifetime::render, props, w, cx));
    cx.run_until_parked();
    let pending = || PENDING.with_borrow_mut(|p| p.pop().unwrap());
    click(cx, 10., 100.);
    assert_eq!(sample().child, (1, 0, 0));
    click(cx, 10., 140.);
    let active = pending();
    click(cx, 10., 20.);
    source.set(42);
    cx.run_until_parked();
    assert_eq!(sample().child, (1, 42, 0));
    active.send(7).unwrap();
    cx.run_until_parked();
    APPLIED.with_borrow(|v| assert_eq!(v, &[7]));
    click(cx, 10., 20.);
    click(cx, 10., 100.);
    assert_eq!(sample().child, (2, 42, 0));
    click(cx, 10., 140.);
    let old = pending();
    click(cx, 10., 60.);
    let _ = old.send(8);
    source.set(77);
    cx.run_until_parked();
    assert_eq!(sample().child, (2, 42, 0));
    APPLIED.with_borrow(|v| assert_eq!(v, &[7]));
    click(cx, 10., 60.);
    assert_eq!(sample().child, (0, 77, 0));
}

#[test]
fn audit_retained_subtree_survives_display_none() {
    for mask in 0..8 {
        hidden_session(mask & 1 != 0, mask & 2 != 0, mask & 4 != 0);
    }
}

fn hidden_session(retain_counter: bool, retain_worker: bool, ax: bool) {
    use crate::{AuditHidden, projection::sample};
    APPLIED.with_borrow_mut(Vec::clear);
    let mut app = TestAppContext::single();
    app.update(init);
    let props = AuditHidden::Props {
        retain_counter,
        retain_worker,
        ..Default::default()
    };
    let source = props.source.clone();
    let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(AuditHidden::render, props, w, cx));
    cx.run_until_parked();
    let pending = || PENDING.with_borrow_mut(|p| p.pop().unwrap());
    click(cx, 10., 100.);
    assert_eq!(sample().child, (1, 0, 0));
    click(cx, 10., 140.);
    let active = pending();
    click(cx, 10., 20.);
    active.send(7).unwrap();
    source.set(31);
    source.set(42);
    cx.run_until_parked();
    APPLIED.with_borrow(|v| assert_eq!(v, &[7]));
    if ax {
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
    }
    click(cx, 10., 20.);
    assert_eq!(sample().child, (1, 42, 0));
    click(cx, 10., 100.);
    assert_eq!(sample().child, (2, 42, 0));
    click(cx, 10., 140.);
    let old = pending();
    click(cx, 10., 20.);
    click(cx, 10., 60.);
    click(cx, 10., 60.);
    let _ = old.send(8);
    cx.run_until_parked();
    click(cx, 10., 20.);
    assert_eq!(sample().child, (0, 42, 0));
    APPLIED.with_borrow(|v| assert_eq!(v, &[7]));
    cx.update(|w, _| w.remove_window());
}
