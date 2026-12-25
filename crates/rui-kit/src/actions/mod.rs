use crate::Theme;
use rui::Appearance;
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

pub(crate) fn frame() -> Appearance {
    let t = Theme::current();
    Appearance {
        line_height: Some(1.25),
        ring: Some(t.ring_color),
        focus_visible_only: true,
        ..Default::default()
    }
}
pub(crate) fn default() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.ink),
        fill: Some(t.surface),
        edge: Some(t.input_border),
        pointer: true,
        hover_fill: Some(t.subtle),
        ..Default::default()
    }
}
pub(crate) fn primary() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.on_accent),
        fill: Some(t.accent),
        pointer: true,
        hover_fill: Some(t.accent_hover),
        ..Default::default()
    }
}
pub(crate) fn secondary() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.on_secondary),
        fill: Some(t.secondary),
        pointer: true,
        hover_fill: Some(t.secondary_hover),
        ..Default::default()
    }
}
pub(crate) fn quiet() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.ink),
        fill: Some(t.subtle),
        pointer: true,
        hover_fill: Some(t.subtle_hover),
        ..Default::default()
    }
}
pub(crate) fn ghost() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.on_secondary),
        pointer: true,
        hover_fill: Some(t.subtle_hover),
        ..Default::default()
    }
}
pub(crate) fn link() -> Appearance {
    Appearance {
        underline: true,
        ..text()
    }
}
pub(crate) fn text() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.accent),
        pointer: true,
        hover_ink: Some(t.accent_hover),
        ..Default::default()
    }
}
pub(crate) fn danger() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.on_danger),
        fill: Some(t.danger_surface),
        pointer: true,
        hover_fill: Some(t.danger_hover),
        ..Default::default()
    }
}
pub(crate) fn disabled() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.disabled),
        inert: true,
        ..Default::default()
    }
}
pub(crate) fn faded_frame() -> Appearance {
    let t = Theme::current();
    Appearance {
        edge: Some(t.input_border),
        fill: Some(t.surface),
        tint_alpha: Some(0.5),
        ..Default::default()
    }
}
pub(crate) fn faded_primary() -> Appearance {
    let t = Theme::current();
    Appearance {
        fill: Some(t.accent),
        tint_alpha: Some(0.15),
        ..Default::default()
    }
}
pub(crate) fn faded_secondary() -> Appearance {
    let t = Theme::current();
    Appearance {
        fill: Some(t.secondary),
        ..Default::default()
    }
}
pub(crate) fn faded_danger() -> Appearance {
    let t = Theme::current();
    Appearance {
        fill: Some(t.danger_surface),
        tint_alpha: Some(0.15),
        ..Default::default()
    }
}
pub(crate) fn faded_quiet() -> Appearance {
    let t = Theme::current();
    Appearance {
        fill: Some(t.disabled_surface),
        ..Default::default()
    }
}
pub(crate) fn disabled_outline() -> Appearance {
    let t = Theme::current();
    Appearance {
        edge: Some(t.edge),
        ..disabled()
    }
}
pub(crate) fn outline() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.accent),
        pointer: true,
        hover_fill: Some(t.subtle),
        edge: Some(t.accent),
        ..Default::default()
    }
}
pub(crate) fn danger_outline() -> Appearance {
    let t = Theme::current();
    Appearance {
        ink: Some(t.danger),
        pointer: true,
        hover_fill: Some(t.danger_surface),
        edge: Some(t.danger),
        ..Default::default()
    }
}
pub(crate) fn concealed() -> Appearance {
    Appearance {
        opacity: Some(0.),
        ..Default::default()
    }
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
