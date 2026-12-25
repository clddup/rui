//! A numeric draft is not a business value until Enter, blur or stepping.
use super::{
    editor::{self, Editor},
    numeric::Range,
};
use crate::Theme;
use gpui_base::{
    Button, NumberInput, NumberStep, StepAction,
    input::{Escape, MaskPattern},
};
use rui::{
    Callback,
    native::{
        Scope, View, callback,
        gpui::{EntityId, Focusable, div, prelude::*, px, rgb},
    },
};

#[doc(hidden)]
pub use rui::native::builder_props as Props;

#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub value: f64,
    pub on_change: Callback<f64>,
    #[builder(default = 0.)]
    pub min: f64,
    #[builder(default = 100.)]
    pub max: f64,
    #[builder(default = 1.)]
    pub step: f64,
    #[builder(default)]
    pub readonly: bool,
    #[builder(default)]
    pub disabled: bool,
}

struct State {
    value: f64,
    range: Range,
    configured: Option<(EntityId, Range)>,
    draft: Option<String>,
    change: Option<Callback<f64>>,
}

impl State {
    // Mirror gpui-base's button policy for keyboard steps, including the
    // incomplete draft (nothing to decrement until a number is present).
    fn at_bound(&self, action: StepAction) -> bool {
        let value = match &self.draft {
            None => self.value,
            Some(text) => match text.trim().parse::<f64>() {
                Ok(v) => v,
                Err(_) => return action == StepAction::Decrement,
            },
        };
        match action {
            StepAction::Increment => value >= self.range.max,
            StepAction::Decrement => value <= self.range.min,
        }
    }

    fn commit(&mut self, step: Option<StepAction>, cx: &mut Context<Self>) {
        let Some(change) = &self.change else { return };
        if step.is_some_and(|action| self.at_bound(action)) {
            return;
        }
        let draft = self.draft.take();
        if draft.is_none() && step.is_none() {
            return;
        }
        let parsed = draft
            .and_then(|s| s.trim().parse::<f64>().ok())
            .filter(|v| v.is_finite());
        let next = match step {
            Some(action) => self.range.advance(
                parsed.unwrap_or(self.value),
                action == StepAction::Increment,
            ),
            None => parsed.map_or(self.value, |v| self.range.snap(v)),
        };
        cx.notify();
        if next != self.value {
            change.emit(next, cx);
        }
    }
}

fn button(button: Button, glyph: crate::Glyph, label: String, disabled: bool) -> Button {
    let colors = Theme::current();
    button
        .w(px(28.))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .accessibility_label(label)
        .text_color(rgb(if disabled {
            colors.disabled
        } else {
            colors.ink
        }))
        .when(!disabled, |node| {
            node.cursor_pointer().hover(|s| s.bg(rgb(colors.subtle)))
        })
        .child(glyph.inherited(14.))
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let Props {
        label,
        value,
        min,
        max,
        step,
        on_change,
        disabled,
        readonly,
    } = props;
    let Some(range) = Range::new(min, max, step) else {
        return div()
            .child(format!("NumberInput {label}: invalid range or step"))
            .into_any_element();
    };
    let value = value.max(min).min(max);
    let locked = disabled || readonly;
    let state = scope.native_state(0, |_, _| State {
        value,
        range,
        configured: None,
        draft: None,
        change: None,
    });
    let (text, at_min, at_max) = scope.with_context(|_, cx| {
        state.update(cx, |state, _| {
            if locked || state.value != value || state.range != range {
                state.draft = None;
            }
            state.range = range;
            state.value = value;
            state.change = (!locked).then_some(on_change);
            (
                state.draft.clone().unwrap_or_else(|| value.to_string()),
                state.at_bound(StepAction::Decrement),
                state.at_bound(StepAction::Increment),
            )
        })
    });
    let weak = state.downgrade();
    let edit = callback(move |text, cx| {
        let _ = weak.update(cx, |state, cx| {
            state.draft = Some(text);
            cx.notify();
        });
    });
    let weak = state.downgrade();
    let submit = callback(move |(), cx| {
        let _ = weak.update(cx, |state, cx| state.commit(None, cx));
    });
    let (view, input) = Editor {
        label: label.clone(),
        value: text,
        placeholder: None,
        disabled,
        readonly,
        edit,
        blur: submit.clone(),
        submit,
    }
    .mount(scope);
    let Some(input) = input else {
        return editor::frame(true, false).child(view).into_any_element();
    };
    let focused = scope.with_context(|w, cx| {
        let key = (input.entity_id(), range);
        if state.read(cx).configured != Some(key) {
            input.update(cx, |editor, cx| {
                editor.set_mask_pattern(MaskPattern::None, w, cx);
                editor.set_min(Some(min), w, cx);
                editor.set_max(Some(max), w, cx);
                editor.set_step(NumberStep::Fixed(step), w, cx);
            });
            state.update(cx, |state, _| state.configured = Some(key));
        }
        input.focus_handle(cx).is_focused(w)
    });
    let less = format!("减少{label}");
    let more = format!("增加{label}");
    let cancel = state.clone();
    let number = NumberInput::new(&input)
        .input(view)
        .size_full()
        .accessibility_label(label)
        .stepper(!readonly)
        .decrement_button(move |b| button(b, crate::Glyph::MINUS, less, at_min))
        .increment_button(move |b| button(b, crate::Glyph::PLUS, more, at_max))
        .on_step(move |action, _, cx| {
            if !input.read(cx).is_composing() {
                state.update(cx, |state, cx| state.commit(Some(action), cx));
            }
        });
    editor::frame(false, focused)
        .on_action(move |_: &Escape, _, cx| {
            cancel.update(cx, |state, cx| {
                if state.draft.take().is_some() {
                    cx.notify();
                } else {
                    cx.propagate();
                }
            });
        })
        .child(number)
        .into_any_element()
}
