//! Single-thumb controlled horizontal slider.
use super::numeric::Range;
use crate::{Theme, choice};
use gpui_base::{
    A11yDisabledExt, LayoutDirection, SliderIndicator, SliderTrack,
    slider::{SliderEvent, SliderState},
};
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{
            AccessibleAction, App, Entity, FocusHandle, MouseButton, Orientation, Role,
            Subscription, accesskit::ActionData, div, prelude::*, px, relative, rgb,
        },
    },
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub value: f32,
    pub on_change: Callback<f32>,
    #[builder(default = 0.)]
    pub min: f32,
    #[builder(default = 100.)]
    pub max: f32,
    #[builder(default = 1.)]
    pub step: f32,
    #[builder(default)]
    pub disabled: bool,
}

struct State {
    slider: Entity<SliderState>,
    focus: FocusHandle,
    value: f32,
    change: Option<Callback<f32>>,
    _events: Subscription,
}

// GPUI owns pointer and touch tracking. Keep keys and accessibility actions
// on the same grid as NumberInput, including the short interval before max.
#[derive(Clone)]
struct Steps {
    range: Range,
    value: f32,
    change: Callback<f32>,
}
impl Steps {
    fn set(&self, target: f64, cx: &mut App) {
        let next = self.range.snap(target) as f32;
        if next != self.value {
            self.change.emit(next, cx);
        }
    }
    fn advance(&self, forward: bool, count: usize, cx: &mut App) {
        let mut next = self.value.to_string().parse::<f64>().unwrap();
        for _ in 0..count {
            let previous = next;
            next = self.range.advance(previous, forward);
            // A short last interval can vanish when converting back to f32
            // (100 * 0.01f32). Move to the preceding distinct grid point.
            if next != previous && next as f32 == previous as f32 {
                next = self.range.advance(next, forward);
            }
        }
        self.set(next, cx);
    }
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let Props {
        min,
        max,
        step,
        value,
        label,
        on_change,
        disabled,
    } = props;
    if Range::new(min.into(), max.into(), step.into()).is_none()
        || !(max - min).is_finite()
        || min + step == min
        || max - step == max
    {
        return div()
            .child(format!("Slider {label}: invalid range or step"))
            .into_any_element();
    }
    // Promote the shortest round-trippable decimal, not the f32 binary tail:
    // 99 * f64::from(0.01f32) would round down to 0.98999995f32.
    let decimal = |n: f32| n.to_string().parse::<f64>().unwrap();
    let range = Range {
        min: decimal(min),
        max: decimal(max),
        step: decimal(step),
    };
    let value = value.max(min).min(max);
    let id = scope.click_id(0);
    let state = scope.native_state(0, |_, cx| {
        let slider = cx.new(|_| {
            SliderState::new()
                .min(min)
                .max(max)
                .step(step)
                .default_value(value)
        });
        let events = cx.subscribe(&slider, |state: &mut State, _, event: &SliderEvent, cx| {
            if let SliderEvent::Change(next) = event {
                let next = next.end();
                if next.is_finite()
                    && next != state.value
                    && let Some(change) = &state.change
                {
                    change.emit(next, cx);
                }
                // Restore the controlled thumb even if the parent rejected the request.
                cx.notify();
            }
        });
        State {
            slider,
            focus: cx.focus_handle(),
            value,
            change: None,
            _events: events,
        }
    });
    let colors = Theme::current();
    scope.with_context(|w, cx| {
        let (slider, focus) = state.update(cx, |state, cx| {
            state.value = value;
            state.change = (!disabled).then_some(on_change.clone());
            state.slider.update(cx, |slider, cx| {
                if slider.min_value() != min {
                    slider.set_min(min, w, cx);
                }
                if slider.max_value() != max {
                    slider.set_max(max, w, cx);
                }
                if slider.step_value() != step {
                    slider.set_step(step, w, cx);
                }
                if slider.value().end() != value {
                    slider.set_value(value, w, cx);
                }
            });
            (
                state.slider.clone(),
                state.focus.clone().tab_stop(!disabled),
            )
        });
        let fraction = slider.read(cx).percentage().end;
        let rtl = LayoutDirection::global(cx).is_rtl();
        let accent = if disabled {
            colors.disabled
        } else {
            colors.accent
        };
        let thumb = div()
            .absolute()
            .left(relative(if rtl { 1. - fraction } else { fraction }))
            .ml(px(-7.))
            .top(px(-5.))
            .size(px(14.))
            .rounded_full()
            .bg(rgb(colors.surface))
            .border_2()
            .border_color(rgb(accent))
            .when(!disabled && focus.is_focused(w), |node| {
                node.border_color(rgb(colors.ring_color)).shadow_sm()
            });
        let bar = SliderIndicator::new(&slider)
            .relative()
            .h(px(4.))
            .w_full()
            .rounded_full()
            .bg(rgb(colors.edge))
            .child(
                div()
                    .h_full()
                    .w(relative(fraction))
                    .when(rtl, |node| node.absolute().right_0())
                    .bg(rgb(accent))
                    .rounded_full(),
            )
            .child(thumb);
        let track = SliderTrack::new(&slider)
            .disabled(disabled)
            .relative()
            .flex()
            .items_center()
            .size_full()
            .px(px(7.))
            .when(disabled, |node| choice::inert(node, colors.disabled))
            .when(!disabled, |node| node.cursor_pointer())
            .child(bar);
        div()
            .id(id)
            .role(Role::Slider)
            .aria_label(label)
            .track_focus(&focus)
            .aria_numeric_value(value.into())
            .aria_min_numeric_value(min.into())
            .aria_max_numeric_value(max.into())
            .aria_numeric_value_step(step.into())
            .aria_orientation(Orientation::Horizontal)
            .h(px(28.))
            .w_full()
            .flex_none()
            .child(track)
            .when(!disabled, |node| {
                let release = slider.clone();
                let steps = Steps {
                    range,
                    value,
                    change: on_change,
                };
                let inc = steps.clone();
                let dec = steps.clone();
                let set = steps.clone();
                node.on_a11y_action(AccessibleAction::Increment, move |_, _, cx| {
                    inc.advance(true, 1, cx)
                })
                .on_a11y_action(AccessibleAction::Decrement, move |_, _, cx| {
                    dec.advance(false, 1, cx)
                })
                .on_a11y_action(AccessibleAction::SetValue, move |data, _, cx| {
                    if let Some(ActionData::NumericValue(v)) = data
                        && v.is_finite()
                    {
                        set.set(*v, cx);
                    }
                })
                .on_key_down(move |event, _, cx| {
                    if event.keystroke.modifiers.modified() {
                        return;
                    }
                    match event.keystroke.key.as_str() {
                        "home" => steps.set(range.min, cx),
                        "end" => steps.set(range.max, cx),
                        "pageup" => steps.advance(true, 10, cx),
                        "pagedown" => steps.advance(false, 10, cx),
                        "up" => steps.advance(true, 1, cx),
                        "down" => steps.advance(false, 1, cx),
                        "right" => steps.advance(!rtl, 1, cx),
                        "left" => steps.advance(rtl, 1, cx),
                        _ => return,
                    }
                    cx.stop_propagation();
                })
                .on_mouse_up(MouseButton::Left, move |_, _, cx| {
                    release.update(cx, |s, cx| s.handle_release(cx))
                })
                .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
                    slider.update(cx, |s, cx| s.handle_release(cx))
                })
            })
            .a11y_disabled(disabled)
            .into_any_element()
    })
}
