use gpui::{TestAppContext, VisualTestContext, div, prelude::*, px};
use rui::native::{Root, init};
use rui_kit::Label;
use std::{cell::RefCell, rc::Rc};

#[test]
fn labels_keep_full_values_across_truncation_and_updates_without_extra_tab_stops() {
    let mut app = TestAppContext::single();
    app.update(init);
    let first = "很长的中文内容，在窄窗口中仍应提供完整文字";
    let value = Rc::new(RefCell::new(first.to_string()));
    let (_, cx) = app.add_window_view(|w, cx| {
        Root::mount_with(
            |scope, text: Rc<RefCell<String>>| {
                let mut line = div().w(px(52.)).flex().flex_col();
                for (key, text) in [text.borrow().clone(), "第二行".into(), " ".into()]
                    .into_iter()
                    .enumerate()
                {
                    line = line.child(scope.child(key as _, Label::render, Label::Props { text }));
                }
                line.into_any_element()
            },
            value.clone(),
            w,
            cx,
        )
    });
    cx.simulate_accessibility_activation();
    let draw = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            let tree = w.debug_a11y_tree_json().unwrap();
            assert_eq!(tree.matches(r#""role": "Label""#).count(), 2);
            assert!(tree.contains(r#""value": "第二行""#));
            assert!(tree.contains(r#""tab_stop_count": 0"#));
            tree
        })
    };
    assert!(draw(cx).contains(first));
    value.replace("修改后".into());
    let next = draw(cx);
    assert!(!next.contains(first));
    assert!(next.contains(r#""value": "修改后""#));
}
