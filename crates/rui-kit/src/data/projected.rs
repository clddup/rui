//! A uniform list over an immutable projection. The caller owns navigation,
//! semantics of each row and its display; the host knows only stable keys.
use crate::Theme;
use gpui_base::{A11yDisabledExt, actions::Confirm};
use rui::{
    Callback, Part,
    native::{
        LazyScope, Scope, View,
        gpui::{
            Context, FocusHandle, Role, ScrollStrategy, StyleRefinement, UniformListScrollHandle,
            Window, div, prelude::*,
        },
    },
};
use std::rc::Rc;

#[derive(Clone)]
pub struct Source {
    order: Rc<Vec<usize>>,
    immutable: bool,
    key: Rc<dyn Fn(usize) -> String>,
}
impl Source {
    /// Supply a fresh order whenever row data changes. Only visible keys
    /// (and the reveal target) are requested. Keys must be unique.
    pub fn new(order: Rc<Vec<usize>>, key: impl Fn(usize) -> String + 'static) -> Self {
        Self {
            order,
            key: Rc::new(key),
            immutable: false,
        }
    }
    /// Opt into replay when the order, row payload, context and captured
    /// values are an immutable snapshot. Supply a new Rc for any such change.
    /// Actions routed via Item always resolve against the latest props.
    pub fn immutable(order: Rc<Vec<usize>>, key: impl Fn(usize) -> String + 'static) -> Self {
        Self {
            immutable: true,
            ..Self::new(order, key)
        }
    }
}
#[derive(Clone)]
pub struct Item {
    pub index: usize,
    pub position: usize,
    pub focused: bool,
    pub active: bool,
    pub disabled: bool,
    pub select: Callback<String>,
    pub action: Callback<String>,
}
#[derive(Clone, Copy)]
pub enum Collection {
    List,
    ListBox,
    Tree,
}
pub struct Props {
    pub source: Source,
    pub label: String,
    pub row: Part<Item>,
    pub row_height: f32,
    pub role: Collection,
    pub cursor: Option<usize>,
    pub selected: Option<usize>,
    pub disabled: bool,
    pub keys: &'static [&'static str],
    pub on_key: Callback<String>,
    pub on_select: Callback<String>,
    pub on_action: Callback<String>,
}
struct Body {
    props: Props,
    scope: LazyScope,
    focus: FocusHandle,
    colors: Theme,
    scroll: UniformListScrollHandle,
}
#[cfg(test)]
thread_local! {pub(super) static BUILDS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};}
impl Render for Body {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        BUILDS.update(|n| n + 1);
        let p = &self.props;
        let focus = self.focus.clone();
        let source = p.source.clone();
        let scope = self.scope.clone();
        let row = p.row.clone();
        let cursor = p.cursor;
        let disabled = p.disabled;
        let select = super::route_change(cx.weak_entity(), |this| {
            (!this.props.disabled).then_some(&this.props.on_select)
        });
        let action = super::route_change(cx.weak_entity(), |this| {
            (!this.props.disabled).then_some(&this.props.on_action)
        });
        super::viewport::fixed_rows(
            "rows",
            source.order.len(),
            p.row_height,
            move |range, w, _| {
                let focused = focus.is_focused(w);
                let mut seen = std::collections::HashSet::with_capacity(range.len());
                range
                    .map(|position| {
                        let index = source.order[position];
                        let key = (source.key)(index);
                        let data = Item {
                            index,
                            position,
                            focused,
                            disabled,
                            active: cursor == Some(position),
                            select: select.clone(),
                            action: action.clone(),
                        };
                        let element = scope.element(&key, row.clone(), data);
                        if !seen.insert(key) {
                            return div()
                                .child("Projected: duplicate row key")
                                .into_any_element();
                        }
                        element
                    })
                    .collect()
            },
        )
        .size_full()
        .track_scroll(&self.scroll)
    }
}
pub fn render(scope: &mut Scope<'_>, mut p: Props) -> View {
    let focus = super::data_focus(scope, p.disabled);
    let target = p
        .cursor
        .filter(|&i| i < p.source.order.len())
        .map(|i| (i, (p.source.key)(p.source.order[i])));
    let (_, scroll) = scope.native_slot(
        0,
        |_, _| (UniformListScrollHandle::new(), None),
        |state| {
            if state.1 != target {
                if let Some((i, _)) = target {
                    state.0.scroll_to_item(i, ScrollStrategy::Nearest);
                }
                state.1 = target;
            }
            state.0.clone()
        },
    );
    let colors = Theme::current();
    let disabled = p.disabled;
    let keys = p.keys;
    let handler = p.on_key.clone();
    let label = std::mem::take(&mut p.label);
    let role = match p.role {
        Collection::List => Role::List,
        Collection::ListBox => Role::ListBox,
        Collection::Tree => Role::Tree,
    };
    p.row_height = if p.row_height.is_finite() {
        p.row_height.max(1.)
    } else {
        32.
    };
    let next = std::cell::Cell::new(Some(Body {
        props: p,
        scope: scope.lazy_scope(3),
        focus: focus.clone(),
        colors,
        scroll,
    }));
    // A nested retained owner must not replay its child's GPUI ranges.
    let view = scope.retained(
        1,
        StyleRefinement::default().size_full(),
        |_, _| next.take().unwrap(),
        |old| {
            let Some(next) = next.take() else { return true };
            let (a, b) = (&old.props, &next.props);
            let dirty = !a.source.immutable
                || !b.source.immutable
                || !Rc::ptr_eq(&a.source.order, &b.source.order)
                || a.disabled != b.disabled
                || a.cursor != b.cursor
                || a.selected != b.selected
                || old.colors != next.colors
                || a.row_height != b.row_height
                || !a.row.same_template(&b.row);
            *old = next;
            dirty
        },
    );
    div()
        .id(scope.click_id(0))
        .role(role)
        .aria_label(label)
        .size_full()
        .when(disabled, |n| super::inert(n, colors.disabled))
        .when(!disabled, |n| {
            let confirm = handler.clone();
            let confirm_focus = focus.clone();
            n.track_focus(&focus)
                .tab_index(0)
                .focus_visible(super::ring)
                .on_action(move |a: &Confirm, w, cx| {
                    if !confirm_focus.is_focused(w) || a.secondary || !keys.contains(&"enter") {
                        cx.propagate()
                    } else {
                        confirm.emit("enter".into(), cx)
                    }
                })
                .on_key_down(move |e, w, cx| {
                    if focus.is_focused(w)
                        && !e.keystroke.modifiers.modified()
                        && !e.prefer_character_input
                        && keys.contains(&e.keystroke.key.as_str())
                    {
                        cx.stop_propagation();
                        handler.emit(e.keystroke.key.clone(), cx);
                    }
                })
        })
        .child(view)
        .a11y_disabled(disabled)
        .into_any_element()
}
