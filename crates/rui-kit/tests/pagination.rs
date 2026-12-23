use gpui::{TestAppContext, VisualTestContext};
use rui::{
    Callback,
    native::{Root, Scope, View, init},
};
use rui_kit::Pagination;
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Model {
    page: usize,
    pages: usize,
    requests: Vec<usize>,
}
fn render(scope: &mut Scope<'_>, model: Rc<RefCell<Model>>) -> View {
    let data = model.borrow();
    let events = model.clone();
    Pagination::render(
        scope,
        Pagination::Props::builder()
            .label("Results".into())
            .page(data.page)
            .pages(data.pages)
            .on_change(Callback::new(move |page| {
                events.borrow_mut().requests.push(page)
            }))
            .finish_props(),
    )
}
#[test]
fn zero_single_last_shrunk_and_rejected_pages_are_not_silent_model_edits() {
    let mut app = TestAppContext::single();
    app.update(init);
    let model = Rc::new(RefCell::new(Model::default()));
    let data = model.clone();
    let (_, cx) = app.add_window_view(move |w, cx| Root::mount_with(render, data, w, cx));
    cx.update(|w, _| w.activate_window());
    cx.simulate_accessibility_activation();
    cx.run_until_parked();
    let set = |cx: &mut VisualTestContext, page, pages| {
        model.borrow_mut().page = page;
        model.borrow_mut().pages = pages;
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
            w.debug_a11y_tree_json().unwrap()
        })
    };
    assert!(!set(cx, 1, 0).contains("Results"));
    assert!(set(cx, 0, 1).contains("第 1 页"));
    cx.simulate_keystrokes("tab enter");
    assert!(model.borrow().requests.is_empty());
    assert!(set(cx, usize::MAX, usize::MAX).contains(&format!("第 {} 页", usize::MAX)));
    let shrunk = set(cx, usize::MAX, 2);
    assert!(shrunk.contains("第 2 页") && !shrunk.contains("第 3 页"));
    assert!(model.borrow().requests.is_empty());
    set(cx, 1, 2);
    cx.update(|w, cx| w.blur(cx));
    for key in ["tab", "enter", "tab", "enter", "enter"] {
        cx.simulate_keystrokes(key);
        cx.simulate_event(gpui::KeyUpEvent {
            keystroke: gpui::Keystroke::parse(key).unwrap(),
        });
        cx.run_until_parked();
    }
    assert_eq!(model.borrow().requests, [2, 2]);
}
