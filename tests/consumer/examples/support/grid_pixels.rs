//! Compare pixels, not just accessibility metadata: after scrolling 400
//! columns, the visible area must match a direct grid starting at column 400.
use gpui::{AppContext, HeadlessAppContext, InputEvent, ScrollDelta, ScrollEvent, point, px, size};
use rui::{
    Callback,
    native::{Root, Scope, View},
};
use rui_kit::{DataGrid, Row, Rows};
use std::{ops::Range, sync::Arc};

fn grid(scope: &mut Scope<'_>, columns: Range<usize>) -> View {
    let rows = Rows::new((0..3).map(|r| {
        Row::new(
            format!("k{r}"),
            columns.clone().map(|c| format!("r{r}c{c}")),
        )
    }));
    DataGrid::render(
        scope,
        DataGrid::Props::builder()
            .rows(rows)
            .headers(columns.map(|c| format!("field-{c:04}")).collect())
            .column_width(120.)
            .height(96.)
            .value(Default::default())
            .on_change(Callback::new(|_| {}))
            .finish_props(),
    )
}

pub fn run() {
    let platform = gpui_platform::current_platform(true);
    let mut app = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    app.update(rui::native::init);
    for scale in [1., 1.25, 1.5, 2.] {
        objc2::rc::autoreleasepool(|_| {
            let [direct, wide] = [400..404, 0..512].map(|cols| {
                let h = app
                    .open_window(size(px(240.), px(128.)), |w, cx| {
                        cx.new(|cx| Root::mount_with(grid, cols, w, cx))
                    })
                    .unwrap()
                    .into();
                app.simulate_window_scale_factor_change(h, scale);
                app.run_until_parked();
                app.update_window(h, |_, w, cx| w.draw(cx).clear(cx))
                    .unwrap();
                h
            });
            let mut previous = None;
            for (step, deltas) in [[0., 48_000.], [60., 60.]].into_iter().enumerate() {
                let [a, b] = [(direct, deltas[0]), (wide, deltas[1])].map(|(h, delta)| {
                    app.update_window(h, |_, w, cx| {
                        // A zero scroll alone doesn't establish hover on the direct grid.
                        let position = point(px(80.), px(48.));
                        w.dispatch_event(
                            gpui::MouseMoveEvent {
                                position,
                                ..Default::default()
                            }
                            .to_platform_input(),
                            cx,
                        );
                        w.dispatch_event(
                            ScrollEvent {
                                position,
                                delta: ScrollDelta::Pixels(point(px(-delta), px(0.))),
                                ..Default::default()
                            }
                            .to_platform_input(),
                            cx,
                        );
                    })
                    .unwrap();
                    app.run_until_parked();
                    app.capture_screenshot(h).unwrap()
                });
                assert_eq!(
                    a.dimensions(),
                    ((240. * scale) as u32, (128. * scale) as u32)
                );
                assert_eq!(a.dimensions(), b.dimensions());
                // Reject two identically empty images, including blank individual rows.
                for row in 0..4 {
                    let y = (32. * scale) as u32 * row;
                    let bg = a.get_pixel(0, y);
                    assert!(
                        a.rows()
                            .skip(y as usize)
                            .take((32. * scale) as usize)
                            .flatten()
                            .any(|pixel| pixel != bg)
                    );
                }
                let diff = a.pixels().zip(b.pixels()).filter(|(x, y)| x != y).count();
                println!("scale={scale} step={step} differing_pixels={diff}");
                assert_eq!(diff, 0);
                if let Some(last) = previous.replace(a) {
                    assert!(last != b, "half-column scroll had no visible effect");
                }
            }
            for h in [direct, wide] {
                app.update_window(h, |_, w, _| w.remove_window()).unwrap();
            }
            app.run_until_parked();
        });
    }
}
