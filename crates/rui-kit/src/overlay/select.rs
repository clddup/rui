//! Controlled single selection. Only the open list's cursor is local state.
use crate::{Choice, Theme, theme};
use gpui_base::{
    A11yDisabledExt, Popup, Select,
    actions::{SelectDown, SelectUp},
};
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{
            App, Entity, FocusHandle, MouseButton, Role, ScrollHandle, Window, div, prelude::*, px,
            rgb,
        },
    },
};
use std::rc::Rc;

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub items: Vec<Choice>,
    pub value: String,
    pub on_change: Callback<String>,
    #[builder(default)]
    pub disabled: bool,
}

struct State {
    trigger: FocusHandle,
    list: FocusHandle,
    active: Option<String>,
    scroll: ScrollHandle,
}

#[derive(Clone)]
struct Menu {
    state: Entity<State>,
    props: Rc<Props>,
}

impl Menu {
    fn initial(&self, scroll: &ScrollHandle) -> Option<String> {
        let mut enabled = self
            .props
            .items
            .iter()
            .enumerate()
            .filter(|(_, choice)| !choice.disabled);
        let (index, choice) = enabled
            .clone()
            .find(|(_, choice)| choice.id == self.props.value)
            .or_else(|| enabled.next())?;
        scroll.scroll_to_item(index);
        Some(choice.id.clone())
    }

    fn set_open(&self, open: bool, window: &mut Window, cx: &mut App) {
        self.state.update(cx, |state, cx| {
            state.active = if open {
                self.initial(&state.scroll)
            } else {
                None
            };
            if open {
                state.list.focus(window, cx);
            } else if state.list.is_focused(window) {
                state.trigger.focus(window, cx);
            }
            cx.notify();
        });
    }

    fn navigate(&self, forward: bool, cx: &mut App) {
        let items = &self.props.items;
        self.state.update(cx, |state, cx| {
            let Some(index) = items
                .iter()
                .position(|c| Some(&c.id) == state.active.as_ref())
            else {
                return;
            };
            let len = items.len();
            for step in 1..=len {
                let next = (index + if forward { step } else { len - step }) % len;
                if !items[next].disabled {
                    state.active = Some(items[next].id.clone());
                    state.scroll.scroll_to_item(next);
                    cx.notify();
                    break;
                }
            }
        });
    }

    fn commit(&self, id: &str, window: &mut Window, cx: &mut App) {
        if self.state.read(cx).active.is_none() {
            return;
        }
        self.set_open(false, window, cx);
        if id != self.props.value {
            self.props.on_change.emit(id.to_owned(), cx);
        }
    }

    fn options(&self, cx: &App) -> View {
        let colors = Theme::current();
        let state = self.state.read(cx);
        let dismiss = self.clone();
        div()
            .id("options")
            .role(Role::ListBox)
            .aria_label(self.props.label.clone())
            .track_focus(&state.list)
            .flex()
            .flex_col()
            .min_w(px(180.))
            .max_h(px(240.))
            .p(px(4.))
            .bg(rgb(colors.surface))
            .text_color(rgb(colors.ink))
            .border_1()
            .border_color(rgb(colors.outline))
            .rounded(px(colors.radius_lg))
            .shadow_md()
            .overflow_y_scroll()
            .track_scroll(&state.scroll)
            .on_mouse_down_out(move |_, window, cx| dismiss.set_open(false, window, cx))
            .children(self.props.items.iter().enumerate().map(|(index, choice)| {
                let active = state.active.as_ref() == Some(&choice.id);
                let selected = choice.id == self.props.value;
                let id = choice.id.clone();
                let menu = self.clone();
                theme::control(div().id(id.clone()))
                    .role(Role::ListBoxOption)
                    .aria_label(choice.label.clone())
                    .aria_position_in_set(index + 1)
                    .aria_size_of_set(self.props.items.len())
                    .aria_selected(selected)
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .gap(px(12.))
                    .when(active, |node| {
                        node.aria_active_descendant().bg(rgb(colors.subtle))
                    })
                    .when(choice.disabled, |node| {
                        node.text_color(rgb(colors.disabled)).cursor_not_allowed()
                    })
                    .when(!choice.disabled, |node| {
                        node.cursor_pointer()
                            .hover(|style| style.bg(rgb(colors.subtle_hover)))
                            .on_click(move |_, window, cx| {
                                cx.stop_propagation();
                                menu.commit(&id, window, cx);
                            })
                    })
                    .child(choice.label.clone())
                    .when(selected, |node| node.child("✓"))
                    .a11y_disabled(choice.disabled)
            }))
            .into_any_element()
    }
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    if let Err(message) = crate::choice::validate(&props.label, &props.items) {
        eprintln!("{message}");
        return div().child(message).into_any_element();
    }
    let id = scope.click_id(0);
    let state = scope.native_state(0, |_, cx| State {
        trigger: cx.focus_handle(),
        list: cx.focus_handle(),
        active: None,
        scroll: ScrollHandle::new(),
    });
    let menu = Menu {
        state: state.clone(),
        props: Rc::new(props),
    };
    let props = &menu.props;
    let colors = Theme::current();
    scope.with_context(|window, cx| {
        let disabled = props.disabled || props.items.iter().all(|item| item.disabled);
        state.update(cx, |state, cx| {
            if disabled {
                state.active = None;
                if state.list.is_focused(window) || state.trigger.is_focused(window) {
                    if let Some(host) = gpui_base::active_focus_trap(window, cx) {
                        host.focus(window, cx);
                    } else {
                        window.blur(cx);
                    }
                }
            } else if let Some(active) = &state.active {
                if !state.list.is_focused(window) {
                    state.active = None;
                } else if !props.items.iter().any(|c| !c.disabled && &c.id == active) {
                    state.active = menu.initial(&state.scroll);
                }
            }
        });
        let state = state.read(cx);
        let open = state.active.is_some();
        let selected = props
            .items
            .iter()
            .find(|c| c.id == props.value)
            .map(|c| c.label.clone());
        let toggle = menu.clone();
        let trigger = theme::control(div())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(10.))
            .min_w(px(128.))
            .when(disabled, crate::forms::inert)
            .when(!disabled, |node| {
                crate::forms::field(node)
                    .cursor_pointer()
                    .when(open || state.trigger.is_focused(window), |node| {
                        node.border_color(rgb(colors.ring_color))
                    })
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                if !disabled {
                    toggle.set_open(!open, window, cx);
                }
            })
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(selected.clone().unwrap_or_else(|| props.label.clone())),
            )
            .child("⌄");
        let popup = Popup::new("popup", trigger)
            .offset(px(4.))
            .when(open, |popup| popup.content(menu.options(cx)));
        let change = menu.clone();
        let confirm = menu.clone();
        let select = Select::new(id)
            .accessibility_label(props.label.clone())
            .when_some(selected, |node, label| node.accessibility_value(label))
            .open(open)
            .disabled(disabled)
            .focus_handle(&state.trigger)
            .content_focus_handle(&state.list)
            .on_open_change(move |open, window, cx| change.set_open(open, window, cx))
            .on_confirm(move |window, cx| {
                let Some(id) = confirm.state.read(cx).active.clone() else {
                    return;
                };
                // The base root focuses its content *after* Confirm returns.
                let menu = confirm.clone();
                window.defer(cx, move |window, cx| menu.commit(&id, window, cx));
            })
            .child(popup);
        let up = menu.clone();
        let down = menu.clone();
        div()
            .flex_shrink_0()
            .on_action(move |_: &SelectUp, _, cx| {
                if open {
                    up.navigate(false, cx)
                }
            })
            .on_action(move |_: &SelectDown, _, cx| {
                if open {
                    down.navigate(true, cx)
                }
            })
            .child(select)
            .into_any_element()
    })
}
