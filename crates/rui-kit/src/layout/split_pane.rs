//! Two panes with a persistent preferred first extent, in logical pixels.
use super::resize;
use rui::{
    Children,
    native::{
        Scope, View,
        gpui::{Along, Axis, Bounds, Pixels, div, prelude::*, px},
    },
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub first: Children,
    pub children: Children,
    #[builder(default)]
    pub vertical: bool,
    #[builder(default = 240.)]
    pub initial: f32,
    #[builder(default = 80.)]
    pub min_first: f32,
    #[builder(default = 80.)]
    pub min_second: f32,
}
struct State {
    bounds: Bounds<Pixels>,
    preferred: f32,
}
fn dimension(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.clamp(8., 65536.)
    } else {
        fallback
    }
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let axis = if props.vertical {
        Axis::Vertical
    } else {
        Axis::Horizontal
    };
    let first = dimension(props.min_first, 80.);
    let second = dimension(props.min_second, 80.);
    let state = scope.native_state(0, |_, _| State {
        bounds: Bounds::default(),
        preferred: dimension(props.initial, 240.),
    });
    let size = scope.with_context(|_, cx| {
        let state = state.read(cx);
        let total = f32::from(state.bounds.size.along(axis));
        if total == 0. {
            state.preferred.max(first)
        } else if total - second < first {
            total * first / (first + second)
        } else {
            state.preferred.clamp(first, total - second)
        }
    });
    let measure = resize::measure(state.clone(), move |state, bounds| {
        let changed = state.bounds.size.along(axis) != bounds.size.along(axis);
        state.bounds = bounds;
        changed
    });
    let divider = resize::handle(
        state.entity_id(),
        0,
        axis,
        props.label,
        size,
        move |change, cx| {
            state.update(cx, |state, cx| {
                let max = f32::from(state.bounds.size.along(axis)) - second;
                if max > first {
                    let preferred = change
                        .resolve(
                            state.bounds.origin.along(axis),
                            state.preferred.clamp(first, max),
                        )
                        .clamp(first, max);
                    if preferred != state.preferred {
                        state.preferred = preferred;
                        cx.notify();
                    }
                }
            });
        },
    );
    let pane = || div().min_w_0().min_h_0().overflow_hidden();
    let left = pane()
        .relative()
        .flex_shrink_0()
        .when(props.vertical, |pane| pane.h(px(size)).w_full())
        .when(!props.vertical, |pane| pane.w(px(size)).h_full())
        .children(props.first)
        .child(divider);
    div()
        .id(scope.click_id(0))
        .relative()
        .size_full()
        .min_w_0()
        .min_h_0()
        .flex()
        .overflow_hidden()
        .when(props.vertical, |root| root.flex_col())
        .child(left)
        .child(pane().flex_1().children(props.children))
        .child(measure)
        .into_any_element()
}
