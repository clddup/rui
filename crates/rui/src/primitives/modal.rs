//! Controlled modal. Keep the component mounted and change `open` to show or hide it.

use crate::{
    Callback, Children,
    native::{
        Scope, View,
        gpui::{App, MouseButton, ViewElement, Window, div, prelude::*, px, rgba},
    },
};
use gpui_base::{Dialog, DialogPopup};

pub mod layer {
    use super::*;
    pub struct Props {
        pub width: f32,
        pub right: bool,
        pub backdrop: u32,
        pub open: bool,
        pub title: String,
        pub children: Children,
        pub on_dismiss: Callback,
    }

    pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
        super::surface(scope, props)
    }
}
use layer::Props;
mod focus;
#[cfg(test)]
mod tests;

pub(super) use focus::focus_scope;

pub(super) fn can_focus(target: &gpui::FocusHandle, window: &Window, cx: &App) -> bool {
    target.is_rendered(window)
        && focus_scope(window, cx).is_none_or(|host| host.contains(target, window))
}

struct Modal {
    props: Props,
}

impl IntoElement for Modal {
    type Element = ViewElement<Self>;
    fn into_element(self) -> Self::Element {
        ViewElement::new(self)
    }
}

fn surface(scope: &mut Scope<'_>, props: Props) -> View {
    div()
        .id(scope.click_id(0))
        .absolute()
        .size_0()
        .when(props.open, |root| root.child(Modal { props }))
        .into_any_element()
}

impl RenderOnce for Modal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { props } = self;
        let drawer = props.right;
        // Slots are constructed inside-out. Register only when GPUI actually
        // lays out the open modal, not while assembling a possibly unused slot.
        let state = window.use_keyed_state("rui-dialog", cx, focus::Mount::new);
        let key = window.window_handle().window_id();
        let id = state.entity_id();
        let index = state.read(cx).index(window, cx);
        let top = focus::is_top(key, id, cx);
        let viewport = window.viewport_size();
        let panel = DialogPopup::new()
            .w(px(props.width.max(0.)))
            .max_w((viewport.width - px(if drawer { 0. } else { 32. })).max(px(0.)))
            .when(drawer, |panel| {
                panel.absolute().top_0().right_0().h(viewport.height)
            })
            .children(props.children);
        // Occlusion hides even the base backdrop's parent hitbox. Handle the
        // press on the actual shield, without also requesting dismissal there.
        let dismiss = props.on_dismiss.clone();
        let backdrop = div()
            .absolute()
            .inset_0()
            .bg(rgba(props.backdrop))
            .occlude()
            .on_any_mouse_down(move |event, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                if event.button == MouseButton::Left && focus::is_top(key, id, cx) {
                    dismiss.emit((), cx);
                }
            });
        Dialog::new(cx)
            .stacked_layer(id.as_u64() as usize, index, top)
            .focus_handle(state.read(cx).host.clone())
            .accessibility_label(props.title)
            .on_ok(|_, _, _| false)
            .on_close(move |_, _, cx| {
                if focus::is_top(key, id, cx) {
                    props.on_dismiss.emit((), cx);
                }
            })
            .close_on_backdrop_press(false)
            .backdrop(backdrop)
            .popup(panel)
    }
}
