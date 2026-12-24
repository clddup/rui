//! Visible-window matched workload. Arguments: plain, select, retain, both, native.
//! Use a fresh process per run. Input is scripted; never report this as click latency.
#[path = "support/metrics.rs"]
mod metrics;
use gpui::{AnyView, Bounds, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size};
use rui::{
    __private::take_boundary_paints,
    Store,
    native::{Root, Scope, View},
};
use std::{cell::Cell, rc::Rc, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Plain,
    Select,
    Retain,
    Both,
    Native,
}
type Data = (usize, bool, usize);
#[derive(Default)]
struct Stats {
    builds: Cell<usize>,
    children: Cell<usize>,
    selections: Cell<usize>,
    number: Cell<usize>,
    dark: Cell<bool>,
}
#[derive(Clone)]
struct Input {
    mode: Mode,
    source: Store<Data>,
    stats: Rc<Stats>,
}

fn line(dark: bool, stats: &Stats) -> View {
    stats.dark.set(dark);
    stats.children.update(|n| n + 1);
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(if dark { 0x243044 } else { 0xf3f5f8 }))
        .text_color(rgb(if dark { 0xffffff } else { 0x122334 }))
        .children((0..12).map(|i| div().h(px(21.)).child(format!("Status   {i:02}   Ready"))))
        .into_any_element()
}
fn layout<T: Styled>(el: T) -> T {
    el.w_full().h(px(260.)).flex_shrink_0()
}
fn screen(n: usize, stats: &Stats, child: View) -> View {
    stats.number.set(n);
    stats.builds.update(|n| n + 1);
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(0xffffff))
        .child(div().h(px(32.)).child(format!("Sequence: {n}")))
        .child(child)
        .into_any_element()
}
thread_local! {static COUNTS: Rc<Stats> = Rc::default();}

fn render(scope: &mut Scope, input: Input) -> View {
    let stats = input.stats.clone();
    let (n, dark) = if matches!(input.mode, Mode::Select | Mode::Both) {
        input.source.select(move |&(n, dark, _)| {
            stats.selections.update(|n| n + 1);
            (n, dark)
        })
    } else {
        let (n, dark, _) = input.source.select(move |v| {
            stats.selections.update(|n| n + 1);
            *v
        });
        (n, dark)
    };
    let child = rui::provide_eq(dark, || {
        let lines = |_: &mut Scope, ()| COUNTS.with(|s| line(*rui::context::<bool>().unwrap(), s));
        if matches!(input.mode, Mode::Retain | Mode::Both) {
            scope.retained_component(260., lines, ())
        } else {
            layout(div()).child(lines(scope, ())).into_any_element()
        }
    });
    screen(n, &input.stats, child)
}

struct Lines(bool, Rc<Stats>);
impl Render for Lines {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        layout(div()).child(line(self.0, &self.1))
    }
}
struct Native(Rc<Cell<Data>>, Rc<Stats>, gpui::Entity<Lines>);
impl Render for Native {
    fn render(&mut self, _: &mut gpui::Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        let (n, dark, _) = self.0.get();
        let child = if self.2.read(cx).0 != dark {
            self.2.update(cx, |v, _| v.0 = dark);
            self.2.clone().into_any_element()
        } else {
            self.2
                .clone()
                .cached(layout(gpui::StyleRefinement::default()))
                .into_any_element()
        };
        screen(n, &self.1, child)
    }
}
struct Host(AnyView);
impl Render for Host {
    fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        self.0.clone()
    }
}

fn main() {
    let mode = match std::env::args().nth(1).as_deref() {
        Some("plain") => Mode::Plain,
        Some("select") => Mode::Select,
        Some("retain") => Mode::Retain,
        Some("both") => Mode::Both,
        Some("native") => Mode::Native,
        _ => panic!("plain|select|retain|both|native"),
    };
    let pass = Rc::new(Cell::new(false));
    let success = pass.clone();
    gpui_platform::application().run(move |cx| run(cx, mode, success));
    assert!(pass.get());
}

fn run(cx: &mut gpui::App, mode: Mode, success: Rc<Cell<bool>>) {
    rui::native::init(cx);
    let stats = COUNTS.with(Clone::clone);
    let native = Rc::new(Cell::new((0, false, 0)));
    let data = native.clone();
    let source = Store::default();
    let input = Input {
        mode,
        source: source.clone(),
        stats: stats.clone(),
    };
    let mut bounds = Bounds::centered(None, size(px(300.), px(340.)), cx);
    if let Some(display) = cx.primary_display() {
        bounds.origin = display.visible_bounds().origin;
    }
    let hidden = Rc::new(Cell::new(false));
    let flag = hidden.clone();
    let pending = cx.open_window(
        WindowOptions {
            show: true,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        },
        move |w, cx| {
            w.set_window_title(&format!("Rui · {mode:?}"));
            w.observe_window_visibility(move |v, _, _| {
                if !v.is_visible() {
                    flag.set(true)
                }
            })
            .detach();
            cx.new(|cx| {
                Host(if mode == Mode::Native {
                    let child = cx.new(|_| Lines(false, input.stats.clone()));
                    cx.new(|_| Native(data, input.stats, child)).into()
                } else {
                    cx.new(|_| Root::with_props(render, input)).into()
                })
            })
        },
    );
    cx.spawn(async move |cx| {
        let w = pending.await.unwrap();
        cx.update(|cx| cx.activate(true));
        let executor = cx.background_executor().clone();
        let wait = |ms| executor.timer(Duration::from_millis(ms));
        let valid = |cx: &mut gpui::AsyncApp| {
            w.update(cx, |_, w, _| w.is_visible() && !w.is_a11y_active())
                .unwrap_or(false)
        };
        let sample =
            |cx: &mut gpui::AsyncApp| w.update(cx, |_, w, _| w.frame_duration_snapshot()).unwrap();
        w.update(cx, |_, w, _| w.activate_window()).unwrap();
        wait(650).await;
        for _ in 0..30 {
            if valid(cx) {
                break;
            }
            wait(100).await;
        }
        if !valid(cx) {
            println!("passed=false reason=window-not-visible-or-a11y-active");
            cx.update(|cx| cx.quit());
            return;
        }
        let startup = sample(cx);
        hidden.set(false);
        let mut tick = 0;
        for (phase, steps) in [("warm", 20), ("events", 120), ("visible", 90)] {
            let start = sample(cx);
            stats.builds.set(0);
            stats.children.set(0);
            stats.selections.set(0);
            take_boundary_paints();
            let mut active = Vec::new();
            for i in 1..=steps {
                if phase != "events" || i % 4 != 0 {
                    tick += 1;
                }
                let dark = (tick / 25) % 2 != 0;
                let value = (tick, dark, i);
                if mode == Mode::Native {
                    let old = native.replace(value);
                    if (old.0, old.1) != (tick, dark) {
                        w.update(cx, |host, _, cx| gpui::App::notify(cx, host.0.entity_id()))
                            .unwrap();
                    }
                } else {
                    source.set(value);
                }
                wait(12).await;
                for _ in 0..80 {
                    if stats.number.get() == tick && stats.dark.get() == dark {
                        break;
                    }
                    wait(4).await;
                }
                if (stats.number.get(), stats.dark.get()) != (tick, dark)
                    || hidden.get()
                    || !valid(cx)
                {
                    println!(
                        "passed=false expected={tick},{dark} actual={},{} hidden={}",
                        stats.number.get(),
                        stats.dark.get(),
                        hidden.get()
                    );
                    cx.update(|cx| cx.quit());
                    return;
                }
                if i % 8 == 0
                    && let Some(mb) = metrics::footprint()
                {
                    active.push(mb);
                }
            }
            wait(60).await;
            let mut end = sample(cx);
            let draw = &mut end.draw_duration_histogram;
            draw.subtract(&start.draw_duration_histogram).unwrap();
            let dirty = &mut end.dirty_to_present_histogram;
            dirty.subtract(&start.dirty_to_present_histogram).unwrap();
            active.sort_by(f64::total_cmp);
            let paints = take_boundary_paints();
            println!(
                "mode={mode:?} phase={phase} events={steps} builds={} children={} selections={} \
                    replay={} miss={} bypass={} draws={} p50_us={} p95_us={} \
                    dirty_p95_us={} active_mb={:?} hidden={}",
                stats.builds.get(),
                stats.children.get(),
                stats.selections.get(),
                paints[0],
                paints[1],
                paints[2],
                draw.len(),
                draw.value_at_quantile(0.5) / 1000,
                draw.value_at_quantile(0.95) / 1000,
                dirty.value_at_quantile(0.95) / 1000,
                active.get(active.len() / 2),
                hidden.get()
            );
            if phase == "visible" && draw.len() < 90 {
                println!("passed=false reason=insufficient-draws");
                cx.update(|cx| cx.quit());
                return;
            }
        }
        wait(2300).await;
        w.update(cx, |_, w, _| metrics::report(0, w)).unwrap();
        println!(
            "startup_draws={} idle_mb={:?} passed={}",
            startup.draw_duration_histogram.len(),
            metrics::footprint(),
            !hidden.get()
        );
        success.set(!hidden.get() && valid(cx));
        cx.update(|cx| cx.quit());
    })
    .detach();
}
