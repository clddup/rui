// The compiler does not need to inspect the body of this Rust helper.
pub(crate) fn metric(data: &rui::Store<[u32; 3]>, slow: bool, broad: bool) -> u32 {
    let index = usize::from(slow);
    if broad {
        data.select(|v| *v)[index]
    } else {
        data.select(move |v| v[index])
    }
}

#[test]
fn selects_in_external_rust_follow_the_current_branch_and_resume_without_a_write() {
    use crate::Readout;
    use gpui::{TestAppContext, WindowVisibility};
    use rui::native::{Root, init};
    let mut app = TestAppContext::single();
    app.update(init);
    let p = Readout::Props::default();
    let (_, cx) =
        app.add_window_view(|window, cx| Root::mount_with(Readout::render, p.clone(), window, cx));
    cx.run_until_parked();
    assert!(p.builds.take() > 0);
    p.left.set([0, 1, 0]);
    p.right.set([111, 2, 0]);
    cx.run_until_parked();
    assert_eq!(p.builds.take(), 0);
    p.left.set([1, 1, 0]);
    cx.run_until_parked();
    assert_eq!(p.last.get(), 1);
    p.mode.set(true);
    cx.run_until_parked();
    assert_eq!(p.last.get(), 111);
    p.builds.set(0);
    p.left.set([2, 2, 0]);
    p.right.set([111, 3, 0]);
    cx.run_until_parked();
    assert_eq!(p.builds.take(), 0);
    cx.simulate_visibility_change(WindowVisibility::Hidden);
    cx.run_until_parked();
    p.builds.set(0);
    let writer = p.right.clone();
    std::thread::spawn(move || {
        for n in 1..=1000 {
            writer.set([n, n, 0])
        }
    })
    .join()
    .unwrap();
    cx.run_until_parked();
    assert_eq!(p.builds.get(), 0);
    cx.simulate_visibility_change(WindowVisibility::Visible);
    cx.run_until_parked();
    assert_eq!(p.last.get(), 1000);
}
