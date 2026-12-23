//! Semantic colors shared by templates and native controls.
use rui::native::gpui::{BoxShadow, Div, StyleRefinement, prelude::*, px, rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ControlSize {
    XSmall,
    Small,
    #[default]
    Medium,
    Large,
}

impl ControlSize {
    pub(crate) fn button_class(self) -> &'static str {
        match self {
            Self::Small => "h-[24px] px-[8px] text-[14px]",
            Self::Large => "h-[32px] px-[12px] text-[16px]",
            Self::XSmall | Self::Medium => self.class(),
        }
    }

    pub(crate) fn class(self) -> &'static str {
        match self {
            Self::XSmall => "h-[20px] px-[4px] text-[12px]",
            Self::Small => "h-[24px] px-[8px] text-[13px]",
            Self::Medium => "h-[32px] px-[10px] text-[14px]",
            Self::Large => "h-[36px] px-[14px] text-[16px]",
        }
    }
}

/// Colors use 0xRRGGBB. Override individual roles with Rust struct update syntax.
///
/// The light and dark palettes follow the neutral, shadcn-style desktop tokens
/// used by GPUI Kit. Fields cover more state than a typical CSS theme so
/// applications can tune components without replacing their behaviour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub canvas: u32,
    pub surface: u32,
    pub ink: u32,
    pub muted: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub on_accent: u32,
    pub secondary: u32,
    pub secondary_hover: u32,
    pub on_secondary: u32,
    pub subtle: u32,
    pub subtle_hover: u32,
    pub edge: u32,
    pub outline: u32,
    pub disabled: u32,
    pub disabled_surface: u32,
    pub danger: u32,
    pub danger_surface: u32,
    pub danger_hover: u32,
    pub on_danger: u32,
    pub ring_color: u32,
    pub radius: f32,
    pub radius_lg: f32,
    pub panel: u32,
    pub input_border: u32,
    pub switch: u32,
    pub switch_thumb: u32,
    pub tab_bar: u32,
    pub tab_active: u32,
    pub tab_foreground: u32,
    pub tab_active_foreground: u32,
}

impl Theme {
    pub const fn light() -> Self {
        Self {
            canvas: 0xffffff,
            surface: 0xffffff,
            ink: 0x0a0a0a,
            muted: 0x737373,
            accent: 0x171717,
            accent_hover: 0x262626,
            on_accent: 0xfafafa,
            secondary: 0xe5e5e5,
            secondary_hover: 0xd4d4d4,
            on_secondary: 0x171717,
            subtle: 0xf5f5f5,
            subtle_hover: 0xe5e5e5,
            edge: 0xc8c8c8,
            outline: 0xe5e5e5,
            disabled: 0x858585,
            disabled_surface: 0xe8e8e8,
            danger: 0xdc2626,
            danger_surface: 0xfcdada,
            danger_hover: 0xfac7c7,
            on_danger: 0xef4444,
            ring_color: 0xa3a3a3,
            radius: 6.,
            radius_lg: 8.,
            panel: 0xf5f5f5,
            input_border: 0xe5e5e5,
            switch: 0xd4d4d4,
            switch_thumb: 0xffffff,
            tab_bar: 0xf5f5f5,
            tab_active: 0xffffff,
            tab_foreground: 0x404040,
            tab_active_foreground: 0x171717,
        }
    }

    pub const fn dark() -> Self {
        Self {
            canvas: 0x0a0a0a,
            surface: 0x151515,
            ink: 0xfafafa,
            muted: 0xa3a3a3,
            accent: 0xfafafa,
            accent_hover: 0xf5f5f5,
            on_accent: 0x171717,
            secondary: 0x262626,
            secondary_hover: 0x404040,
            on_secondary: 0xfafafa,
            subtle: 0x262626,
            subtle_hover: 0x404040,
            edge: 0x515151,
            outline: 0x262626,
            disabled: 0x909090,
            disabled_surface: 0x2b2b2b,
            danger: 0xef4444,
            danger_surface: 0x3a1f1f,
            danger_hover: 0x522929,
            on_danger: 0xf87171,
            ring_color: 0x737373,
            radius: 6.,
            radius_lg: 8.,
            panel: 0x171717,
            input_border: 0x2f2f2f,
            switch: 0x404040,
            switch_thumb: 0x0a0a0a,
            tab_bar: 0x171717,
            tab_active: 0x0a0a0a,
            tab_foreground: 0xd4d4d4,
            tab_active_foreground: 0xfafafa,
        }
    }

    /// The closest theme in the current render, or the light palette.
    pub fn current() -> Self {
        let mut theme = rui::context::<Self>()
            .as_deref()
            .copied()
            .unwrap_or_default();
        for radius in [&mut theme.radius, &mut theme.radius_lg] {
            if !radius.is_finite() || *radius < 0. {
                *radius = 0.;
            }
        }
        theme
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::light()
    }
}

pub fn ring(style: StyleRefinement) -> StyleRefinement {
    let theme = Theme::current();
    style.shadow(vec![
        BoxShadow::new(px(0.), px(0.), rgb(theme.ring_color).into()).spread_radius(px(3.)),
        BoxShadow::new(px(0.), px(0.), rgb(theme.surface).into()).spread_radius(px(1.)),
    ])
}

pub fn control<T: Styled>(node: T) -> T {
    let radius = Theme::current().radius;
    node.h(px(32.))
        .flex_shrink_0()
        .rounded(px(radius))
        .text_size(px(14.))
}

pub fn panel(node: Div) -> Div {
    let theme = Theme::current();
    node.bg(rgb(theme.panel))
        .text_color(rgb(theme.ink))
        .rounded(px(theme.radius_lg))
}

pub fn ink(node: Div) -> Div {
    node.text_color(rgb(Theme::current().ink))
}

pub fn muted(node: Div) -> Div {
    node.text_color(rgb(Theme::current().muted))
}
pub fn error(node: Div) -> Div {
    node.text_color(rgb(Theme::current().danger))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palettes_expose_gpui_kit_tokens_and_customizable_geometry() {
        let light = Theme::light();
        let dark = Theme::dark();
        assert_ne!(light.canvas, dark.canvas);
        assert_ne!(light.panel, light.surface);
        assert_ne!(light.tab_active, light.tab_bar);
        assert_eq!(light.radius, 6.);
        assert_eq!(dark.tab_active_foreground, 0xfafafa);
        let custom = Theme {
            radius: 0.,
            ring_color: 0x2563eb,
            ..light
        };
        assert_eq!(custom.radius, 0.);
        assert_ne!(custom.ring_color, light.ring_color);
    }
}
