//! Controlled modal. Keep the component mounted and change `open` to show or hide it.
use crate::Theme;
use gpui_base::{Dialog, DialogPopup, DialogTitle};
use rui::{
    Callback, Children,
    native::{
        Scope, View,
        gpui::{
            App, MouseButton, SharedString, ViewElement, Window, div, prelude::*, px, rgb, rgba,
        },
    },
};

pub struct Props {
    pub open: bool,
    pub title: String,
    pub children: Children,
    pub on_dismiss: Callback,
}

mod focus;

struct Modal {
    props: Props,
    colors: Theme,
    scroll_id: SharedString,
}

impl IntoElement for Modal {
    type Element = ViewElement<Self>;
    fn into_element(self) -> Self::Element {
        ViewElement::new(self)
    }
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    div()
        .id(scope.click_id(0))
        .absolute()
        .size_0()
        .when(props.open, |root| {
            root.child(Modal {
                props,
                colors: Theme::current(),
                scroll_id: scope.click_id(1),
            })
        })
        .into_any_element()
}

impl RenderOnce for Modal {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            props,
            colors,
            scroll_id,
        } = self;
        // Slots are constructed inside-out. Register only when GPUI actually
        // lays out the open modal, not while assembling a possibly unused slot.
        let state = window.use_keyed_state("rui-dialog", cx, focus::Mount::new);
        let key = window.window_handle().window_id();
        let id = state.entity_id();
        let index = state.read(cx).index(window, cx);
        let top = focus::is_top(key, id, cx);
        let viewport = window.viewport_size();
        let content = div()
            .id(scroll_id)
            .max_h((viewport.height - px(34.)).max(px(1.)))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .p(px(24.))
                    .child(
                        DialogTitle::new()
                            .text_size(px(18.))
                            .child(props.title.clone()),
                    )
                    .children(props.children),
            );
        let panel = DialogPopup::new()
            .w(px(440.))
            .max_w((viewport.width - px(32.)).max(px(0.)))
            .bg(rgb(colors.surface))
            .text_color(rgb(colors.ink))
            .border_1()
            .border_color(rgb(colors.outline))
            .rounded(px(colors.radius_lg))
            .shadow_lg()
            .child(content);
        // Occlusion hides even the base backdrop's parent hitbox. Handle the
        // press on the actual shield, without also requesting dismissal there.
        let dismiss = props.on_dismiss.clone();
        let backdrop = div()
            .absolute()
            .inset_0()
            .bg(rgba(0x00000066))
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
