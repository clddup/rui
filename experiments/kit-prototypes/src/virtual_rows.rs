//! Equal-height virtual rows rendered by ordinary Rui components.
//! Row identity is the caller's stable key. Off-screen rows may unmount.
use crate::Theme;
use rui::native::{
    Root, Scope, View,
    gpui::{
        self, App, ScrollStrategy, SharedString, UniformListScrollHandle, Window, div, prelude::*,
        uniform_list,
    },
    root_factory,
};
use std::{cell::RefCell, rc::Rc};

type Mount = dyn Fn(usize, Theme, &mut Window, &mut App) -> View;
type Component<P> = fn(&mut Scope<'_>, P) -> View;

pub struct Source {
    count: usize,
    mount: Box<Mount>,
}

impl Source {
    /// Build only rows requested by the viewport (including measurement).
    /// Supply a unique, stable key and owned props. The factory must be pure.
    pub fn new<P: Clone + 'static>(
        count: usize,
        component: Component<P>,
        item: impl Fn(usize) -> (String, P) + 'static,
    ) -> Self {
        Self {
            count,
            mount: Box::new(move |index, theme, window, cx| {
                let (key, props) = item(index);
                let id = SharedString::from(key);
                // The list defers layout beyond the parent's Scope. Keep an independent
                // Rui root per mounted key, refreshing props without retaining Scope.
                let host = window.use_keyed_state(id.clone(), cx, |_, cx| {
                    let input = Rc::new(RefCell::new((component, theme, props.clone())));
                    let latest = input.clone();
                    let (render, factory) =
                        root_factory(render_row::<P>, move || latest.borrow().clone());
                    let view = cx.new(|_| Root::with_props(render, factory));
                    (input, view)
                });
                let (input, view) = host.read(cx);
                *input.borrow_mut() = (component, theme, props);
                div().id(id).w_full().child(view.clone()).into_any_element()
            }),
        }
    }
}

fn render_row<P>(
    scope: &mut Scope<'_>,
    (component, theme, props): (Component<P>, Theme, P),
) -> View {
    rui::provide_eq(theme, || scope.child(0, component, props))
}

#[doc(hidden)]
pub use rui::native::builder_props as Props;
#[derive(rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub source: Source,
    #[builder(default)]
    pub reset_key: String,
    #[builder(default)]
    pub label: String,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let state = scope.native_state(0, |_, _| {
        (UniformListScrollHandle::default(), props.reset_key.clone())
    });
    let scroll = scope.with_context(|_, cx| {
        state.update(cx, |state, _| {
            if state.1 != props.reset_key {
                state.0.scroll_to_item(0, ScrollStrategy::Top);
                state.1 = props.reset_key;
            }
            state.0.clone()
        })
    });
    let theme = Theme::current();
    let source = props.source;
    let body = uniform_list(scope.click_id(1), source.count, move |range, window, cx| {
        range
            .map(|index| (source.mount)(index, theme, window, cx))
            .collect()
    })
    .track_scroll(&scroll)
    .size_full();
    div()
        .id(scope.click_id(2))
        .role(gpui::Role::List)
        .aria_label(props.label)
        .size_full()
        .child(body)
        .into_any_element()
}
