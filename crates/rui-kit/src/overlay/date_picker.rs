//! A controlled single date. Browsing only moves the calendar's local cursor.
use crate::{Date, Theme, forms, theme};
use gpui_base::{
    A11yDisabledExt, CalendarEvent, CalendarState, DatePicker, DeferredPopover, GlobalState,
    Matcher, Popup, actions::Confirm,
};
use jiff::Span;
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{
            App, Bounds, Context, Entity, FocusHandle, KeyDownEvent, MouseButton, Role,
            ScrollHandle, Window, div, prelude::*, px, rgb,
        },
    },
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub value: Date,
    pub on_change: Callback<Date>,
    #[builder(default, setter(into))]
    pub min: Option<Date>,
    #[builder(default, setter(into))]
    pub max: Option<Date>,
    #[builder(default)]
    pub disabled: bool,
}

impl Props {
    fn disabled(&self) -> bool {
        self.disabled || self.min.zip(self.max).is_some_and(|(min, max)| min > max)
    }

    fn bounded(&self, day: Date) -> Date {
        day.clamp(self.min.unwrap_or(Date::MIN), self.max.unwrap_or(Date::MAX))
    }

    fn page(&self, day: Date, months: i32) -> Option<Date> {
        let target = self.bounded(day.checked_add(Span::new().months(months)).ok()?);
        (target.first_of_month() != day.first_of_month()).then_some(target)
    }
}

struct State {
    props: Props,
    trigger: FocusHandle,
    calendar: Entity<CalendarState>,
    scroll: ScrollHandle,
    open: Option<DeferredPopover>,
}

impl State {
    fn new(props: Props, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let calendar = cx.new(|cx| CalendarState::new(window, cx));
        cx.subscribe_in(&calendar, window, |state, _, event, window, cx| {
            let CalendarEvent::Selected(date) = event;
            if state.open.is_some()
                && let Some(day) = date.start()
            {
                state.set_open(false, window, cx);
                if day != state.props.value {
                    state.props.on_change.emit(day, cx);
                }
            }
        })
        .detach();
        Self {
            props,
            trigger: cx.focus_handle(),
            calendar,
            scroll: ScrollHandle::new(),
            open: None,
        }
    }

    // Base's internal keyboard cursor isn't exposed to item renderers. Use its
    // single date as the visible cursor, and only activate_date to commit.
    fn reset(&self, window: &mut Window, cx: &mut App) {
        let props = &self.props;
        self.calendar.update(cx, |calendar, cx| {
            calendar.set_disabled_matcher(Matcher::interval(props.min, props.max), window, cx);
        });
        self.move_cursor(props.bounded(props.value), cx);
    }

    fn move_cursor(&self, day: Date, cx: &mut App) {
        self.calendar
            .update(cx, |calendar, _| calendar.apply_date(day.into()));
        let offset = day.first_of_month().weekday().to_sunday_zero_offset();
        self.scroll
            .scroll_to_item(((offset + day.day() - 1) / 7) as usize);
    }

    fn cursor(&self, cx: &App) -> Date {
        self.calendar
            .read(cx)
            .date()
            .start()
            .unwrap_or(self.props.value)
    }

    fn reconcile(&mut self, props: Props, window: &mut Window, cx: &mut App) {
        let reset = (props.value, props.min, props.max)
            != (self.props.value, self.props.min, self.props.max);
        self.props = props;
        let focused = self.calendar.read(cx).focus_handle.is_focused(window);
        if self.props.disabled() {
            self.open = None;
            if focused || self.trigger.is_focused(window) {
                if let Some(host) = gpui_base::active_focus_trap(window, cx) {
                    host.focus(window, cx);
                } else {
                    window.blur(cx);
                }
            }
        } else if !focused {
            self.open = None;
        } else if reset && self.open.is_some() {
            self.reset(window, cx);
        }
    }

    fn set_open(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        if open == self.open.is_some() || self.props.disabled() {
            return;
        }
        let focus = self.calendar.read(cx).focus_handle.clone();
        if open {
            self.reset(window, cx);
            self.open = Some(GlobalState::register_deferred_popover(cx));
            focus.focus(window, cx);
        } else {
            self.open = None;
            if focus.is_focused(window) {
                self.trigger.focus(window, cx);
            }
        }
        cx.notify();
    }

    fn navigate(&self, day: Date, cx: &mut Context<Self>) {
        if self.open.is_some() {
            self.move_cursor(day, cx);
            cx.notify();
        }
    }

    fn activate(&self, day: Date, cx: &mut Context<Self>) {
        if self.open.is_some() {
            self.calendar
                .update(cx, |calendar, cx| calendar.activate_date(day, cx));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let mods = key.modifiers;
        if self.props.disabled()
            || window.default_prevented()
            || key.is_ime_in_progress()
            || mods.alt
            || mods.control
            || mods.platform
        {
            return;
        }
        let key = key.key.as_str();
        if self.open.is_none() {
            if !matches!(key, "enter" | "space" | "down") {
                return;
            }
            self.set_open(true, window, cx);
        } else {
            let day = self.cursor(cx);
            let weekday = i32::from(day.weekday().to_sunday_zero_offset());
            let days = |n: i32| Some(self.props.bounded(day.saturating_add(Span::new().days(n))));
            let target = match key {
                "left" => days(-1),
                "right" => days(1),
                "up" => days(-7),
                "down" => days(7),
                "home" => days(-weekday),
                "end" => days(6 - weekday),
                "pageup" => self.props.page(day, if mods.shift { -12 } else { -1 }),
                "pagedown" => self.props.page(day, if mods.shift { 12 } else { 1 }),
                "enter" | "space" => {
                    self.activate(day, cx);
                    None
                }
                "escape" => {
                    self.set_open(false, window, cx);
                    None
                }
                _ => return,
            };
            if let Some(target) = target {
                self.navigate(target, cx);
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn content(&self, state: &Entity<Self>, window: &Window, cx: &App) -> View {
        let colors = Theme::current();
        let calendar = self.calendar.read(cx);
        let cursor = self.cursor(cx);
        let viewport = window.viewport_size();
        let button = |months, label: &'static str, arrow: crate::Glyph| {
            let target = self.props.page(cursor, months);
            theme::control(div().id(label))
                .role(Role::Button)
                .aria_label(label)
                .flex()
                .items_center()
                .justify_center()
                .w(px(28.))
                .when(target.is_none(), |node| {
                    crate::choice::inert(node, colors.disabled)
                })
                .when_some(target, |node, day| {
                    node.cursor_pointer()
                        .hover(|s| s.bg(rgb(colors.subtle_hover)))
                        .on_click(window.listener_for(state, move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.navigate(day, cx);
                        }))
                })
                .child(arrow.control(target.is_none()))
                .a11y_disabled(target.is_none())
        };
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .flex_shrink_0()
            .child(button(-12, "Previous year", crate::Glyph::DOUBLE_LEFT))
            .child(button(-1, "Previous month", crate::Glyph::LEFT))
            .child(cursor.strftime("%Y-%m").to_string())
            .child(button(1, "Next month", crate::Glyph::RIGHT))
            .child(button(12, "Next year", crate::Glyph::DOUBLE_RIGHT));
        let row = |index: usize| {
            div()
                .id(index)
                .role(Role::Row)
                .grid()
                .grid_cols(7)
                .flex_shrink_0()
        };
        let cell = || {
            div()
                .flex()
                .items_center()
                .justify_center()
                .h(px(32.))
                .rounded(px(colors.radius))
        };
        let weekdays = row(0)
            .text_color(rgb(colors.muted))
            .text_size(px(12.))
            .children(
                ["Su", "Mo", "Tu", "We", "Th", "Fr", "Sa"]
                    .map(|name| cell().id(name).role(Role::ColumnHeader).child(name)),
            );
        let day_cell = |day: Date| {
            let selected = self.props.value == day;
            let disabled = calendar
                .disabled_matcher_ref()
                .is_some_and(|m| m.matched(&day));
            cell()
                .id(day.to_string())
                .role(Role::GridCell)
                .aria_label(day.to_string())
                .aria_selected(selected)
                .when(day.month() != cursor.month(), |node| {
                    node.text_color(rgb(colors.muted))
                })
                .when(disabled, |node| crate::choice::inert(node, colors.disabled))
                .when(!disabled, |node| {
                    node.cursor_pointer()
                        .when(selected, |node| {
                            node.bg(rgb(colors.accent))
                                .text_color(rgb(colors.on_accent))
                        })
                        .when(!selected, |node| {
                            node.hover(|s| s.bg(rgb(colors.subtle_hover)))
                        })
                        .on_click(window.listener_for(state, move |s, _, _, cx| {
                            cx.stop_propagation();
                            s.activate(day, cx);
                        }))
                })
                .when(cursor == day, |node| {
                    node.aria_active_descendant()
                        .border_1()
                        .border_color(rgb(colors.ring_color))
                })
                .child(day.day().to_string())
                .a11y_disabled(disabled)
        };
        // At Date::MIN the leading days of the first week cannot be represented.
        let weeks = calendar.days();
        let capacity = weeks.len() * 7;
        let mut days = weeks.into_iter().flatten().peekable();
        let leading = days
            .peek()
            .map_or(0, |d| d.weekday().to_sunday_zero_offset() as usize);
        let slots: Vec<_> = std::iter::repeat_n(None, leading)
            .chain(days.map(Some))
            .take(capacity)
            .collect();
        let weeks = div()
            .id("weeks")
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(slots.chunks(7).enumerate().map(|(index, week)| {
                row(index + 1).children(week.iter().map(|date| match date {
                    Some(day) => day_cell(*day).into_any_element(),
                    None => cell().into_any_element(),
                }))
            }));
        super::surface(colors)
            .id("calendar")
            .role(Role::Grid)
            .aria_label(self.props.label.clone())
            .w((viewport.width - px(16.)).clamp(px(1.), px(256.)))
            .max_h((viewport.height - px(16.)).max(px(1.)))
            .p(px(8.))
            .text_size(px(14.))
            .on_mouse_down_out(window.listener_for(state, |s, _, w, cx| s.set_open(false, w, cx)))
            .on_any_mouse_down(|_, w, cx| {
                w.prevent_default();
                cx.stop_propagation();
            })
            .child(header)
            .child(weekdays)
            .child(weeks)
            .into_any_element()
    }
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let state = scope.native_state(0, |w, cx| State::new(props.clone(), w, cx));
    let colors = Theme::current();
    let id = scope.click_id(0);
    scope.with_context(|window, cx| {
        state.update(cx, |s, cx| s.reconcile(props, window, cx));
        let s = state.read(cx);
        let open = s.open.is_some();
        let disabled = s.props.disabled();
        let value = s.props.value.to_string();
        let trigger = theme::control(div())
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .px(px(10.))
            .min_w(px(144.))
            .when(disabled, forms::inert)
            .when(!disabled, |node| {
                forms::field(node)
                    .cursor_pointer()
                    .when(open || s.trigger.is_focused(window), |node| {
                        node.border_color(rgb(colors.ring_color))
                    })
            })
            .on_mouse_down(
                MouseButton::Left,
                window.listener_for(&state, move |s, _, w, cx| {
                    w.prevent_default();
                    cx.stop_propagation();
                    s.set_open(!open, w, cx);
                }),
            )
            .child(value.clone())
            .child(crate::Glyph::DOWN.control(disabled));
        let popup = Popup::new("popup", trigger)
            .boundary(Bounds::new(Default::default(), window.viewport_size()))
            .offset(px(4.))
            .when(open, |popup| {
                // Anchor focus in the field's tab order, not at the end of the
                // window where deferred content paints. Dialog binds Enter to Confirm.
                popup
                    .track_focus(&s.calendar.read(cx).focus_handle)
                    .on_action(window.listener_for(&state, |s, _: &Confirm, _, cx| {
                        s.activate(s.cursor(cx), cx);
                    }))
                    .content(s.content(&state, window, cx))
            });
        DatePicker::new(id, &s.trigger)
            .aria_label(s.props.label.clone())
            .aria_value(value)
            .flex_shrink_0()
            .disabled(disabled)
            .open(open)
            // GPUI synthesizes mouse down/up for the accessibility Click action.
            .when(!disabled, |node| {
                node.on_click(|_, _, cx| cx.stop_propagation())
            })
            .on_key_down(window.listener_for(&state, State::key))
            .on_open_change(move |open, w, cx| state.update(cx, |s, cx| s.set_open(open, w, cx)))
            .child(popup)
            .into_any_element()
    })
}
