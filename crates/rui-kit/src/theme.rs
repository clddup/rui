//! Semantic colors shared by templates and native controls.
mod contrast;
pub use contrast::ContrastIssue;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ControlSize {
    XSmall,
    Small,
    #[default]
    Medium,
    Large,
}

/// Logical pixels shared by Kit templates and native controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlMetrics {
    pub height: f32,
    pub padding_x: f32,
    pub font_size: f32,
}

impl ControlMetrics {
    const fn new(height: f32, padding_x: f32, font_size: f32) -> Self {
        Self {
            height,
            padding_x,
            font_size,
        }
    }
}

impl ControlSize {
    pub const fn button_metrics(self) -> ControlMetrics {
        match self {
            Self::Small => ControlMetrics::new(24., 8., 14.),
            Self::Large => ControlMetrics::new(32., 12., 16.),
            Self::XSmall | Self::Medium => self.field_metrics(),
        }
    }

    pub const fn field_metrics(self) -> ControlMetrics {
        match self {
            Self::XSmall => ControlMetrics::new(20., 4., 12.),
            Self::Small => ControlMetrics::new(24., 8., 13.),
            Self::Medium => ControlMetrics::new(32., 10., 14.),
            Self::Large => ControlMetrics::new(36., 14., 16.),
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
            muted: 0x646464,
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
            disabled: 0x707070,
            disabled_surface: 0xe8e8e8,
            danger: 0xb91c1c,
            danger_surface: 0xfcdada,
            danger_hover: 0xfac7c7,
            on_danger: 0xaa1c1c,
            ring_color: 0x737373,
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
            muted: 0xaeaeae,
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
            disabled: 0x999999,
            disabled_surface: 0x2b2b2b,
            danger: 0xf87171,
            danger_surface: 0x3a1f1f,
            danger_hover: 0x522929,
            on_danger: 0xff8484,
            ring_color: 0x939393,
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

use rui::Appearance;
pub(crate) fn metrics() -> Appearance {
    let t = Theme::current();
    Appearance {
        height: Some(32.),
        font_size: Some(14.),
        radius: Some(t.radius),
        ..Default::default()
    }
}
pub(crate) fn panel() -> Appearance {
    let t = Theme::current();
    Appearance {
        fill: Some(t.panel),
        ink: Some(t.ink),
        radius: Some(t.radius_lg),
        ..Default::default()
    }
}
pub(crate) fn ink() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.ink),
        ..Default::default()
    }
}
pub(crate) fn muted() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.muted),
        ..Default::default()
    }
}
pub(crate) fn error() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.danger),
        ..Default::default()
    }
}
impl Theme {
    pub(crate) fn interactive(&self, disabled: bool) -> Appearance {
        Appearance {
            pointer: !disabled,
            inert: disabled,
            ink: Some(if disabled { self.disabled } else { self.ink }),
            ring: (!disabled).then_some(self.ring_color),
            focus_visible_only: true,
            ..Default::default()
        }
    }

    pub(crate) fn option(&self, disabled: bool) -> Appearance {
        Appearance {
            radius: Some(self.radius),
            hover_fill: (!disabled).then_some(self.subtle),
            font_size: Some(14.),
            ..self.interactive(disabled)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_metrics_preserve_the_public_size_scale() {
        use ControlSize::*;
        for (size, button, field) in [
            (XSmall, [20., 4., 12.], [20., 4., 12.]),
            (Small, [24., 8., 14.], [24., 8., 13.]),
            (Medium, [32., 10., 14.], [32., 10., 14.]),
            (Large, [32., 12., 16.], [36., 14., 16.]),
        ] {
            let values = |m: ControlMetrics| [m.height, m.padding_x, m.font_size];
            assert_eq!(values(size.button_metrics()), button);
            assert_eq!(values(size.field_metrics()), field);
        }
    }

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
