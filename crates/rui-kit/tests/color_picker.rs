use gpui::{TestAppContext, point, px, size};
use rui::{
    Callback,
    native::{Root, init},
};
use rui_kit::ColorPicker;
use std::{cell::RefCell, rc::Rc};

#[test]
fn each_request_preserves_other_channels_even_when_parent_rejects_it() {
    for disabled in [false, true] {
        let mut app = TestAppContext::single();
        app.update(init);
        let requests = Rc::new(RefCell::new(Vec::new()));
        let out = requests.clone();
        let props = ColorPicker::Props::builder()
            .label("线条".into())
            .value(0xff123456)
            .disabled(disabled)
            .on_change(Callback::new(move |color| out.borrow_mut().push(color)))
            .finish_props();
        let (_, cx) =
            app.add_window_view(|w, cx| Root::mount_with(ColorPicker::render, props, w, cx));
        cx.simulate_resize(size(px(300.), px(180.)));
        cx.update(|w, _| w.activate_window());
        cx.run_until_parked();
        for (i, y) in [54., 90., 126.].into_iter().enumerate() {
            requests.borrow_mut().clear();
            cx.simulate_click(point(px(140.), px(y)), Default::default());
            cx.run_until_parked();
            cx.simulate_keystrokes("end");
            cx.run_until_parked();
            if disabled {
                assert!(requests.borrow().is_empty());
            } else {
                let expected = [0xff3456, 0x12ff56, 0x1234ff][i];
                assert_eq!(requests.borrow().last(), Some(&expected));
            }
        }
    }
}
