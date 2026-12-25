//! Capture both ordinary labels and cases where moving padding/truncation
//! across a flex boundary may change shaping, clipping or alignment.
use gpui::{
    AppContext, HeadlessAppContext, InputEvent, ScrollDelta, ScrollEvent, div, point, prelude::*,
    px, size,
};
use rui::{
    Callback,
    native::{Root, Scope, View},
};
use rui_kit::{Row, Rows, VirtualList};
use std::{cell::Cell, fs, path::PathBuf, rc::Rc, sync::Arc};

const HEIGHT: f32 = 128.;

fn list(scope: &mut Scope, (style, disabled, revision): (usize, bool, Rc<Cell<usize>>)) -> View {
    revision.update(|n| n + 1);
    let detail = revision.get().to_string();
    let labels = [
        "ok",
        "abcdefghijklmnopqrstuvwxyz0123456789",
        "很长的中文内容需要省略号和正确的纵向对齐",
        "A\u{30a}g🦀\nB",
        "last",
    ];
    let rows = Rows::new(
        labels
            .iter()
            .enumerate()
            .map(|(i, label)| Row::new(i.to_string(), [*label, detail.as_str()])),
    );
    let view = VirtualList::render(
        scope,
        VirtualList::Props {
            label: "List".into(),
            rows,
            value: "2".into(),
            height: HEIGHT,
            disabled,
            on_change: Callback::new(|_| panic!("unexpected selection")),
        },
    );
    let container = div().size_full();
    let container = match style {
        0 => container,
        1 => container.text_center(),
        2 => container.text_right().line_height(px(10.)),
        3 => container.text_right(),
        4 => container.line_height(px(10.)),
        _ => unreachable!(),
    };
    container.child(view).into_any_element()
}

pub fn run() {
    let out = PathBuf::from(std::env::args_os().nth(2).expect("output directory"));
    fs::create_dir(&out).unwrap();
    let platform = gpui_platform::current_platform(true);
    let mut app = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    app.update(rui::native::init);
    let mut count = 0;
    for (width, scale) in [3., 19., 20., 21., 80., 159., 320.]
        .into_iter()
        .flat_map(|width| [1., 1.25, 1.5, 1.75, 2.].map(|scale| (width, scale)))
    {
        for (style, disabled) in [
            (0, false),
            (0, true),
            (1, false),
            (2, false),
            (3, false),
            (4, false),
        ] {
            objc2::rc::autoreleasepool(|_| {
                let revision = Rc::new(Cell::new(0));
                let h = app
                    .open_window(size(px(width), px(HEIGHT)), |w, cx| {
                        cx.new(|cx| {
                            Root::mount_with(list, (style, disabled, revision.clone()), w, cx)
                        })
                    })
                    .unwrap()
                    .into();
                app.simulate_window_scale_factor_change(h, scale);
                app.run_until_parked();
                app.update_window(h, |_, w, cx| w.draw(cx).clear(cx))
                    .unwrap();
                let mut previous = None;
                for step in 0..2 {
                    app.update_window(h, |_, w, cx| {
                        let position = point(px(width / 2.), px(42.));
                        w.dispatch_event(
                            gpui::MouseMoveEvent {
                                position,
                                ..Default::default()
                            }
                            .to_platform_input(),
                            cx,
                        );
                        if step == 1 {
                            w.dispatch_event(
                                ScrollEvent {
                                    position,
                                    delta: ScrollDelta::Pixels(point(px(0.), px(-13.))),
                                    ..Default::default()
                                }
                                .to_platform_input(),
                                cx,
                            );
                        }
                    })
                    .unwrap();
                    app.run_until_parked();
                    let image = app.capture_screenshot(h).unwrap();
                    assert_eq!(image.height(), (HEIGHT * scale) as u32);
                    assert!((image.width() as f32 - width * scale).abs() < 1.);
                    if width >= 80. {
                        // Inspect the interior of the second line, not a rounded corner
                        // or a transition between selected, hovered and plain rows.
                        let first = ((32. - 13. * step as f32 + 2.) * scale).ceil() as u32;
                        let last = first + (26. * scale) as u32;
                        assert!(
                            (first..last).any(|y| {
                                let bg = image.get_pixel(2, y);
                                (3..image.width() - 2).any(|x| image.get_pixel(x, y) != bg)
                            }),
                            "missing text on the long Latin row"
                        );
                        if let Some(first) = &previous {
                            assert!(first != &image, "scroll made no difference");
                        }
                    }
                    let name =
                        format!("w{width}-s{scale}-style{style}-disabled{disabled}-{step}.rgba");
                    // A new snapshot changes only the undisplayed second
                    // column. Replaying the body must leave every pixel intact.
                    let before = revision.get();
                    app.update_window(h, |root, _, cx| cx.notify(root.entity_id()))
                        .unwrap();
                    app.run_until_parked();
                    let replay = app.capture_screenshot(h).unwrap();
                    assert!(revision.get() > before, "parent did not refresh: {name}");
                    assert!(image == replay, "hidden data changed pixels: {name}");
                    fs::write(out.join(name), image.as_raw()).unwrap();
                    previous = Some(image);
                    count += 1;
                }
                app.update_window(h, |_, w, _| w.remove_window()).unwrap();
                app.run_until_parked();
            });
        }
    }
    assert_eq!(count, 420);
    println!("list_images={count}");
}
