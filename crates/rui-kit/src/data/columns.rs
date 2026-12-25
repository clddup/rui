//! Column preferences divide only the space left after the per-column minima.
use super::grid::resize;
use rui::native::{
    Scope, View,
    gpui::{Axis, Bounds, Div, Entity, Pixels, div, prelude::*, px, relative},
};
use std::rc::Rc;

const MIN: f32 = 64.;

#[derive(Default)]
struct State {
    labels: Vec<String>,
    shares: Vec<f32>,
    bounds: Bounds<Pixels>,
    widths: Option<Rc<[f32]>>,
}

impl State {
    fn measure(&mut self, bounds: Bounds<Pixels>) -> bool {
        let changed = self.bounds.size.width != bounds.size.width;
        self.bounds = bounds;
        if changed {
            self.widths = None;
        }
        changed
    }

    fn widths(&mut self, labels: &[String]) -> Rc<[f32]> {
        if self.labels != labels {
            self.labels = labels.to_vec();
            self.shares = vec![1. / labels.len() as f32; labels.len()];
            self.widths = None;
        }
        self.widths
            .get_or_insert_with(|| {
                let total = f32::from(self.bounds.size.width);
                let count = labels.len() as f32;
                let free = total - MIN * count;
                if free <= 0. {
                    vec![1. / count; labels.len()].into()
                } else {
                    self.shares
                        .iter()
                        .map(|share| (MIN + share * free) / total)
                        .collect()
                }
            })
            .clone()
    }
}

pub(super) struct Columns {
    state: Entity<State>,
    pub widths: Rc<[f32]>,
    total: f32,
}

impl Columns {
    pub fn new(scope: &mut Scope<'_>, labels: &[String]) -> Self {
        let (state, (widths, total)) = scope.native_slot(
            1,
            |_, _| State::default(),
            |s| (s.widths(labels), f32::from(s.bounds.size.width)),
        );
        Self {
            state,
            widths,
            total,
        }
    }

    pub fn measure(&self) -> View {
        resize::measure(self.state.clone(), State::measure)
    }

    // A layout border imposes a minimum width. Keep the overlaid rule
    // before measurement and in compressed columns, which can be subpixel.
    pub fn fits_minima(&self) -> bool {
        self.total >= MIN * self.widths.len() as f32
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
        on_resize: Option<rui::Callback<super::grid::ColumnResize>>,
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
                    s.widths = None;
                    if let Some(cb) = &on_resize {
                        cb.emit(
                            super::grid::ColumnResize {
                                column: i,
                                width: MIN + next * free,
                                following_width: MIN + (pair - next) * free,
                            },
                            cx,
                        );
                    }
                    cx.notify();
                });
            },
        );
        node.child(handle).into_any_element()
    }
}

#[test]
fn widths_reuse_one_allocation_across_moves_but_not_resize_or_relabel() {
    let mut state = State::default();
    let labels = ["a".into(), "b".into()];
    let mut bounds = Bounds::default();
    bounds.size.width = px(400.);
    assert!(state.measure(bounds));
    let first = state.widths(&labels);
    bounds.origin.x = px(53.);
    bounds.size.height = px(99.);
    assert!(!state.measure(bounds));
    assert_eq!(state.bounds, bounds);
    assert!(Rc::ptr_eq(&first, &state.widths(&labels)));
    let weak = Rc::downgrade(&first);
    drop(first);
    bounds.size.width = px(45.);
    assert!(state.measure(bounds));
    assert!(weak.upgrade().is_none());
    let narrow = state.widths(&labels);
    assert_eq!(&*narrow, &[0.5, 0.5]);
    assert!(!Rc::ptr_eq(
        &narrow,
        &state.widths(&["b".into(), "a".into()])
    ));
}
