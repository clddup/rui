//! Render the real Workbench without creating any OS windows. The corresponding
//! accessibility test in src/tests.rs verifies the selected ID and modal labels.
#[cfg(not(target_os = "macos"))]
fn main() {
    eprintln!("capture currently requires macOS and Metal");
    std::process::exit(1);
}

#[cfg(target_os = "macos")]
rui::components!();

#[cfg(target_os = "macos")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use gpui::{
        AnyWindowHandle, AppContext, HeadlessAppContext, InputEvent, KeyUpEvent, Keystroke, px,
        size,
    };
    use std::{env, fs, path::PathBuf, sync::Arc};

    let output = PathBuf::from(
        env::args_os()
            .nth(1)
            .ok_or("expected a new output directory")?,
    );
    fs::create_dir(&output)?;
    let platform = gpui_platform::current_platform(true);
    let mut app = HeadlessAppContext::with_platform(
        platform.text_system(),
        Arc::new(rui::Assets::default()),
        gpui_platform::current_headless_renderer,
    );
    app.update(rui::native::init);
    let window: AnyWindowHandle = app
        .open_window(size(px(980.), px(676.)), |w, cx| {
            cx.new(|cx| rui::native::Root::mount(Workbench::render, w, cx))
        })?
        .into();
    app.update_window(window, |_, w, _| w.activate_window())?;
    let draw = |app: &mut HeadlessAppContext| {
        app.run_until_parked();
        app.update_window(window, |_, w, cx| w.draw(cx).clear(cx))
    };
    let keys = |app: &mut HeadlessAppContext,
                seq: &'static str|
     -> Result<(), Box<dyn std::error::Error>> {
        for key in seq.split_whitespace() {
            let keystroke = Keystroke::parse(key)?;
            app.update_window(window, |_, w, cx| {
                w.dispatch_keystroke(keystroke.clone(), cx);
                w.dispatch_event(KeyUpEvent { keystroke }.to_platform_input(), cx);
            })?;
            draw(app)?;
        }
        Ok(())
    };
    app.simulate_window_scale_factor_change(window, 1.);
    draw(&mut app)?;
    let form = app.capture_screenshot(window)?;
    assert_eq!(form.dimensions(), (980, 676));
    assert!(form.pixels().any(|p| p != form.get_pixel(0, 0)));
    form.save(output.join("form.png"))?;
    keys(&mut app, "tab enter")?;
    let help = app.capture_screenshot(window)?;
    assert_ne!(help.get_pixel(760, 112), form.get_pixel(760, 112));
    help.save(output.join("help.png"))?;
    keys(&mut app, "escape tab tab tab tab tab right enter")?;
    app.capture_screenshot(window)?
        .save(output.join("navigation.png"))?;
    keys(&mut app, "right enter")?;
    for (scale, file) in [(1u32, "themes.png"), (2, "themes-2x.png")] {
        app.simulate_window_scale_factor_change(window, scale as f32);
        draw(&mut app)?;
        let themes = app.capture_screenshot(window)?;
        assert_eq!(themes.dimensions(), (980 * scale, 676 * scale));
        // Sample inside the panel, editor and danger fill, away from text.
        for (t, y) in [
            (rui_kit::Theme::light(), 269),
            (rui_kit::Theme::dark(), 446),
        ] {
            for (x, row, rgb) in [
                (600, y - 108, t.panel),
                (600, y, t.surface),
                (866, y, t.danger_surface),
            ] {
                let pixel = themes.get_pixel(x * scale, row * scale);
                assert_eq!(&pixel.0[..3], &rgb.to_be_bytes()[1..], "{file}: {x},{row}");
            }
        }
        themes.save(output.join(file))?;
    }
    app.simulate_window_scale_factor_change(window, 1.);
    draw(&mut app)?;
    keys(
        &mut app,
        "right right right right enter tab down shift-down",
    )?;
    let grid = app.capture_screenshot(window)?;
    grid.save(output.join("grid.png"))?;
    keys(&mut app, "shift-tab shift-tab space")?;
    let disabled = app.capture_screenshot(window)?;
    for (image, fill) in [
        (&grid, rui_kit::Theme::light().accent),
        (&disabled, rui_kit::Theme::light().disabled_surface),
    ] {
        for y in [272, 312] {
            assert_eq!(&image.get_pixel(470, y).0[..3], &fill.to_be_bytes()[1..]);
        }
    }
    disabled.save(output.join("grid-disabled.png"))?;
    keys(&mut app, "space tab left enter shift-tab space")?;
    let readonly = app.capture_screenshot(window)?;
    readonly.save(output.join("schedule-readonly.png"))?;
    keys(&mut app, "space tab tab down down")?;
    let teams = app.capture_screenshot(window)?;
    teams.save(output.join("teams.png"))?;
    keys(&mut app, "enter tab enter right")?;
    let calendar = app.capture_screenshot(window)?;
    assert!(calendar != teams);
    calendar.save(output.join("calendar.png"))?;
    keys(&mut app, "enter tab right tab up")?;
    app.capture_screenshot(window)?
        .save(output.join("schedule.png"))?;
    keys(
        &mut app,
        "shift-tab shift-tab shift-tab shift-tab left enter tab tab right right right up shift-tab shift-tab",
    )?;
    // Two expanded levels, with the parent selected and the child on the canvas.
    for scale in [1u32, 2] {
        app.simulate_window_scale_factor_change(window, scale as f32);
        draw(&mut app)?;
        let tree = app.capture_screenshot(window)?;
        tree.save(output.join(format!("tree-{scale}x.png")))?;
        // Measure the actual ink, not the layout box (a text glyph can sit too low).
        for (x, y, light) in [(272, 209, true), (288, 237, false)] {
            let mut ink = ((y - 10) * scale..(y + 10) * scale).filter(|&row| {
                ((x - 8) * scale..(x + 8) * scale)
                    .any(|col| (tree.get_pixel(col, row)[0] > 127) == light)
            });
            let top = ink.next().expect("missing tree chevron");
            let bottom = ink.next_back().expect("incomplete tree chevron") + 1;
            assert!(
                (top + bottom).abs_diff(2 * y * scale) <= 2,
                "off-center tree chevron"
            );
        }
    }
    app.simulate_window_scale_factor_change(window, 1.);
    draw(&mut app)?;
    keys(
        &mut app,
        "tab tab right left tab right tab down tab tab right tab tab",
    )?;
    let files = app.capture_screenshot(window)?;
    files.save(output.join("files.png"))?;
    keys(&mut app, "shift-f10")?;
    let menu = app.capture_screenshot(window)?;
    assert!(menu != files, "file actions did not repaint");
    menu.save(output.join("file-actions.png"))?;
    keys(&mut app, "enter")?;
    let preview = app.capture_screenshot(window)?;
    assert!(preview.get_pixel(0, 0).0[0] < 200);
    preview.save(output.join("file-preview.png"))?;
    keys(
        &mut app,
        "escape shift-tab shift-tab shift-tab shift-tab shift-tab shift-tab shift-tab shift-tab left enter tab tab tab end",
    )?;
    let records = app.capture_screenshot(window)?;
    assert!(form != records, "navigation did not repaint");
    // End must reveal a selected row at the bottom of the viewport, not just
    // change focus. Sample inside the solid fill, well away from the text.
    assert!(records.get_pixel(850, 450).0[0] < 64);
    records.save(output.join("records.png"))?;
    keys(&mut app, "shift-tab shift-tab shift-tab shift-tab space")?;
    let disabled = app.capture_screenshot(window)?;
    let fill = rui_kit::Theme::light().disabled_surface.to_be_bytes();
    assert_eq!(&disabled.get_pixel(850, 450).0[..3], &fill[1..]);
    disabled.save(output.join("records-disabled.png"))?;
    keys(&mut app, "space tab tab tab space")?;
    let dialog = app.capture_screenshot(window)?;
    assert!(dialog.get_pixel(0, 0).0[0] < 200 && dialog.get_pixel(490, 338).0[0] > 240);
    dialog.save(output.join("dialog.png"))?;
    app.simulate_window_scale_factor_change(window, 2.);
    draw(&mut app)?;
    let large = app.capture_screenshot(window)?;
    assert_eq!(large.dimensions(), (1960, 1352));
    assert!(large.get_pixel(0, 0).0[0] < 200 && large.get_pixel(980, 676).0[0] > 240);
    large.save(output.join("dialog-2x.png"))?;
    keys(&mut app, "escape")?;
    let restored = app.capture_screenshot(window)?;
    assert!(restored.get_pixel(0, 0).0[0] > 240 && restored.get_pixel(1700, 900).0[0] < 64);
    // The 18px table icon sits alone before the record-count selector.
    // A missing icon leaves the same layout and a completely white slot.
    for (frame, scale) in [(&records, 1u32), (&restored, 2)] {
        let ink = frame
            .enumerate_pixels()
            .filter(|(x, y, p)| {
                (258 * scale..276 * scale).contains(x)
                    && (145 * scale..163 * scale).contains(y)
                    && p[0] < 128
            })
            .count();
        assert!(ink > 20, "missing table icon at {scale}x");
    }
    restored.save(output.join("records-2x.png"))?;
    println!(
        "Metal: form → help → themes 1x/2x → grid → disabled → schedule → file preview → last row → dialog → 2x → dismiss: {}",
        output.display()
    );
    Ok(())
}
