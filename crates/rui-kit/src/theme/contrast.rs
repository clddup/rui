use super::Theme;

/// A pair of named opaque Theme colors below Rui Kit's design target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContrastIssue {
    pub foreground: &'static str,
    pub background: &'static str,
    pub ratio: f64,
    pub minimum: f64,
}

impl Theme {
    /// Inspect common text, disabled and focus color pairs without modifying
    /// the palette. Excludes transparency, custom backgrounds and actual layout.
    /// Intended for design-time checks, not the render loop.
    pub fn contrast_issues(&self) -> Vec<ContrastIssue> {
        let mut issues = Vec::new();
        macro_rules! check {
            ($min:literal; $($fg:ident on [$($bg:ident),+]);+ $(;)?) => {
                $(
                    let foreground = luminance(self.$fg);
                    $(
                        let background = luminance(self.$bg);
                        let ratio = (foreground.max(background) + 0.05)
                            / (foreground.min(background) + 0.05);
                        if ratio < $min {
                            issues.push(ContrastIssue {
                                foreground: stringify!($fg), background: stringify!($bg),
                                ratio, minimum: $min,
                            });
                        }
                    )+
                )+
            };
        }
        check!(4.5;
            ink on [canvas, surface, panel, subtle, subtle_hover];
            muted on [surface, canvas, panel, subtle, subtle_hover];
            accent on [surface, panel, subtle];
            accent_hover on [surface, panel];
            on_accent on [accent, accent_hover];
            on_secondary on [secondary, secondary_hover, surface, panel, subtle_hover];
            danger on [surface, panel, danger_surface];
            on_danger on [danger_surface, danger_hover];
            tab_foreground on [tab_bar];
            tab_active_foreground on [tab_active];
        );
        check!(3.0;
            disabled on [surface, panel, disabled_surface, secondary, subtle];
            ring_color on [canvas, surface, panel, subtle_hover];
        );
        issues
    }
}

fn luminance(rgb: u32) -> f64 {
    let channel = |shift: u32| {
        let v = f64::from((rgb >> shift) & 255) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_contrast() {
        let issues = [Theme::light(), Theme::dark()].map(|t| t.contrast_issues());
        assert!(issues.iter().all(Vec::is_empty), "{issues:?}");
    }

    #[test]
    fn muted_header_must_also_be_legible_on_hover() {
        let t = Theme {
            muted: 0x6b6b6b,
            ..Theme::light()
        };
        let issues = t.contrast_issues();
        assert_eq!(issues.len(), 1);
        assert_eq!(
            (issues[0].foreground, issues[0].background),
            ("muted", "subtle_hover")
        );
        assert!((4.22..4.24).contains(&issues[0].ratio));
    }

    #[test]
    fn identifies_custom_tokens_without_rewriting_the_palette() {
        let t = Theme {
            on_accent: 0x171717,
            ring_color: 0xffffff,
            ..Theme::light()
        };
        let issues = t.contrast_issues();
        assert!(issues.contains(&ContrastIssue {
            foreground: "on_accent",
            background: "accent",
            ratio: 1.,
            minimum: 4.5
        }));
        assert!(
            issues.iter().any(|i| i.foreground == "ring_color"
                && i.background == "surface"
                && i.minimum == 3.)
        );
        assert_eq!(t.on_accent, t.accent);
        assert_eq!(luminance(0), 0.);
        assert_eq!(luminance(0xffffff), 1.);
    }
}
