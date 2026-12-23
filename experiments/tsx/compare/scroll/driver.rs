use gpui::{
    AnyWindowHandle, AppContext, HeadlessAppContext, InputEvent, MouseButton, MouseDownEvent,
    MouseUpEvent, ScrollDelta, ScrollEvent, point, px, size,
};
use std::{cell::RefCell, path::PathBuf, sync::Arc, time::Instant};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
thread_local! { static SELECTED: RefCell<String> = const { RefCell::new(String::new()) }; }
fn selected(key: &str) {
    SELECTED.with_borrow_mut(|s| key.clone_into(s));
}
fn headers() -> Vec<String> {
    ["记录编号", "来源", "批次"].map(String::from).to_vec()
}
include!("../records/measure.rs");
fn records(n: usize) -> impl Iterator<Item = Row> {
    (1..=n).map(|i| {
        let id = format!("R-{i:05}");
        Row::new(
            id.clone(),
            [
                id,
                ["设计", "工程", "支持"][i % 3].into(),
                format!("批次 {:03}", i.div_ceil(100)),
            ],
        )
    })
}
fn checkpoint(tag: &str, ns: u128) {
    println!("{tag},{ns}");
    if std::env::var_os("RUI_SAMPLE").is_some() {
        let mut s = String::new();
        assert!(std::io::stdin().read_line(&mut s).unwrap() > 0);
    }
}
fn draw(cx: &mut HeadlessAppContext, w: AnyWindowHandle) -> Result<()> {
    cx.run_until_parked();
    cx.update_window(w, |_, win, cx| win.draw(cx).clear(cx))?;
    Ok(())
}
fn click(cx: &mut HeadlessAppContext, w: AnyWindowHandle, y: f32) -> Result<()> {
    let button = MouseButton::Left;
    let position = point(px(90.), px(y));
    cx.update_window(w, |_, win, cx| {
        win.dispatch_event(
            MouseDownEvent {
                position,
                button,
                modifiers: Default::default(),
                click_count: 1,
                first_mouse: false,
            }
            .to_platform_input(),
            cx,
        );
        win.dispatch_event(
            MouseUpEvent {
                position,
                button,
                modifiers: Default::default(),
                click_count: 1,
            }
            .to_platform_input(),
            cx,
        );
    })?;
    draw(cx, w)
}
fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let kind = args.next().expect("implementation name");
    let n: usize = args.next().expect("100 or 10000").parse()?;
    let dir = PathBuf::from(args.next().expect("output directory"));
    assert!(matches!(n, 100 | 10000));
    let js = script_mode(&kind);
    std::fs::create_dir_all(&dir)?;
    let mut cx = HeadlessAppContext::with_platform(
        gpui_platform::current_platform(true).text_system(),
        Arc::new(()),
        gpui_platform::current_headless_renderer,
    );
    cx.update(init);
    let bounds = size(px(640.), px(584.));
    checkpoint("base", 0);
    let start = Instant::now();
    let extended = std::env::var_os("RUI_RECORDS").is_some();
    let (rows, model) = dataset(n, &kind, extended);
    checkpoint("rows", start.elapsed().as_nanos());
    let start = Instant::now();
    let w = open(&mut cx, bounds, rows, js)?;
    cx.run_until_parked();
    let init = range_probe::take();
    if init.ranges == 0 {
        draw(&mut cx, w)?;
    }
    let initial = start.elapsed().as_nanos();
    let s = if init.ranges == 0 {
        range_probe::take()
    } else {
        init
    };
    eprintln!("initial {s:?}");
    assert_eq!((s.start, s.end), (0, 16));
    checkpoint("open", initial);
    let capture = |cx: &mut HeadlessAppContext, tag: &str| -> Result<()> {
        let image = cx.capture_screenshot(w)?;
        image.save(dir.join(format!("{tag}.png")))?;
        Ok(())
    };
    capture(&mut cx, "first")?;
    checkpoint("captured", 0);
    if extended {
        measure_actions(&mut cx, w, model.as_deref().unwrap(), capture, &dir)?;
        checkpoint("actions", 0);
    }
    let calls = || model.as_ref().map_or((0, 0), |m| m.calls());
    let positions = || model.as_ref().map_or(0, |m| m.positions());
    let start_positions = positions();
    let start_calls = calls();
    let mut requests = 0;
    let mut components = 0;
    let before = js_calls();
    assert_eq!(before, usize::from(js));
    let mut top = 0usize;
    let mut samples = String::with_capacity(160_000);
    let last = (n - 16) * 32;
    for (phase, step, frames) in [
        ("warmup", 16isize, 64usize),
        ("home", -400_000, 1),
        ("smooth", 16, 320),
        ("home", -400_000, 1),
        (
            "fast",
            512,
            if n == 10000 { last.div_ceil(512) } else { 618 },
        ),
        ("home", -400_000, 1),
        (
            "repeat",
            512,
            if n == 10000 { last.div_ceil(512) } else { 618 },
        ),
        ("home", -400_000, 1),
        ("metal", 512, 100),
        ("home", -400_000, 1),
        ("jump", 400_000, 1),
    ] {
        let mut delta = step;
        for i in 0..frames {
            if matches!(phase, "smooth" | "fast" | "repeat" | "metal") && (top == last || top == 0)
            {
                delta = if top == last { -step } else { step };
            }
            let next = top.saturating_add_signed(delta).min(last);
            assert_ne!(top, next);
            let event = ScrollEvent {
                position: point(px(120.), px(200.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(-delta as f32))),
                ..Default::default()
            };
            range_probe::take();
            let start = Instant::now();
            cx.update_window(w, |_, win, cx| {
                win.dispatch_event(event.to_platform_input(), cx);
            })?;
            // GPUI test mode draws dirty windows when effects are drained.
            // Calling draw() explicitly would double count a second traversal.
            cx.run_until_parked();
            if phase == "metal" {
                std::hint::black_box(cx.capture_screenshot(w)?);
            }
            let ns = start.elapsed().as_nanos();
            let s = range_probe::take();
            assert_eq!(
                (s.start, s.end),
                (next / 32, (next + 512).div_ceil(32)),
                "{phase} {i}: {s:?}"
            );
            assert_eq!(s.ranges, 1, "{phase} {i}: {s:?}");
            assert!(s.built < 32);
            requests += s.ranges + s.measurements;
            components += s.built;
            assert_eq!(js_calls(), before);
            use std::fmt::Write;
            writeln!(
                &mut samples,
                "{phase},{i},{ns},{},{},{},{}",
                s.start, s.end, s.built, s.measurements
            )?;
            top = next;
            if phase == "fast" && i == frames / 2 {
                capture(&mut cx, "middle")?;
            }
        }
        if phase == "fast" || phase == "jump" {
            assert_eq!(top, last);
        }
        if matches!(phase, "smooth" | "fast" | "repeat" | "metal") {
            checkpoint(phase, 0);
        }
    }
    let pos_calls = positions() - start_positions;
    let c = calls();
    let delta = (c.0 - start_calls.0, c.1 - start_calls.1);
    assert_eq!(
        delta,
        if kind == "full" {
            (requests, components)
        } else {
            (0, 0)
        }
    );
    eprintln!("scroll position calls {pos_calls}");
    eprintln!(
        "scroll JS ranges {}, JS row components {}",
        delta.0, delta.1
    );
    checkpoint("end", 0);
    capture(&mut cx, "last")?;
    click(&mut cx, w, 568.)?;
    assert_eq!(SELECTED.take(), format!("R-{n:05}"));
    assert_eq!(js_calls(), before + usize::from(js));
    capture(&mut cx, "selected")?;
    eprintln!(
        "scroll JS calls: {}, selected: R-{n:05}, select JS calls: {}",
        delta.0 + pos_calls,
        js_calls() - before
    );
    std::fs::write(dir.join("frames.csv"), samples)?;
    println!("ok,{n}");
    Ok(())
}
