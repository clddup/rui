#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod colors;

use colors::{Color, parse_color};
use gpui::{
    App, Bounds, Context, Div, Window, WindowBounds, WindowOptions, prelude::*, px, rgb, size,
};

mod theme;
include!(concat!(env!("OUT_DIR"), "/rsx_modules.generated.rs"));
use studio::Studio;

impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        studio::studio(self, cx)
    }
}

fn apply_colors(mut node: Div, classes: &str) -> Div {
    for token in classes.split_whitespace() {
        node = match parse_color(token) {
            Some(Color::Background(value)) => node.bg(rgb(value)),
            Some(Color::Text(value)) => node.text_color(rgb(value)),
            None => {
                eprintln!("Ignoring unsupported dynamic class: {token}");
                continue;
            }
        };
    }
    node
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(560.), px(340.)), cx);
        cx.on_window_closed(|cx, _| cx.quit()).detach();
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(510.), px(340.))),
                ..Default::default()
            },
            |window, cx| {
                window.set_window_title("Rui — RSX Studio");
                cx.new(|_| Studio::default())
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_colors_round_trip() {
        for (bg, ink) in theme::PALETTES {
            assert_eq!(
                parse_color(&format!("bg-[#{bg:06x}]")),
                Some(Color::Background(bg))
            );
            assert_eq!(
                parse_color(&format!("text-[#{ink:06x}]")),
                Some(Color::Text(ink))
            );
        }
        for bad in [
            "bg-[#fff]",
            "bg-[#+12345]",
            "text-[#ffffff00]",
            "bg-[#redred]",
            "x-[#abcdef]",
        ] {
            assert!(parse_color(bad).is_none());
        }
    }
}
