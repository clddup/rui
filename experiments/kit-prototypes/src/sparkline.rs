//! A small non-negative time series with gaps for unavailable samples.
#[doc(hidden)]
pub use rui::native::builder_props as Props;
use rui::native::{
    Scope, View,
    gpui::{
        PathBuilder, canvas, div, linear_color_stop, linear_gradient, point, prelude::*, px, rgb,
        rgba,
    },
};
#[derive(rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub values: Vec<Option<f32>>,
    pub color: u32,
    #[builder(default)]
    pub ceiling: Option<f32>,
    #[builder(default)]
    pub fade: bool,
}
// The X axis covers the available samples. Missing values break the path.
pub fn render(_: &mut Scope<'_>, props: Props) -> View {
    let Props {
        mut values,
        color,
        ceiling,
        fade,
    } = props;
    for v in &mut values {
        *v = v.filter(|n| n.is_finite());
    }
    let ceiling = ceiling.filter(|n| n.is_finite() && *n > 0.);
    let bg = crate::Theme::current().surface;
    let plot = canvas(
        |_, _, _| (),
        move |bounds, (), win, _| {
            if values.len() < 2 {
                return;
            }
            let x = bounds.origin.x;
            let floor = bounds.origin.y + bounds.size.height - px(1.);
            let height = bounds.size.height - px(3.);
            let max = ceiling
                .unwrap_or_else(|| values.iter().flatten().copied().fold(1., f32::max) * 1.16);
            let step = bounds.size.width / ((values.len() - 1) as f32);
            let mut i = 0;
            while i < values.len() {
                if values[i].is_none() {
                    i += 1;
                    continue;
                }
                let mut line = PathBuilder::stroke(px(1.45));
                let mut area = PathBuilder::fill();
                let start = i;
                let mut last = point(x + step * i as f32, floor);
                area.move_to(last);
                while let Some(&Some(v)) = values.get(i) {
                    let p = point(
                        x + step * i as f32,
                        floor - height * (v / max).clamp(0., 1.),
                    );
                    if i == start {
                        line.move_to(p);
                        area.line_to(p);
                    } else {
                        let dx = step / 3.;
                        let at = |n: usize| values[n].map(|v| (n as f32, (v / max).clamp(0., 1.)));
                        let a = at(i - 1).unwrap();
                        let b = at(i).unwrap();
                        let left = if i > start + 1 {
                            crate::time_chart::slope(at(i - 2).unwrap(), a, b)
                        } else {
                            b.1 - a.1
                        };
                        let right = if i + 1 < values.len() {
                            at(i + 1).map_or(b.1 - a.1, |c| crate::time_chart::slope(a, b, c))
                        } else {
                            b.1 - a.1
                        };
                        for path in [&mut area, &mut line] {
                            path.cubic_bezier_to(
                                p,
                                point(last.x + dx, last.y - height * (left / 3.)),
                                point(p.x - dx, p.y + height * (right / 3.)),
                            );
                        }
                    }
                    last = p;
                    i += 1;
                }
                if i - start < 2 {
                    continue;
                }
                area.line_to(point(last.x, floor));
                area.close();
                if let Ok(p) = area.build() {
                    win.paint_path(
                        p,
                        linear_gradient(
                            180.,
                            linear_color_stop(rgba((color << 8) | 0x38), 0.),
                            linear_color_stop(rgba(color << 8), 1.),
                        ),
                    );
                }
                if let Ok(p) = line.build() {
                    win.paint_path(p, rgb(color));
                }
            }
        },
    );
    div()
        .size_full()
        .relative()
        .child(plot.absolute().size_full())
        .when(fade, |n| {
            n.child(div().absolute().size_full().bg(linear_gradient(
                90.,
                linear_color_stop(rgb(bg), 0.42),
                linear_color_stop(rgba(bg << 8), 0.93),
            )))
        })
        .into_any_element()
}
