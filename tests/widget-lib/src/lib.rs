//! Third-party controls: the build script never links this native library.
use rui::native::{
    Scope, View,
    gpui::{Div, div, prelude::*, px},
};

pub type Step = i32;
widget_contract::controls!(rui::native::define_controls);

mod templates {
    rui::components!();
}
pub use templates::{Action, ChoiceList, Counter, StepButton, TextProbe};

// A registered utility may be a static function pointer, not just a function item.
pub static FRAME: fn(Div) -> Div = frame;

pub fn frame(node: Div) -> Div {
    node.overflow_hidden().w(px(150.)).h(px(40.))
}

fn stepper(scope: &mut Scope<'_>, props: stepper::Props) -> View {
    let total = scope.native_state(0, |_, _| 0_i32);
    let (node, presentation) = props.style.apply_in(scope, 0, div());
    presentation.wrap(
        node.children(props.children)
            .id(scope.click_id(0))
            .on_click(move |_, _, cx| {
                let value = total.update(cx, |value, cx| {
                    *value = value.saturating_add(props.step);
                    cx.notify();
                    *value
                });
                props.on_step.emit(value, cx);
            }),
    )
}
