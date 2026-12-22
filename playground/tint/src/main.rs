#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use rui::native::gpui::{Div, prelude::*};

rui::components!();

fn pointer(node: Div) -> Div {
    node.cursor_pointer()
}

mod copy {
    use rui::native::{
        Scope, View,
        gpui::{ClipboardItem, Role, div, prelude::*},
    };

    pub struct Props {
        pub style: rui::Styles,
        pub children: rui::Children,
        pub value: String,
        pub label: String,
        pub on_copy: rui::Callback,
    }

    pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
        props
            .style
            .apply(div())
            .id(scope.click_id(0))
            .role(Role::Button)
            .aria_label(props.label)
            .tab_index(0)
            .cursor_pointer()
            .hover(|s| s.opacity(0.92))
            .focus_visible(|s| s.opacity(0.82))
            .children(props.children)
            .on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(props.value.clone()));
                props.on_copy.emit((), cx);
            })
            .into_any_element()
    }
}

mod icon {
    use rui::native::{
        Scope, View,
        gpui::{prelude::*, px, rgb, svg},
    };

    pub struct Props {
        pub color: u32,
        pub path: String,
    }

    pub fn render(_: &mut Scope<'_>, props: Props) -> View {
        svg()
            .path(props.path)
            .size(px(17.))
            .text_color(rgb(props.color))
            .into_any_element()
    }
}

fn main() -> std::io::Result<()> {
    let assets = rui::Assets::default()
        .with("copy.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="1.8" stroke-linecap="round"><rect x="8" y="8" width="13" height="13" rx="3"/><path d="M15 5V4a1 1 0 0 0-1-1H6a3 3 0 0 0-3 3v8a1 1 0 0 0 1 1h1"/></svg>"#)?
        .with("check.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="black" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m4 12 5 5L20 6"/></svg>"#)?;
    let window = rui::Window::new("色笺  ·  Tint")
        .size(960., 610.)
        .min_size(790., 500.);
    rui::Application::new()
        .assets(assets)
        .window(window, Palette::render)
        .try_run()
}
