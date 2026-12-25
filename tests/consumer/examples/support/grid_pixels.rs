//! Compare pixels, not just accessibility metadata: after scrolling 400
//! columns, the visible area must match a direct grid starting at column 400.
use gpui::{
    AppContext, HeadlessAppContext, InputEvent, ScrollDelta, ScrollEvent, div, point, prelude::*,
    px, size,
};
use rui::{
    Callback,
    native::{Root, Scope, View},
};
use rui_kit::{DataGrid, Row, Rows};
use std::{fs, ops::Range, path::Path, sync::Arc};

fn grid(scope: &mut Scope<'_>, (columns, variable, height): (Range<usize>, bool, f32)) -> View {
    let mut rows = Vec::new();
    if variable {
        rows.push(Row::new("intro", vec!["extra"; 512]));
    }
    rows.extend((0..3).map(|r| {
        Row::new(
            format!("r{r}"),
            columns.clone().map(|c| {
                if variable {
                    "raw".to_owned()
                } else {
                    format!("r{r}c{c}")
                }
            }),
        )
    }));
    let renderer = variable.then(|| {
        DataGrid::CellRenderer::new(|cell| {
            Some(
                div()
                    .min_w_0()
                    .truncate()
                    .child(format!("{}c{}", cell.row.id, cell.column))
                    .into_any_element(),
            )
        })
    });
    DataGrid::render(
        scope,
        DataGrid::Props::builder()
            .rows(Rows::new(rows))
            .row_heights(if variable {
                DataGrid::RowHeights::new([("intro", 64.)])
            } else {
                Default::default()
            })
            .cell_renderer(renderer)
            .headers(columns.map(|c| format!("field-{c:04}")).collect())
            .column_width(120.)
            .height(height)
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
    if let Some(path) = std::env::args_os().nth(2) {
        capture_heights(&mut app, Path::new(&path));
    }
    // A one-row band uses the same 0..1 range as GPUI measurement.
    for (scale, lines) in [1., 1.25, 1.5, 2.]
        .into_iter()
        .flat_map(|s| [(s, 3), (s, 1)])
    {
        let height = 32. * lines as f32;
        objc2::rc::autoreleasepool(|_| {
            let [direct, wide, variable] = [(400..404, false), (0..512, false), (0..512, true)]
                .map(|(cols, variable)| {
                    let h = app
                        .open_window(size(px(240.), px(32. + height)), |w, cx| {
                            cx.new(|cx| Root::mount_with(grid, (cols, variable, height), w, cx))
                        })
                        .unwrap()
                        .into();
                    app.simulate_window_scale_factor_change(h, scale);
                    app.run_until_parked();
                    app.update_window(h, |_, w, cx| w.draw(cx).clear(cx))
                        .unwrap();
                    h
                });
            // Only the third grid has the extra 64px row above the target.
            app.update_window(variable, |_, w, cx| {
                w.dispatch_event(
                    ScrollEvent {
                        position: point(px(80.), px(48.)),
                        delta: ScrollDelta::Pixels(point(px(0.), px(-64.))),
                        ..Default::default()
                    }
                    .to_platform_input(),
                    cx,
                );
            })
            .unwrap();
            app.run_until_parked();
            let mut previous = None;
            for (step, deltas) in [[0., 48_000.], [60., 60.]].into_iter().enumerate() {
                let [a, b, c] = [
                    (direct, deltas[0]),
                    (wide, deltas[1]),
                    (variable, deltas[1]),
                ]
                .map(|(h, delta)| {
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
                    ((240. * scale) as u32, ((32. + height) * scale) as u32)
                );
                assert_eq!(a.dimensions(), b.dimensions());
                assert_eq!(a.dimensions(), c.dimensions());
                // Reject two identically empty images, including blank individual rows.
                for row in 0..=lines {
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
                let custom = a.pixels().zip(c.pixels()).filter(|(x, y)| x != y).count();
                println!(
                    "scale={scale} lines={lines} step={step} differing_pixels={diff} custom={custom}"
                );
                assert_eq!(diff, 0);
                assert_eq!(custom, 0);
                if let Some(last) = previous.replace(a) {
                    assert!(last != b, "half-column scroll had no visible effect");
                }
            }
            for h in [direct, wide, variable] {
                app.update_window(h, |_, w, _| w.remove_window()).unwrap();
            }
            app.run_until_parked();
        });
    }
}

// Compare the raw output of two builds. The uniform grid above is not a
// reference for rows whose snapped heights differ from one another.
fn capture_heights(app: &mut HeadlessAppContext, path: &Path) {
    fs::create_dir(path).unwrap();
    let rows = Rows::new((0..1024).map(|i| Row::new(i.to_string(), [format!("Record {i:04}")])));
    let heights = DataGrid::RowHeights::new((0..1024).map(|i| {
        let h = match i {
            8 => 4096.,
            _ if i % 5 == 0 => 32.,
            _ if i % 2 == 0 => 65.5,
            _ => 32.4,
        };
        (i.to_string(), h)
    }));
    let mut count = 0;
    for scale in [1., 1.25, 1.5, 1.75, 2.] {
        for height in [32., 96., 320.] {
            objc2::rc::autoreleasepool(|_| {
                let props = DataGrid::Props::builder()
                    .rows(rows.clone())
                    .headers(vec!["Records".into()])
                    .row_heights(heights.clone())
                    .height(height)
                    .value(["2".into(), "8".into()].into())
                    .on_change(Callback::new(|_| panic!("unexpected selection")))
                    .finish_props();
                let h = app
                    .open_window(size(px(240.), px(height + 32.)), |w, cx| {
                        cx.new(|cx| Root::mount_with(DataGrid::render, props, w, cx))
                    })
                    .unwrap()
                    .into();
                app.simulate_window_scale_factor_change(h, scale);
                app.run_until_parked();
                app.update_window(h, |_, w, cx| w.draw(cx).clear(cx))
                    .unwrap();
                let mut initial = None;
                for (i, dy) in [0., 13., 32.5, 500., 4000., 20000., 80000., -100000.]
                    .into_iter()
                    .enumerate()
                {
                    app.update_window(h, |_, w, cx| {
                        w.dispatch_event(
                            gpui::MouseMoveEvent {
                                position: point(px(80.), px(48.)),
                                ..Default::default()
                            }
                            .to_platform_input(),
                            cx,
                        );
                        w.dispatch_event(
                            ScrollEvent {
                                position: point(px(80.), px(48.)),
                                delta: ScrollDelta::Pixels(point(px(0.), px(-dy))),
                                ..Default::default()
                            }
                            .to_platform_input(),
                            cx,
                        );
                    })
                    .unwrap();
                    app.run_until_parked();
                    let image = app.capture_screenshot(h).unwrap();
                    assert_eq!(
                        image.dimensions(),
                        ((240. * scale) as u32, ((height + 32.) * scale) as u32)
                    );
                    fs::write(
                        path.join(format!("s{scale}-h{height}-{i}.rgba")),
                        image.as_raw(),
                    )
                    .unwrap();
                    if let Some(first) = &initial {
                        assert_eq!(
                            first == &image,
                            dy < 0.,
                            "scale={scale} height={height} step={i}"
                        );
                    }
                    initial.get_or_insert(image);
                    count += 1;
                }
                app.update_window(h, |_, w, _| w.remove_window()).unwrap();
                app.run_until_parked();
            });
        }
    }
    assert_eq!(count, 120);
    println!("height_images={count}");
}
