//! Controlled modal. Keep the component mounted and change `open` to show or hide it.
use crate::Theme;
use gpui_base::{Dialog, DialogPopup, DialogTitle};
use rui::{
    Callback, Children,
    native::{
        Scope, View,
        gpui::{
            App, FocusHandle, MouseButton, WeakFocusHandle, Window, div, prelude::*, px, rgb, rgba,
        },
    },
};

pub struct Props {
    pub open: bool,
    pub title: String,
    pub children: Children,
    pub on_dismiss: Callback,
}

struct ModalFocus {
    host: FocusHandle,
    open: bool,
    previous: Option<WeakFocusHandle>,
}

impl ModalFocus {
    fn sync(&mut self, open: bool, window: &mut Window, cx: &mut App) {
        if self.open == open {
            return;
        }
        self.open = open;
        if open {
            self.previous = window.focused(cx).map(|handle| handle.downgrade());
            self.host.focus(window, cx);
        } else if let Some(handle) = self.previous.take().and_then(|handle| handle.upgrade()) {
            handle.focus(window, cx);
        } else {
            window.blur(cx);
        }
    }
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let colors = Theme::current();
    let state = scope.native_state(0, |window, cx| {
        // A conditional parent may remove the component instead of rendering open=false.
        cx.on_release_in(window, |state: &mut ModalFocus, window, cx| {
            state.sync(false, window, cx);
        })
        .detach();
        ModalFocus {
            host: cx.focus_handle(),
            open: false,
            previous: None,
        }
    });
    let id = scope.click_id(0);
    let scroll_id = scope.click_id(1);
    scope.with_context(|window, cx| {
        state.update(cx, |state, cx| state.sync(props.open, window, cx));
        let root = div().id(id).absolute().size_0();
        if !props.open {
            return root.into_any_element();
        }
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
                if event.button == MouseButton::Left {
                    dismiss.emit((), cx);
                }
            });
        root.child(
            Dialog::new(cx)
                .focus_handle(state.read(cx).host.clone())
                .accessibility_label(props.title)
                .on_ok(|_, _, _| false)
                .on_close(move |_, _, cx| props.on_dismiss.emit((), cx))
                .close_on_backdrop_press(false)
                .backdrop(backdrop)
                .popup(panel),
        )
        .into_any_element()
    })
}
