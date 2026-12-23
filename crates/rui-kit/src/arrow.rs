//! Decorative arrows. The owning control supplies the hit target and accessible name.
use crate::Theme;
use rui::native::gpui::{Svg, Transformation, prelude::*, px, radians, rgb, svg};
use std::f32::consts::{FRAC_PI_2, PI};

// Share a centered 12px coordinate system rather than relying on font baselines.
macro_rules! mark {
    ($path:literal) => {
        concat!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 12 12"><path d=""#,
            $path,
            r#"" fill="none" stroke="black" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
        ).as_bytes()
    };
}

pub(crate) enum Arrow {
    Left,
    Right,
    Down,
    DoubleLeft,
    DoubleRight,
    Ascending,
    Descending,
    Unsorted,
}

impl Arrow {
    pub(crate) fn render(self, color: u32) -> Svg {
        const SINGLE: &[u8] = mark!("M4 2L8 6L4 10");
        const DOUBLE: &[u8] = mark!("M1.5 2L5.5 6L1.5 10M6.5 2L10.5 6L6.5 10");
        const SORT: &[u8] = mark!("M6 1.5V10.5M2.5 5L6 1.5L9.5 5");
        const BOTH: &[u8] = mark!("M6 1.5V10.5M3.5 4L6 1.5L8.5 4M3.5 8L6 10.5L8.5 8");
        let (mark, angle) = match self {
            Self::Right => (SINGLE, 0.),
            Self::Left => (SINGLE, PI),
            Self::Down => (SINGLE, FRAC_PI_2),
            Self::DoubleRight => (DOUBLE, 0.),
            Self::DoubleLeft => (DOUBLE, PI),
            Self::Ascending => (SORT, 0.),
            Self::Descending => (SORT, PI),
            Self::Unsorted => (BOTH, 0.),
        };
        svg()
            .data(mark)
            .size(px(12.))
            .flex_none()
            .text_color(rgb(color))
            .when(angle != 0., |icon| {
                icon.with_transformation(Transformation::rotate(radians(angle)))
            })
    }

    pub(crate) fn control(self, disabled: bool) -> Svg {
        let colors = Theme::current();
        self.render(if disabled {
            colors.disabled
        } else {
            colors.ink
        })
    }
}
