//! Button variants and their state-specific appearance.
use crate::{Theme, theme};
use rui::native::gpui::{Animation, AnimationExt, Div, div, prelude::*, px, rgb};
use std::time::Duration;

/// Visual emphasis, independent of the button's activation semantics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ButtonVariant {
    #[default]
    Default,
    Primary,
    Secondary,
    Danger,
    Quiet,
    Ghost,
    Link,
    Text,
}

impl ButtonVariant {
    // Choose one treatment. In particular an outline cannot re-enable hover
    // or override a disabled foreground, and loading cannot install a listener.
    pub(crate) fn class(self, disabled: bool, outline: bool) -> &'static str {
        match (disabled, outline, self) {
            (true, true, _) => "kit-disabled-outline",
            (true, false, Self::Default) => "kit-disabled kit-faded-frame",
            (true, false, Self::Primary) => "kit-disabled kit-faded-primary",
            (true, false, Self::Secondary) => "kit-disabled kit-faded-secondary",
            (true, false, Self::Danger) => "kit-disabled kit-faded-danger",
            (true, false, Self::Quiet) => "kit-disabled kit-faded-quiet",
            (true, false, Self::Ghost | Self::Link | Self::Text) => "kit-disabled",
            (_, true, Self::Danger) => "kit-danger-outline",
            (_, true, _) => "kit-outline",
            (_, _, Self::Default) => "kit-default",
            (_, _, Self::Primary) => "kit-primary",
            (_, _, Self::Secondary) => "kit-secondary",
            (_, _, Self::Danger) => "kit-danger",
            (_, _, Self::Quiet) => "kit-quiet",
            (_, _, Self::Ghost) => "kit-ghost",
            (_, _, Self::Link) => "kit-link",
            (_, _, Self::Text) => "kit-text",
        }
    }
}

pub fn frame(node: Div) -> Div {
    node.relative()
        .line_height(rui::native::gpui::relative(1.25))
        .focus_visible(theme::ring)
}

fn button(node: Div, foreground: u32, hover: u32) -> Div {
    node.text_color(rgb(foreground))
        .cursor_pointer()
        .hover(|style| style.bg(rgb(hover)))
}

pub fn default(node: Div) -> Div {
    let t = Theme::current();
    button(node, t.ink, t.subtle)
        .bg(rgb(t.surface))
        .border_1()
        .border_color(rgb(t.input_border))
}
pub fn primary(node: Div) -> Div {
    let t = Theme::current();
    button(node, t.on_accent, t.accent_hover).bg(rgb(t.accent))
}
pub fn secondary(node: Div) -> Div {
    let t = Theme::current();
    button(node, t.on_secondary, t.secondary_hover).bg(rgb(t.secondary))
}
pub fn quiet(node: Div) -> Div {
    let t = Theme::current();
    button(node, t.ink, t.subtle_hover).bg(rgb(t.subtle))
}
pub fn ghost(node: Div) -> Div {
    let t = Theme::current();
    button(node, t.on_secondary, t.subtle_hover)
}
pub fn link(node: Div) -> Div {
    text(node).underline()
}
pub fn text(node: Div) -> Div {
    let t = Theme::current();
    node.text_color(rgb(t.accent))
        .cursor_pointer()
        .hover(|s| s.text_color(rgb(t.accent_hover)))
}
pub fn danger(node: Div) -> Div {
    let t = Theme::current();
    button(node, t.on_danger, t.danger_hover).bg(rgb(t.danger_surface))
}

// Fade paint, not the whole element: the label and fill have independent
// contrast, and a transparent variant must stay transparent on every panel.
fn fade(color: u32, alpha: f32) -> rui::native::gpui::Rgba {
    let mut color = rgb(color);
    color.a = alpha;
    color
}

pub fn disabled(node: Div) -> Div {
    node.text_color(fade(Theme::current().muted, 0.5))
        .cursor_not_allowed()
}
pub fn faded_frame(node: Div) -> Div {
    let t = Theme::current();
    node.border_1()
        .border_color(fade(t.input_border, 0.5))
        .bg(fade(t.surface, 0.5))
}
pub fn faded_primary(node: Div) -> Div {
    node.bg(fade(Theme::current().accent, 0.15))
}
pub fn faded_secondary(node: Div) -> Div {
    node.bg(rgb(Theme::current().secondary))
}
pub fn faded_danger(node: Div) -> Div {
    node.bg(fade(Theme::current().danger_surface, 0.15))
}
pub fn faded_quiet(node: Div) -> Div {
    node.bg(rgb(Theme::current().disabled_surface))
}
pub fn disabled_outline(node: Div) -> Div {
    disabled(node)
        .border_1()
        .border_color(rgb(Theme::current().edge))
}
pub fn outline(node: Div) -> Div {
    let t = Theme::current();
    button(node, t.accent, t.subtle)
        .border_1()
        .border_color(rgb(t.accent))
}
pub fn danger_outline(node: Div) -> Div {
    let t = Theme::current();
    button(node, t.danger, t.danger_surface)
        .border_1()
        .border_color(rgb(t.danger))
}

/// Keep the original label in layout while the activity indicator is visible.
pub fn concealed(node: Div) -> Div {
    node.opacity(0.)
}

pub fn activity(node: Div) -> Div {
    let ink = Theme::current().muted;
    node.absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(2.))
        .children((0usize..3).map(|i| {
            div()
                .size(px(3.))
                .rounded_full()
                .bg(rgb(ink))
                .with_animation(
                    ("busy", i),
                    Animation::new(Duration::from_millis(900)).repeat(),
                    move |dot, phase| {
                        dot.opacity(
                            0.6 + 0.4 * ((phase - i as f32 / 3.) * std::f32::consts::TAU).cos(),
                        )
                    },
                )
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_wins_over_all_treatments() {
        use ButtonVariant::*;
        for v in [
            Default, Primary, Secondary, Danger, Quiet, Ghost, Link, Text,
        ] {
            assert_eq!(
                v.class(true, false).split_whitespace().next(),
                Some("kit-disabled")
            );
            assert_eq!(v.class(true, true), "kit-disabled-outline");
            assert_ne!(v.class(false, false), v.class(true, false));
            assert_ne!(v.class(false, true), v.class(true, true));
        }
        assert_eq!(Danger.class(false, true), "kit-danger-outline");
        assert_eq!(Primary.class(false, true), "kit-outline");
    }
}
