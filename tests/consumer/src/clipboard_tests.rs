use super::Clipboard::{self, Event};
use gpui::{
    ClipboardItem, InputEvent, Modifiers, MouseButton, MouseUpEvent, TestAppContext,
    VisualTestContext, point, px,
};
use rui::native::{Root, init};

fn mount(app: &mut TestAppContext, props: Clipboard::Props) -> &mut VisualTestContext {
    app.update(init);
    app.add_window_view(|window, cx| Root::mount_with(Clipboard::render, props, window, cx))
        .1
}

// Unlike simulate_click, leave the executor parked after the handler returns.
fn dispatch_click(cx: &mut VisualTestContext, y: f32) {
    let position = point(px(10.), px(y));
    cx.simulate_mouse_down(position, MouseButton::Left, Modifiers::none());
    cx.update(|window, cx| {
        let up = MouseUpEvent {
            position,
            button: MouseButton::Left,
            modifiers: Modifiers::none(),
            click_count: 1,
        };
        window.dispatch_event(up.to_platform_input(), cx);
    });
}

#[test]
fn copy_dispatches_immediately_and_paste_round_trips_plain_text() {
    for text in [
        "色笺\n第二行\n",
        "#385AFE",
        "rgb(56, 90, 254)",
        ":root {\n  --primary: #385AFE;\n  --paper: #FFFFFF;\n}",
        "",
    ] {
        let mut app = TestAppContext::single();
        let props = Clipboard::Props {
            text: text.into(),
            ..Default::default()
        };
        let log = props.log.clone();
        let cx = mount(&mut app, props);
        dispatch_click(cx, 20.);
        let expected = Some(ClipboardItem::new_string(text.into()));
        assert_eq!(cx.read_from_clipboard(), expected);
        cx.simulate_click(point(px(10.), px(100.)), Modifiers::none());
        assert_eq!(cx.read_from_clipboard(), expected, "disabled copy");
        dispatch_click(cx, 60.);
        assert_eq!(*log.borrow(), [Event::Read]);
        cx.run_until_parked();
        assert_eq!(
            *log.borrow(),
            [Event::Read, Event::Applied(Some(text.into()))]
        );
    }
}

#[test]
fn image_effects_round_trip_encoded_bytes_without_text_or_late_callbacks() {
    use rui::clipboard::{EncodedImage, ImageFormat};
    let mut app = TestAppContext::single();
    let props = Clipboard::Props::default();
    let log = props.log.clone();
    let cx = mount(&mut app, props);
    cx.write_to_clipboard(ClipboardItem::new_string("image.png".into()));
    dispatch_click(cx, 180.);
    cx.run_until_parked();
    assert_eq!(log.borrow_mut().pop(), Some(Event::Image(None)));
    dispatch_click(cx, 140.);
    dispatch_click(cx, 180.);
    cx.run_until_parked();
    assert_eq!(
        log.borrow_mut().pop(),
        Some(Event::Image(Some(EncodedImage {
            format: ImageFormat::Png,
            bytes: b"\x89PNG\r\n\x1a\n\0\xff".to_vec(),
        })))
    );
    dispatch_click(cx, 180.);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(*log.borrow(), [Event::Dropped]);
}

#[test]
fn closing_after_dispatch_drops_the_reader_before_the_result_is_applied() {
    let mut app = TestAppContext::single();
    let props = Clipboard::Props::default();
    let log = props.log.clone();
    let cx = mount(&mut app, props);
    cx.write_to_clipboard(ClipboardItem::new_string("late".into()));
    dispatch_click(cx, 60.);
    assert_eq!(*log.borrow(), [Event::Read]);
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(*log.borrow(), [Event::Read, Event::Dropped]);
}
