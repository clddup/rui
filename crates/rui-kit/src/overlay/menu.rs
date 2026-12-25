//! Command menus share navigation, but not their triggers or anchor geometry.
use crate::{Choice, Theme, choice, theme};
use gpui_base::{
    A11yDisabledExt, DeferredPopover, GlobalState, Popup, Positioner,
    actions::{Cancel, Confirm},
};
use rui::{
    Callback, Children,
    native::{
        Scope, View,
        gpui::{
            Anchor, App, Bounds, Entity, FocusHandle, Modifiers, MouseButton, Pixels, Point, Role,
            ScrollHandle, WeakFocusHandle, Window, canvas, deferred, div, prelude::*, px, rgb,
        },
    },
};
use std::rc::Rc;

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub items: Vec<Choice>,
    pub children: Children,
    pub on_select: Callback<String>,
    #[builder(default)]
    pub disabled: bool,
}

pub mod dropdown {
    pub use super::Props;
    pub fn render(scope: &mut super::Scope<'_>, props: Props) -> super::View {
        super::render(scope, props, false)
    }
}
pub mod context {
    pub use super::Props;
    pub fn render(scope: &mut super::Scope<'_>, props: Props) -> super::View {
        super::render(scope, props, true)
    }
}

struct Open {
    active: String,
    index: usize,
    position: Point<Pixels>,
    previous: Option<WeakFocusHandle>,
    _registration: DeferredPopover,
}
struct State {
    trigger: FocusHandle,
    list: FocusHandle,
    bounds: Bounds<Pixels>,
    scroll: ScrollHandle,
    open: Option<Open>,
}
impl State {
    fn close(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let Some(open) = self.open.take() else {
            return false;
        };
        if self.list.is_focused(window) {
            open.previous
                .and_then(|h| h.upgrade())
                .unwrap_or_else(|| self.trigger.clone())
                .focus(window, cx);
        }
        true
    }
    fn reconcile(&mut self, items: &[Choice], disabled: bool, window: &mut Window, cx: &mut App) {
        let Some(open) = &mut self.open else { return };
        if disabled || !self.list.is_focused(window) {
            self.close(window, cx);
            return;
        }
        let mut enabled = items.iter().enumerate().filter(|(_, item)| !item.disabled);
        if let Some((index, item)) = enabled
            .clone()
            .find(|(_, item)| item.id == open.active)
            .or_else(|| enabled.next())
            && (index != open.index || item.id != open.active)
        {
            open.active.clone_from(&item.id);
            open.index = index;
            self.scroll.scroll_to_item(index);
        }
    }
}

#[derive(Clone)]
struct Menu {
    state: Entity<State>,
    items: Rc<[Choice]>,
    select: Callback<String>,
}
impl Menu {
    fn show(&self, position: Option<Point<Pixels>>, window: &mut Window, cx: &mut App) {
        let Some(index) = self.items.iter().position(|item| !item.disabled) else {
            return;
        };
        self.state.update(cx, |state, cx| {
            state.open = Some(Open {
                index,
                active: self.items[index].id.clone(),
                position: position.unwrap_or_else(|| state.bounds.bottom_left()),
                previous: window
                    .focused(cx)
                    .filter(|focus| {
                        state.trigger.contains_focused(window, cx) && *focus != state.list
                    })
                    .map(|focus| focus.downgrade()),
                _registration: GlobalState::register_deferred_popover(cx),
            });
            state.scroll.scroll_to_item(index);
            state.list.focus(window, cx);
            cx.notify();
        });
    }
    fn dismiss(&self, window: &mut Window, cx: &mut App) -> bool {
        self.state.update(cx, |state, cx| {
            if !state.close(window, cx) {
                return false;
            }
            cx.notify();
            true
        })
    }
    fn commit(&self, id: String, window: &mut Window, cx: &mut App) {
        if self.dismiss(window, cx) {
            self.select.emit(id, cx);
        }
    }
    fn activate(&self, index: usize, scroll: bool, cx: &mut App) {
        self.state.update(cx, |state, cx| {
            if let Some(open) = &mut state.open
                && open.index != index
            {
                open.index = index;
                open.active.clone_from(&self.items[index].id);
                if scroll {
                    state.scroll.scroll_to_item(index);
                }
                cx.notify();
            }
        });
    }
    fn key(&self, key: &str, window: &mut Window, cx: &mut App) {
        let Some(open) = self.state.read(cx).open.as_ref() else {
            return;
        };
        match key {
            "escape" => {
                self.dismiss(window, cx);
            }
            "enter" | "space" => self.commit(open.active.clone(), window, cx),
            "up" | "down" | "home" | "end" => {
                let len = self.items.len();
                let start = match key {
                    "home" => len - 1,
                    "end" => 0,
                    _ => open.index,
                };
                let forward = matches!(key, "down" | "home");
                if let Some(next) = choice::next_enabled(&self.items, start, forward) {
                    self.activate(next, true, cx);
                }
            }
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }
    fn list(&self, label: String, context: bool, bounds: Bounds<Pixels>, cx: &App) -> View {
        let state = self.state.read(cx);
        let colors = Theme::current();
        let keyboard = self.clone();
        let confirm = self.clone();
        let cancel = self.clone();
        let outside = self.clone();
        super::surface(colors)
            .id("menu")
            .role(Role::Menu)
            .aria_label(label)
            .track_focus(&state.list)
            .track_scroll(&state.scroll)
            .overflow_y_scroll()
            .w((bounds.size.width - px(16.)).clamp(px(1.), px(200.)))
            .max_h((bounds.size.height - px(16.)).clamp(px(1.), px(320.)))
            .p(px(4.))
            .on_key_down(move |event, w, cx| {
                if !event.keystroke.modifiers.modified() && !event.prefer_character_input {
                    keyboard.key(&event.keystroke.key, w, cx);
                }
            })
            .on_action(move |_: &Confirm, w, cx| confirm.key("enter", w, cx))
            .on_action(move |_: &Cancel, w, cx| {
                cancel.dismiss(w, cx);
                cx.stop_propagation();
            })
            .on_mouse_down_out(move |event, w, cx| {
                // Let a second click on the dropdown button toggle it once.
                if context
                    || event.button != MouseButton::Left
                    || !outside.state.read(cx).bounds.contains(&event.position)
                {
                    outside.dismiss(w, cx);
                }
            })
            .children(self.items.iter().enumerate().map(|(index, item)| {
                let menu = self.clone();
                let hover = self.clone();
                let id = item.id.clone();
                theme::control(div().id(id.clone()))
                    .role(Role::MenuItem)
                    .aria_label(item.label.clone())
                    .flex()
                    .items_center()
                    .px(px(8.))
                    .h(px(28.))
                    .when(
                        state.open.as_ref().is_some_and(|open| open.index == index),
                        |node| node.bg(rgb(colors.subtle)).aria_active_descendant(),
                    )
                    .when(item.disabled, |node| {
                        crate::choice::inert(node, colors.disabled)
                    })
                    .when(!item.disabled, |node| {
                        node.cursor_pointer()
                            .on_mouse_move(move |_, _, cx| hover.activate(index, false, cx))
                            .on_click(move |_, w, cx| {
                                cx.stop_propagation();
                                menu.commit(id.clone(), w, cx);
                            })
                    })
                    .child(div().min_w_0().truncate().child(item.label.clone()))
                    .a11y_disabled(item.disabled)
            }))
            .into_any_element()
    }
}

fn render(scope: &mut Scope<'_>, props: Props, context: bool) -> View {
    if let Err(message) = choice::validate(&props.label, &props.items) {
        eprintln!("{message}");
        return div().child(message).into_any_element();
    }
    let disabled = props.disabled || props.items.iter().all(|item| item.disabled);
    let state = scope.native_state(0, |_, cx| State {
        trigger: cx.focus_handle(),
        list: cx.focus_handle(),
        bounds: Bounds::default(),
        scroll: ScrollHandle::new(),
        open: None,
    });
    let menu = Menu {
        state: state.clone(),
        items: props.items.into(),
        select: props.on_select,
    };
    let id = scope.click_id(0);
    let (bounds, focus, position, list) = scope.with_context(|w, cx| {
        state.update(cx, |s, cx| s.reconcile(&menu.items, disabled, w, cx));
        let state = state.read(cx);
        let bounds = Bounds::new(Default::default(), w.viewport_size());
        let list = state
            .open
            .as_ref()
            .map(|_| menu.list(props.label.clone(), context, bounds, cx));
        (
            bounds,
            state.trigger.clone(),
            state.open.as_ref().map(|open| open.position),
            list,
        )
    });
    let measure = canvas(
        move |bounds, _, cx| state.update(cx, |state, _| state.bounds = bounds),
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .size_full();
    let keys = menu.clone();
    if context {
        // A disabled focus owner must stay in the dispatch tree until focus
        // leaves it, or an enclosing Dialog will no longer receive Escape.
        let focused = scope.with_context(|window, _| focus.is_focused(window));
        let open = list.is_some();
        return div()
            .id(id)
            .relative()
            .children(props.children)
            .child(measure)
            .when(!disabled || focused, |node| {
                node.track_focus(&focus.tab_stop(!disabled))
            })
            .when(!disabled, |node| {
                node.focus_visible(theme::ring)
                    .role(Role::Group)
                    .aria_label(props.label)
                    .aria_expanded(list.is_some())
                    .on_mouse_down(MouseButton::Right, move |event, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                        menu.show(Some(event.position), w, cx);
                    })
                    .on_key_down(move |event, w, cx| {
                        let key = &event.keystroke;
                        if (key.key == "f10" && key.modifiers == Modifiers::shift())
                            || (key.key == "menu" && !key.modifiers.modified())
                        {
                            w.prevent_default();
                            cx.stop_propagation();
                            if !open {
                                keys.show(None, w, cx);
                            }
                        }
                    })
            })
            .when_some(list.zip(position), |node, (list, position)| {
                node.child(
                    deferred(
                        Positioner::corner(Anchor::TopLeft, position)
                            .margin(px(8.))
                            .boundary(bounds)
                            .occlude()
                            .child(list),
                    )
                    .with_priority(gpui_base::layer_priority(gpui_base::POPUP_PRIORITY)),
                )
            })
            .into_any_element();
    }
    let open = list.is_some();
    let confirm = menu.clone();
    let trigger = super::trigger(scope, props.label, props.children, disabled)
        .track_focus(&focus)
        .aria_expanded(open)
        .selected(open)
        .child(crate::Glyph::DOWN.control(disabled))
        .child(measure)
        .when(!disabled, |node| {
            node.on_action(move |_: &Confirm, w, cx| {
                cx.stop_propagation();
                confirm.show(None, w, cx);
            })
            .capture_any_mouse_down(move |event, w, _| {
                // Keep the list focused until the click toggles it. Otherwise
                // a redraw between down and up closes it and the click reopens it.
                if open && event.button == MouseButton::Left {
                    w.prevent_default();
                }
            })
            .on_key_down(move |event, w, cx| {
                if event.keystroke.key == "down" && !event.keystroke.modifiers.modified() {
                    w.prevent_default();
                    cx.stop_propagation();
                    keys.show(None, w, cx);
                }
            })
            .on_click(move |_, w, cx| {
                cx.stop_propagation();
                if open {
                    menu.dismiss(w, cx);
                } else {
                    menu.show(None, w, cx);
                }
            })
        });
    Popup::new(id, trigger)
        .boundary(bounds)
        .offset(px(4.))
        .when_some(list, |popup, list| popup.content(list))
        .into_any_element()
}
