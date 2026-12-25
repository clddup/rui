//! Editable single selection. Focus stays on the native input while the menu
//! is open; the query, highlighted option and accepted ID are separate.
use super::editor::{self, Editor};
use crate::{Choice, Theme, choice, theme};
use gpui_base::{
    A11yDisabledExt, Combobox, DeferredPopover, GlobalState, Popup,
    actions::{SelectDown, SelectUp},
    input::{Escape, InputState, MoveDown, MoveUp},
};
use rui::{
    Callback,
    native::{
        Scope, View, callback,
        gpui::{
            App, Bounds, Entity, EntityId, Focusable, MouseButton, Pixels, Role, ScrollHandle,
            Subscription, canvas, div, prelude::*, px, rgb,
        },
    },
};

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
    /// Keep the selected label focusable and selectable without offering choices.
    #[builder(default)]
    pub readonly: bool,
    #[builder(default = "搜索…".into())]
    pub placeholder: String,
    #[builder(default = "没有匹配项".into())]
    pub empty: String,
}

struct Search {
    query: String,
    active: Option<String>,
    scroll: ScrollHandle,
    _registration: DeferredPopover,
}

struct State {
    props: Props,
    search: Option<Search>,
    trigger: Bounds<Pixels>,
    focus: Option<(EntityId, Subscription)>,
    select_text: bool,
}

impl State {
    fn open(&mut self, cx: &mut Context<Self>) {
        if self.props.disabled || self.props.readonly || self.search.is_some() {
            return;
        }
        self.search = Some(Search {
            query: String::new(),
            active: Some(self.props.value.clone()),
            scroll: ScrollHandle::new(),
            _registration: GlobalState::register_deferred_popover(cx),
        });
        self.select_text = false;
        self.highlight(None);
        cx.notify();
    }
    fn close(&mut self, cx: &mut Context<Self>) {
        if self.search.take().is_some() {
            self.select_text = true;
            cx.notify();
        }
    }
    fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(search) = &self.search else {
            self.open(cx);
            return;
        };
        if let Some(id) = search.active.clone() {
            self.commit(id, cx);
        }
    }
    fn commit(&mut self, id: String, cx: &mut Context<Self>) {
        if self.search.is_none()
            || self.props.disabled
            || self.props.readonly
            || !self.props.items.iter().any(|c| c.id == id && !c.disabled)
        {
            return;
        }
        self.close(cx);
        if id != self.props.value {
            self.props.on_change.emit(id, cx);
        }
    }
    fn matches(&self) -> Vec<&Choice> {
        let Some(search) = &self.search else {
            return Vec::new();
        };
        let needle = search.query.trim().to_lowercase();
        self.props
            .items
            .iter()
            .filter(|c| needle.is_empty() || c.label.to_lowercase().contains(&needle))
            .collect()
    }
    fn highlight(&mut self, direction: Option<bool>) {
        let items = self.matches();
        let Some(search) = &self.search else { return };
        let active = items
            .iter()
            .position(|c| !c.disabled && Some(&c.id) == search.active.as_ref());
        let index = match (active, direction) {
            (Some(i), Some(forward)) => (1..=items.len())
                .map(|n| (i + if forward { n } else { items.len() - n }) % items.len())
                .find(|&i| !items[i].disabled),
            (Some(i), None) => Some(i),
            _ => items.iter().position(|c| !c.disabled),
        };
        let id = index.map(|i| items[i].id.clone());
        let search = self.search.as_mut().unwrap();
        search.active = id;
        if let Some(index) = index {
            search.scroll.scroll_to_item(index);
        }
    }
    fn navigate(&mut self, forward: bool, cx: &mut Context<Self>) {
        if self.search.is_none() {
            self.open(cx);
        } else {
            self.highlight(Some(forward));
            cx.notify();
        }
    }
}

fn list(
    state: &Entity<State>,
    input: &Entity<InputState>,
    cx: &App,
    bounds: Bounds<Pixels>,
) -> View {
    let s = state.read(cx);
    let search = s.search.as_ref().unwrap();
    let colors = Theme::current();
    let items = s.matches();
    let dismiss = state.clone();
    let width = f32::from(s.trigger.size.width)
        .max(180.)
        .min((f32::from(bounds.size.width) - 16.).max(1.));
    div()
        .id("results")
        .role(Role::ListBox)
        .aria_label(s.props.label.clone())
        .w(px(width))
        .max_h(px((f32::from(bounds.size.height) - 16.).clamp(1., 240.)))
        .p(px(4.))
        .bg(rgb(colors.surface))
        .text_color(rgb(colors.ink))
        .border_1()
        .border_color(rgb(colors.outline))
        .rounded(px(colors.radius_lg))
        .shadow_md()
        .overflow_y_scroll()
        .track_scroll(&search.scroll)
        .capture_any_mouse_down(|_, w, _| w.prevent_default())
        .on_mouse_down_out(move |event, _, cx| {
            if !dismiss.read(cx).trigger.contains(&event.position) {
                dismiss.update(cx, State::close);
            }
        })
        .when(items.is_empty(), |node| {
            node.child(
                div()
                    .id("empty")
                    .role(Role::Label)
                    .aria_label(s.props.empty.clone())
                    .text_color(rgb(colors.muted))
                    .p(px(8.))
                    .child(s.props.empty.clone()),
            )
        })
        .children(items.iter().enumerate().map(|(index, item)| {
            let selected = item.id == s.props.value;
            let id = item.id.clone();
            let owner = state.clone();
            let editor = input.clone();
            theme::control(div().id(id.clone()))
                .flex()
                .items_center()
                .justify_between()
                .px(px(8.))
                .gap(px(6.))
                .role(Role::ListBoxOption)
                .aria_label(item.label.clone())
                .aria_selected(selected)
                .aria_position_in_set(index + 1)
                .aria_size_of_set(items.len())
                .when(Some(&item.id) == search.active.as_ref(), |node| {
                    node.aria_active_descendant().bg(rgb(colors.subtle))
                })
                .when(item.disabled, |node| choice::inert(node, colors.disabled))
                .when(!item.disabled, |node| {
                    node.cursor_pointer()
                        .hover(|s| s.bg(rgb(colors.subtle_hover)))
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            if !editor.read(cx).is_composing() {
                                owner.update(cx, |s, cx| s.commit(id.clone(), cx));
                            }
                        })
                })
                .child(div().min_w_0().truncate().child(item.label.clone()))
                .when(selected, |node| {
                    node.child(crate::Glyph::CHECK.inherited(14.))
                })
                .a11y_disabled(item.disabled)
        }))
        .into_any_element()
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    if let Err(message) = choice::validate(&props.label, &props.items) {
        return div().child(message).into_any_element();
    }
    let id = scope.click_id(0);
    let disabled = props.disabled;
    let readonly = props.readonly;
    let label = props.label.clone();
    let placeholder = props.placeholder.clone();
    let state = scope.native_state(0, |_, _| State {
        props: props.clone(),
        search: None,
        trigger: Default::default(),
        focus: None,
        select_text: false,
    });
    let value = scope.with_context(|_, cx| {
        state.update(cx, |s, _| {
            if disabled || readonly {
                // Drop the deferred popover and the editable focus listener.
                // Repainting a read-only field must not replace the user's selection.
                s.search = None;
                s.focus = None;
                s.select_text = false;
            } else if s.props.readonly || s.props.disabled || s.props.value != props.value {
                s.search = None;
                s.select_text = true;
            }
            let changed = s.props.items != props.items;
            s.props = props;
            if s.search.is_some() && changed {
                s.highlight(None);
            }
            if let Some(search) = &s.search {
                search.query.clone()
            } else {
                s.props
                    .items
                    .iter()
                    .find(|c| c.id == s.props.value)
                    .map(|c| c.label.clone())
                    .unwrap_or_default()
            }
        })
    });
    let edit = state.downgrade();
    let submit = state.downgrade();
    let blur = state.downgrade();
    let (view, input) = Editor {
        label: label.clone(),
        value,
        placeholder: Some(placeholder),
        disabled,
        readonly,
        edit: callback(move |query, cx| {
            let _ = edit.update(cx, |s, cx| {
                s.open(cx);
                if let Some(search) = &mut s.search {
                    search.query = query;
                    search.active = None;
                    s.highlight(None);
                    cx.notify();
                }
            });
        }),
        submit: callback(move |(), cx| {
            let _ = submit.update(cx, State::confirm);
        }),
        blur: callback(move |(), cx| {
            let _ = blur.update(cx, State::close);
        }),
    }
    .mount(scope);
    let disclosure = div()
        .px(px(8.))
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .child(crate::Glyph::DOWN.control(disabled));
    let Some(input) = input else {
        return Combobox::new(id)
            .disabled(true)
            .accessibility_label(label)
            .child(
                editor::frame(true, false)
                    .child(div().min_w_0().flex_1().child(view))
                    .child(choice::inert(disclosure, Theme::current().disabled)),
            )
            .into_any_element();
    };
    scope.with_context(|w, cx| {
        let focus = input.focus_handle(cx);
        let focused = focus.is_focused(w);
        if readonly {
            // A text field, not an expandable AX control. The editor still
            // owns focus, selection and copy; do not intercept its keys.
            return editor::frame(false, focused).child(view).into_any_element();
        }
        state.update(cx, |s, cx| {
            if s.focus.as_ref().map(|x| x.0) != Some(input.entity_id()) {
                let editor = input.downgrade();
                s.focus = Some((
                    input.entity_id(),
                    cx.on_focus(&focus, w, move |s, w, cx| {
                        if s.search.is_none() {
                            let _ = editor.update(cx, |e, cx| e.select_all(w, cx));
                        }
                    }),
                ));
            }
            if s.select_text && focused && !input.read(cx).is_composing() {
                input.update(cx, |e, cx| e.select_all(w, cx));
            }
            s.select_text = false;
        });
        let open = state.read(cx).search.is_some();
        let bounds = Bounds::new(Default::default(), w.viewport_size());
        let measure = state.clone();
        let click = state.clone();
        let field = input.clone();
        let arrow = state.clone();
        let owner = input.clone();
        let trigger = editor::frame(false, focused)
            .relative()
            .id("search")
            .child(div().min_w_0().flex_1().child(view))
            .child(
                disclosure
                    .cursor_pointer()
                    .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                        w.prevent_default();
                        cx.stop_propagation();
                        if !owner.read(cx).is_composing() {
                            owner.focus_handle(cx).focus(w, cx);
                            arrow.update(cx, |s, cx| if open { s.close(cx) } else { s.open(cx) });
                        }
                    }),
            )
            // Input queues PressEnter and then propagates Enter. Do not also
            // activate the combobox binding for that same physical key.
            .on_action(|_: &gpui_base::input::Enter, _, cx| cx.stop_propagation())
            .child(
                canvas(
                    move |b, _, cx| measure.update(cx, |s, _| s.trigger = b),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0()
                .size_full(),
            )
            .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                if !field.read(cx).is_composing() {
                    field.focus_handle(cx).focus(w, cx);
                    click.update(cx, State::open);
                }
            });
        let popup = Popup::new("options", trigger)
            .w_full()
            .boundary(bounds)
            .offset(px(4.))
            .when(open, |p| p.content(list(&state, &input, cx, bounds)));
        let navigate = |forward| {
            let state = state.clone();
            let input = input.clone();
            move |cx: &mut App| {
                if !input.read(cx).is_composing() {
                    cx.stop_propagation();
                    state.update(cx, |s, cx| s.navigate(forward, cx));
                }
            }
        };
        let up = navigate(false);
        let down = navigate(true);
        let previous = navigate(false);
        let next = navigate(true);
        let cancel = state.clone();
        let toggle = state.clone();
        let field = input.clone();
        let combo = Combobox::new(id)
            .w_full()
            .open(open)
            .accessibility_label(label)
            .content_focus_handle(&focus)
            .on_open_change(move |open, _, cx| {
                if !field.read(cx).is_composing() {
                    toggle.update(cx, |s, cx| if open { s.open(cx) } else { s.close(cx) });
                }
            })
            .child(popup);
        div()
            .w_full()
            .capture_action(move |_: &MoveUp, _, cx| up(cx))
            .capture_action(move |_: &MoveDown, _, cx| down(cx))
            .capture_action(move |_: &SelectUp, _, cx| previous(cx))
            .capture_action(move |_: &SelectDown, _, cx| next(cx))
            .on_action(move |_: &Escape, _, cx| {
                if cancel.read(cx).search.is_some() {
                    cancel.update(cx, State::close);
                } else {
                    cx.propagate();
                }
            })
            .child(combo)
            .into_any_element()
    })
}
