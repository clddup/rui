//! Value-only appearance for reusable template utilities. Cannot install
//! arbitrary event handlers, inspect the window or construct child nodes.
use gpui::{Div, InteractiveElement, Styled, prelude::FluentBuilder as _, px, relative, rgb};

#[derive(Default, Clone, Copy)]
pub struct Appearance {
    pub ink: Option<u32>,
    pub fill: Option<u32>,
    pub edge: Option<u32>,
    pub hover_fill: Option<u32>,
    pub hover_ink: Option<u32>,
    pub hover_edge: Option<u32>,
    pub focus_edge: Option<u32>,
    pub ring: Option<u32>,
    pub focus_visible_only: bool,
    pub radius: Option<f32>,
    pub height: Option<f32>,
    pub width: Option<f32>,
    pub padding_left: Option<f32>,
    pub offset_fraction: Option<f32>,
    pub font_size: Option<f32>,
    pub line_height: Option<f32>,
    pub fraction: Option<f32>,
    pub opacity: Option<f32>,
    pub tint_alpha: Option<f32>,
    pub pointer: bool,
    pub inert: bool,
    pub underline: bool,
}

impl Appearance {
    #[doc(hidden)]
    pub fn apply(self, node: Div) -> Div {
        let tint = |color| {
            let mut c = rgb(color);
            c.a = self.tint_alpha.unwrap_or(1.).clamp(0., 1.);
            c
        };
        node.when_some(self.ink, |n, c| n.text_color(rgb(c)))
            .when_some(self.fill, |n, c| n.bg(tint(c)))
            .when_some(self.edge, |n, c| n.border_1().border_color(tint(c)))
            .when_some(self.radius, |n, r| n.rounded(px(r)))
            .when_some(self.padding_left, |n, x| n.pl(px(x)))
            .when_some(self.width, |n, w| n.w(px(w)).flex_shrink_0())
            .when_some(self.offset_fraction, |n, x| n.left(relative(x)))
            .when_some(self.height, |n, h| n.h(px(h)).flex_shrink_0())
            .when_some(self.font_size, |n, s| n.text_size(px(s)))
            .when_some(self.line_height, |n, s| n.line_height(relative(s)))
            .when_some(self.fraction, |n, s| n.w(relative(s.clamp(0., 1.))))
            .when_some(self.opacity, |n, s| n.opacity(s.clamp(0., 1.)))
            .when(self.underline, |n| n.underline())
            .when(self.pointer, |n| n.cursor_pointer())
            .when(self.inert, |n| n.cursor_not_allowed())
            .when_some(self.ring, |n, c| {
                if self.focus_visible_only {
                    n.focus_visible(|s| crate::primitives::ring(s, c))
                } else {
                    n.focus(|s| crate::primitives::ring(s, c))
                }
            })
            .when_some(self.focus_edge, |n, c| n.focus(|s| s.border_color(rgb(c))))
            .when(
                self.hover_fill.is_some() || self.hover_ink.is_some() || self.hover_edge.is_some(),
                |n| {
                    n.hover(|mut s| {
                        if let Some(c) = self.hover_fill {
                            s = s.bg(rgb(c));
                        }
                        if let Some(c) = self.hover_ink {
                            s = s.text_color(rgb(c));
                        }
                        if let Some(c) = self.hover_edge {
                            s = s.border_color(rgb(c));
                        }
                        s
                    })
                },
            )
    }
}
