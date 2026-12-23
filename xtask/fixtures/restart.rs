//! Disposable SDK client. Report the revision actually rendered, not the source on disk.
use gpui::TestAppContext;
use rui::native::{Root, init};

rui::components!();

fn main() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(App::render, w, cx));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let tree = cx.update(|w, _| w.debug_a11y_tree_json().unwrap());
    let revision = [1, 2]
        .into_iter()
        .find(|n| tree.contains(&format!("Revision {n}")))
        .unwrap_or_else(|| panic!("missing revision: {tree}"));
    for _ in 0..1200 {
        println!("{revision} {} {}", std::process::id(), env!("OUT_DIR"));
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    panic!("preview was not reaped");
}
