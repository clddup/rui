//! Column preferences divide only the space left after the per-column minima.
use crate::layout::resize;
use rui::native::{
    Scope, View,
    gpui::{Axis, Bounds, Div, Entity, Pixels, div, prelude::*, px, relative},
};
use std::rc::Rc;

const MIN: f32 = 64.;

struct State {
    labels: Vec<String>,
    shares: Vec<f32>,
    bounds: Bounds<Pixels>,
}

pub(super) struct Columns {
    state: Entity<State>,
    pub widths: Rc<[f32]>,
    total: f32,
}

impl Columns {
    pub fn new(scope: &mut Scope<'_>, labels: &[String]) -> Self {
        let state = scope.native_state(1, |_, _| State {
            labels: Vec::new(),
            shares: Vec::new(),
            bounds: Bounds::default(),
        });
        let (widths, total) = scope.with_context(|_, cx| {
            state.update(cx, |s, _| {
                if s.labels != labels {
                    s.labels = labels.to_vec();
                    s.shares = vec![1. / labels.len() as f32; labels.len()];
                }
                let total = f32::from(s.bounds.size.width);
                let count = labels.len() as f32;
                let widths = if total <= MIN * count {
                    vec![1. / count; labels.len()]
                } else {
                    let free = total - MIN * count;
                    s.shares
                        .iter()
                        .map(|share| (MIN + share * free) / total)
                        .collect()
                };
                (widths.into(), total)
            })
        });
        Self {
            state,
            widths,
            total,
        }
    }

    pub fn measure(&self) -> View {
        resize::measure(self.state.clone(), |s, bounds| {
            let changed = s.bounds.size.width != bounds.size.width;
            s.bounds = bounds;
            changed
        })
    }

    // Keep padding inside a clipped cell; even a column narrower than the
    // text inset must occupy the same width in the header and the body.
    pub fn cell(width: f32, content: impl IntoElement) -> Div {
        div()
            .relative()
            .h_full()
            .w(relative(width))
            .flex_none()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .child(content)
    }

    pub fn head(
        &self,
        i: usize,
        label: String,
        head: impl IntoElement,
        start: f32,
        disabled: bool,
    ) -> View {
        let width = self.widths[i];
        let node = Self::cell(width, head);
        if disabled || i + 1 == self.widths.len() {
            return node.into_any_element();
        }
        let state = self.state.clone();
        let current = self.total * width;
        let handle = resize::handle(
            state.entity_id(),
            i,
            Axis::Horizontal,
            label,
            current,
            move |change, cx| {
                state.update(cx, |s, cx| {
                    let total = f32::from(s.bounds.size.width);
                    let free = total - MIN * s.shares.len() as f32;
                    if free <= 0. {
                        return;
                    }
                    let origin = s.bounds.origin.x + px(start * total);
                    let pair = s.shares[i] + s.shares[i + 1];
                    let next = ((change.resolve(origin, MIN + s.shares[i] * free) - MIN) / free)
                        .clamp(0., pair);
                    if s.shares[i] == next {
                        return;
                    }
                    s.shares[i] = next;
                    s.shares[i + 1] = pair - next;
                    cx.notify();
                });
            },
        );
        node.child(handle).into_any_element()
    }
}
