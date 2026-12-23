use gpui::{TestAppContext, point, px, size};
use rui::native::{Root, init};

#[test]
fn native_controls() {
    let mut app = TestAppContext::single();
    app.update(init);
    let (_, cx) = app.add_window_view(|w, cx| Root::mount(crate::app::render, w, cx));
    cx.simulate_resize(size(px(380.), px(216.)));
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let mut check = |click: Option<(f32, f32)>, gift: &str, enabled: usize| {
        if let Some((x, y)) = click {
            cx.simulate_click(point(px(x), px(y)), Default::default());
            cx.run_until_parked();
        }
        cx.update(|w, _| {
            let tree = w.debug_a11y_tree_json().unwrap();
            for label in ["增加", "减少", gift, "重置"] {
                assert!(tree.contains(label), "{tree}");
            }
            assert_eq!(tree.matches("\"Click\"").count(), enabled, "{tree}");
        });
    };
    check(None, "未选择", 2);
    check(Some((336., 76.)), "未选择", 4);
    for _ in 3..=8 {
        check(Some((336., 76.)), "未选择", 4);
    }
    check(Some((336., 76.)), "未选择", 3);
    check(Some((336., 76.)), "未选择", 3);
    check(Some((336., 118.)), "已选择", 3);
    check(Some((336., 178.)), "未选择", 2);
}
