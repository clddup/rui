//! Time-scaled, non-negative data with optional second trace and point inspection.
use crate::Theme;
use rui::native::{
    Scope, View,
    gpui::{prelude::*, *},
};
use std::{
    cell::Cell,
    rc::{Rc, Weak},
    sync::Arc,
    time::{Duration, Instant},
};

pub type Samples = Arc<[(f64, Option<f64>)]>;
#[derive(Clone, Debug)]
pub struct Line {
    pub name: String,
    pub points: Samples,
    pub format: fn(f64) -> String,
}
pub struct Props {
    pub lines: Vec<Line>,
    pub color: u32,
    pub ceiling: f64,
    pub end_ms: f64,
    pub span_ms: f64,
    pub interval_ms: f64,
    pub paused: bool,
}
struct Plot {
    props: Rc<Props>,
    theme: Theme,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    changed: Instant,
    next: Rc<Cell<Option<Instant>>>,
    stopped: Option<f64>,
    hovering: bool,
}
// Keep one pending wakeup per surface, even during mouse movement. Waiting for
// the next physical pixel avoids rebuilding a window for subpixel translations.
fn schedule(window: &Window, id: EntityId, wake: Weak<Cell<Option<Instant>>>) {
    window.on_next_frame(move |window, cx| {
        let Some(cell) = wake.upgrade() else { return };
        let Some(due) = cell.get() else { return };
        if !window.is_visible() {
            cell.set(None);
        } else if Instant::now() >= due {
            cell.set(None);
            cx.notify(id);
        } else {
            schedule(window, id, wake);
        }
    });
}

fn display_end(stamp: f64, cadence: f64, elapsed: f64) -> f64 {
    // Scroll through already observed samples, never into an empty future.
    stamp + (elapsed - 2. * cadence - 250.).min(0.)
}
pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let props = Rc::new(props);
    let theme = Theme::current();
    let plot = scope.native_state(0, |_, _| Plot {
        props: props.clone(),
        theme,
        bounds: Default::default(),
        changed: Instant::now(),
        next: Default::default(),
        stopped: None,
        hovering: false,
    });
    scope.with_context(|_, cx| {
        plot.update(cx, |s, _| {
            if props.paused && s.stopped.is_none() {
                s.stopped = Some(if s.props.paused {
                    props.end_ms
                } else {
                    display_end(
                        s.props.end_ms,
                        s.props.interval_ms.max(1.),
                        s.changed.elapsed().as_secs_f64() * 1000.,
                    )
                });
            } else if !props.paused {
                s.stopped = None;
            }
            if s.props.end_ms != props.end_ms {
                s.changed = Instant::now();
            }
            s.props = props;
            s.theme = theme;
        })
    });
    plot.into_any_element()
}

// Weighted harmonic mean of adjacent secants. A local extremum has zero slope.
pub(super) fn slope(a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> f32 {
    let l = b.0 - a.0;
    let r = c.0 - b.0;
    if l <= 0. || r <= 0. {
        return 0.;
    }
    let m = (b.1 - a.1) / l;
    let n = (c.1 - b.1) / r;
    if m * n <= 0. {
        0.
    } else {
        3. * (l + r) / ((l + 2. * r) / m + (2. * l + r) / n)
    }
}
fn draw_run(points: &[(f32, f32)], floor: f32, color: u32, dashed: bool, win: &mut Window) {
    if points.len() < 2 {
        return;
    }
    let mut path = PathBuilder::stroke(px(if dashed { 1.3 } else { 1.45 }));
    if dashed {
        path = path.dash_array(&[px(4.), px(3.)]);
    }
    let mut area = PathBuilder::fill();
    let p = |x, y| point(px(x), px(y));
    let start = p(points[0].0, points[0].1);
    path.move_to(start);
    area.move_to(p(points[0].0, floor));
    area.line_to(start);
    for (i, pair) in points.windows(2).enumerate() {
        let (a, b) = (pair[0], pair[1]);
        let dx = b.0 - a.0;
        if dx <= 0. {
            continue;
        }
        let m = (b.1 - a.1) / dx;
        let left = if i > 0 { slope(points[i - 1], a, b) } else { m };
        let right = points.get(i + 2).map_or(m, |&c| slope(a, b, c));
        let d = dx / 3.;
        let end = p(b.0, b.1);
        let c1 = p(a.0 + d, a.1 + left * d);
        let c2 = p(b.0 - d, b.1 - right * d);
        path.cubic_bezier_to(end, c1, c2);
        if !dashed {
            area.cubic_bezier_to(end, c1, c2);
        }
    }
    if !dashed {
        area.line_to(p(points.last().unwrap().0, floor));
        area.close();
        if let Ok(path) = area.build() {
            win.paint_path(
                path,
                linear_gradient(
                    180.,
                    linear_color_stop(rgba((color << 8) | 0x40), 0.),
                    linear_color_stop(rgba(color << 8), 1.),
                ),
            );
        }
    }
    if let Ok(path) = path.build() {
        win.paint_path(path, rgb(color));
    }
}
fn nearest(samples: &[(f64, Option<f64>)], time: f64, limit: f64) -> Option<(f64, f64)> {
    let i = samples.partition_point(|(t, _)| *t < time);
    let (t, v) = samples[i.saturating_sub(1)..(i + 1).min(samples.len())]
        .iter()
        .copied()
        .min_by(|a, b| (a.0 - time).abs().total_cmp(&(b.0 - time).abs()))?;
    Some((t, v.filter(|n| n.is_finite() && (t - time).abs() <= limit)?))
}
impl Render for Plot {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let props = self.props.clone();
        let theme = self.theme;
        let color = props.color;
        let span = props.span_ms.max(1.);
        let cadence = props.interval_ms.max(1.);
        let elapsed = self.changed.elapsed().as_secs_f64() * 1000.;
        let end = self
            .stopped
            .unwrap_or_else(|| display_end(props.end_ms, cadence, elapsed));
        let moving =
            !props.paused && end < props.end_ms && props.lines.iter().any(|l| l.points.len() > 1);
        let next = self.next.clone();
        let bounds = self.bounds.clone();
        let width = f32::from(bounds.get().size.width);
        let height = f32::from(bounds.get().size.height);
        let x = |t: f64| width * (1. - ((end - t) / span) as f32);
        let y = |v: f64| {
            (height - 2.) - (height - 4.) * (v / props.ceiling.max(0.001)).clamp(0., 1.) as f32
        };
        let mouse = w.mouse_position();
        let hover = self.hovering && bounds.get().contains(&mouse) && width > 1.;
        let time =
            end - span + span * (f32::from(mouse.x - bounds.get().origin.x) / width.max(1.)) as f64;
        let marker = hover
            .then(|| {
                props
                    .lines
                    .iter()
                    .filter_map(|l| nearest(&l.points, time, cadence * 1.15))
                    .min_by(|a, b| (a.0 - time).abs().total_cmp(&(b.0 - time).abs()))
            })
            .flatten();
        let mut root = div()
            .id("plot")
            .relative()
            .size_full()
            .overflow_hidden()
            .on_hover(cx.listener(|s, hover, _, cx| {
                s.hovering = *hover;
                cx.notify();
            }))
            .on_mouse_move(cx.listener(|s, _, _, cx| {
                if s.hovering {
                    cx.notify();
                }
            }))
            .child(
                canvas(|_, _, _| (), {
                    let props = props.clone();
                    move |b, (), win, _| {
                        bounds.set(b);
                        if moving && b.intersects(&win.content_mask().bounds) && win.is_visible() {
                            if next.get().is_none() {
                                let pixels =
                                    (f32::from(b.size.width) * win.scale_factor()).max(1.) as f64;
                                let delay =
                                    Duration::from_secs_f64((span / pixels / 1000.).min(1.));
                                next.set(Some(Instant::now() + delay));
                                schedule(win, win.current_view(), Rc::downgrade(&next));
                            }
                        } else {
                            next.set(None);
                        }
                        let left = f32::from(b.left());
                        let bottom = f32::from(b.bottom()) - 2.;
                        let width = f32::from(b.size.width);
                        let height = f32::from(b.size.height) - 4.;
                        for (index, line) in props.lines.iter().enumerate() {
                            let mut run = Vec::with_capacity(line.points.len());
                            let mut prev = None;
                            for &(t, v) in line.points.iter() {
                                let value = v.filter(|n| n.is_finite());
                                if value.is_none()
                                    || prev.is_some_and(|p| t - p > cadence * 2.5 || t <= p)
                                {
                                    draw_run(&run, bottom, color, index != 0, win);
                                    run.clear();
                                }
                                if let Some(value) = value {
                                    let x = left + width * (1. - ((end - t) / span) as f32);
                                    let y = bottom
                                        - height
                                            * (value / props.ceiling.max(0.001)).clamp(0., 1.)
                                                as f32;
                                    run.push((x, y));
                                }
                                prev = Some(t);
                            }
                            draw_run(&run, bottom, color, index != 0, win);
                        }
                    }
                })
                .absolute()
                .size_full(),
            );
        if let Some((stamp, _)) = marker {
            let at = x(stamp).clamp(0., width);
            root = root.child(
                div()
                    .absolute()
                    .left(px(at))
                    .top_0()
                    .w(px(1.))
                    .h_full()
                    .bg(rgba((theme.ink << 8) | 0x50)),
            );
            let tip_w = width.min(128.);
            let origin = if at + tip_w + 10. <= width {
                at + 10.
            } else {
                (at - tip_w - 10.).max(0.)
            };
            let seconds = ((end - stamp) / 1000.).max(0.);
            let mut tip = div()
                .absolute()
                .top(px(6.))
                .left(px(origin))
                .w(px(tip_w))
                .bg(rgb(theme.surface))
                .border_1()
                .border_color(rgb(theme.outline))
                .rounded(px(6.))
                .px(px(9.))
                .py(px(5.))
                .text_size(px(12.))
                .line_height(px(17.))
                .text_color(rgb(theme.ink))
                .child(div().text_color(rgb(theme.muted)).child(if seconds < 10. {
                    format!("{seconds:.1} 秒前")
                } else {
                    format!("{seconds:.0} 秒前")
                }));
            for (i, l) in props.lines.iter().enumerate() {
                let value = nearest(&l.points, stamp, cadence * 0.6);
                let mut text = String::from("—");
                if let Some((t, v)) = value {
                    text = (l.format)(v);
                    root = root.child(
                        div()
                            .absolute()
                            .top(px(y(v) - 4.))
                            .left(px(x(t) - 4.))
                            .size(px(8.))
                            .rounded_full()
                            .bg(rgb(color))
                            .border_2()
                            .border_color(rgb(theme.surface)),
                    );
                }
                tip = tip.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(5.))
                        .child(div().text_color(rgb(color)).child(if i == 0 {
                            "━"
                        } else {
                            "┄"
                        }))
                        .child(l.name.clone())
                        .child(div().flex_1())
                        .child(text),
                );
            }
            root = root.child(tip);
        }
        root
    }
}
#[cfg(test)]
mod tests {
    use super::{display_end, nearest, slope};
    #[test]
    fn scroll_clock_stops_at_latest_sample() {
        let a = display_end(10000., 1000., 1000.);
        assert_eq!(a, display_end(11000., 1000., 0.));
        assert_eq!(display_end(11000., 1000., 30000.), 11000.);
    }
    #[test]
    fn monotone_with_uneven_steps() {
        assert_eq!(slope((0., 0.), (1., 1.), (3., 0.)), 0.);
        assert_eq!(slope((0., 0.), (1., 1.), (3., 3.)), 1.);
    }
    #[test]
    fn missing_time_is_not_invented() {
        let s = [(10., Some(4.)), (15., None), (20., Some(8.))];
        assert_eq!(nearest(&s, 15., 4.), None);
        assert_eq!(nearest(&s, 19., 3.), Some((20., 8.)));
        assert_eq!(nearest(&s, 0., 3.), None);
    }
}
