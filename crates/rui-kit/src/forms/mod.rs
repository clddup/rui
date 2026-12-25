use crate::Theme;

pub(crate) fn field_class(disabled: bool, invalid: bool) -> &'static str {
    if disabled {
        "kit-inert"
    } else if invalid {
        "kit-invalid"
    } else {
        "kit-field"
    }
}

pub(crate) fn placeholder_color(disabled: bool) -> u32 {
    let theme = Theme::current();
    if disabled {
        theme.disabled
    } else {
        theme.muted
    }
}

use rui::Appearance;
pub(crate) fn field() -> Appearance {
    let t = Theme::current();
    Appearance {
        fill: Some(t.surface),
        ink: Some(t.ink),
        edge: Some(t.input_border),
        ring: Some(t.ring_color),
        focus_edge: Some(t.ring_color),
        hover_edge: Some(t.ring_color),
        ..Default::default()
    }
}
pub(crate) fn invalid() -> Appearance {
    let t = Theme::current();
    Appearance {
        fill: Some(t.surface),
        ink: Some(t.ink),
        edge: Some(t.danger),
        ring: Some(t.ring_color),
        ..Default::default()
    }
}
pub(crate) fn inert() -> Appearance {
    let t = Theme::current();
    Appearance {
        fill: Some(t.disabled_surface),
        ink: Some(t.disabled),
        edge: Some(t.outline),
        inert: true,
        ..Default::default()
    }
}
