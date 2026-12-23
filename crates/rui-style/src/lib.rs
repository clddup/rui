//! Backend-independent utility rules shared by the compiler and runtime.

#[cfg(test)]
mod tests;

// Generate the constructor expression alongside each enum, so adding a variant
// cannot leave the static path with a different representation.
macro_rules! style_enum {
    ($name:ident { $($variant:ident $(($($field:ident: $ty:ty),+))?),* $(,)? }) => {
        #[derive(Copy, Clone, Debug, PartialEq)]
        pub enum $name {
            $($variant $(($($ty),+))?),*
        }

        #[cfg(feature = "codegen")]
        impl quote::ToTokens for $name {
            fn to_tokens(&self, tokens: &mut proc_macro2::TokenStream) {
                match self {
                    $(Self::$variant $(($($field),+))? => tokens.extend(quote::quote!(
                        ::rui::__private::style::$name::$variant $(($(#$field),+))?
                    )),)*
                }
            }
        }
    };
}

style_enum! {
    Absolute { Px(value: f32), Rem(value: f32) }
}

style_enum! {
    Length { Absolute(value: Absolute), Relative(fraction: f32), Auto }
}

// A state can change paint, never geometry or input behavior.
style_enum! {
    Paint { Background(rgb: u32), TextColor(rgb: u32), BorderColor(rgb: u32), Opacity(value: f32) }
}

mod motion;
pub use motion::{Animation, Curve, Motion, Step, Target};

style_enum! {
    Declaration {
        Motion(rule: Motion),
        CursorPointer, CursorDefault, CursorText, CursorNotAllowed, Opacity(value: f32),
        Hover(paint: Paint), Active(paint: Paint), FocusVisible(paint: Paint), Disabled(paint: Paint),
        Block, Hidden, Flex, FlexRow, FlexRowReverse, FlexCol, FlexColReverse,
        FlexWrap, FlexWrapReverse, FlexNowrap, FlexAuto, FlexInitial, FlexNone,
        FlexFactor(value: f32), Grow(value: f32), Shrink(value: f32),
        ItemsStart, ItemsEnd, ItemsCenter, ItemsStretch, ItemsBaseline,
        JustifyStart, JustifyEnd, JustifyCenter, JustifyBetween, JustifyAround, JustifyEvenly,
        Padding(value: Absolute), PaddingX(value: Absolute), PaddingY(value: Absolute),
        PaddingTop(value: Absolute), PaddingRight(value: Absolute),
        PaddingBottom(value: Absolute), PaddingLeft(value: Absolute),
        Margin(value: Length), MarginX(value: Length), MarginY(value: Length),
        MarginTop(value: Length), MarginRight(value: Length),
        MarginBottom(value: Length), MarginLeft(value: Length),
        Gap(value: Absolute), GapX(value: Absolute), GapY(value: Absolute),
        Size(value: Length), Width(value: Length), Height(value: Length),
        MinSize(value: Length), MinWidth(value: Length), MinHeight(value: Length),
        MaxSize(value: Length), MaxWidth(value: Length), MaxHeight(value: Length),
        Radius(value: Absolute), RadiusTop(value: Absolute), RadiusRight(value: Absolute),
        RadiusBottom(value: Absolute), RadiusLeft(value: Absolute),
        RadiusTopLeft(value: Absolute), RadiusTopRight(value: Absolute),
        RadiusBottomLeft(value: Absolute), RadiusBottomRight(value: Absolute),
        FontSize(value: Absolute), FontWeight(weight: u16),
        BorderWidth(value: Absolute), BorderColor(rgb: u32),
        Background(rgb: u32), TextColor(rgb: u32),
    }
}

impl Declaration {
    pub fn is_button_state(self) -> bool {
        matches!(
            self,
            Self::Hover(_) | Self::Active(_) | Self::FocusVisible(_) | Self::Disabled(_)
        )
    }

    pub fn check_target(self, button: bool) -> Result<Self, String> {
        if !button && self.is_button_state() {
            Err("state classes require a built-in <button>".into())
        } else {
            Ok(self)
        }
    }
}

/// Parse one utility, without splitting, reordering, or merging adjacent rules.
pub fn parse(token: &str) -> Result<Declaration, String> {
    use Declaration::*;
    if let Some((state, value)) = token.split_once(':') {
        let paint = match base(value) {
            Ok(Background(n)) => Paint::Background(n),
            Ok(TextColor(n)) => Paint::TextColor(n),
            Ok(BorderColor(n)) => Paint::BorderColor(n),
            Ok(Opacity(n)) => Paint::Opacity(n),
            _ => {
                return Err(format!(
                    "unsupported state class: {token}; use a color or opacity"
                ));
            }
        };
        return match state {
            "hover" => Ok(Hover(paint)),
            "active" => Ok(Active(paint)),
            "focus-visible" => Ok(FocusVisible(paint)),
            "disabled" => Ok(Disabled(paint)),
            _ => Err(format!("unknown button state: {state}")),
        };
    }
    base(token)
}

fn base(token: &str) -> Result<Declaration, String> {
    use Declaration::*;
    let declaration = match token {
        "cursor-pointer" => CursorPointer,
        "cursor-default" => CursorDefault,
        "cursor-text" => CursorText,
        "cursor-not-allowed" => CursorNotAllowed,
        "block" => Block,
        "hidden" => Hidden,
        "flex" => Flex,
        "flex-row" => FlexRow,
        "flex-row-reverse" => FlexRowReverse,
        "flex-col" => FlexCol,
        "flex-col-reverse" => FlexColReverse,
        "flex-wrap" => FlexWrap,
        "flex-wrap-reverse" => FlexWrapReverse,
        "flex-nowrap" => FlexNowrap,
        "flex-auto" => FlexAuto,
        "flex-initial" => FlexInitial,
        "flex-none" => FlexNone,
        "grow" => Grow(1.),
        "shrink" => Shrink(1.),
        "items-start" => ItemsStart,
        "items-end" => ItemsEnd,
        "items-center" => ItemsCenter,
        "items-stretch" => ItemsStretch,
        "items-baseline" => ItemsBaseline,
        "justify-start" => JustifyStart,
        "justify-end" => JustifyEnd,
        "justify-center" => JustifyCenter,
        "justify-between" => JustifyBetween,
        "justify-around" => JustifyAround,
        "justify-evenly" => JustifyEvenly,
        "border" => BorderWidth(Absolute::Px(1.)),
        "rounded" => Radius(Absolute::Rem(0.25)),
        _ if motion::recognized(token) => Motion(motion::parse(token)?),
        _ => token
            .rsplit_once('-')
            .and_then(|(property, value)| utility(property, value))
            .ok_or_else(|| format!("unsupported class: {token}"))?,
    };
    Ok(declaration)
}

fn utility(property: &str, value: &str) -> Option<Declaration> {
    use Declaration::*;
    Some(match property {
        "opacity" => Opacity(decimal(value).filter(|n| *n <= 100.)? / 100.),
        "flex" => FlexFactor(decimal(value)?),
        "grow" => Grow(decimal(value)?),
        "shrink" => Shrink(decimal(value)?),
        "p" => Padding(spacing(value)?),
        "px" => PaddingX(spacing(value)?),
        "py" => PaddingY(spacing(value)?),
        "pt" => PaddingTop(spacing(value)?),
        "pr" => PaddingRight(spacing(value)?),
        "pb" => PaddingBottom(spacing(value)?),
        "pl" => PaddingLeft(spacing(value)?),
        "m" => Margin(auto_or_spacing(value)?),
        "mx" => MarginX(auto_or_spacing(value)?),
        "my" => MarginY(auto_or_spacing(value)?),
        "mt" => MarginTop(auto_or_spacing(value)?),
        "mr" => MarginRight(auto_or_spacing(value)?),
        "mb" => MarginBottom(auto_or_spacing(value)?),
        "ml" => MarginLeft(auto_or_spacing(value)?),
        "gap" => Gap(spacing(value)?),
        "gap-x" => GapX(spacing(value)?),
        "gap-y" => GapY(spacing(value)?),
        "size" => Size(dimension(value)?),
        "w" => Width(dimension(value)?),
        "h" => Height(dimension(value)?),
        "min-size" => MinSize(dimension(value)?),
        "min-w" => MinWidth(dimension(value)?),
        "min-h" => MinHeight(dimension(value)?),
        "max-size" => MaxSize(dimension(value)?),
        "max-w" => MaxWidth(dimension(value)?),
        "max-h" => MaxHeight(dimension(value)?),
        "border" if value.starts_with("[#") => BorderColor(rgb(value)?),
        "border" => BorderWidth(absolute(value)?),
        "rounded" => Radius(radius(value)?),
        "rounded-t" => RadiusTop(radius(value)?),
        "rounded-r" => RadiusRight(radius(value)?),
        "rounded-b" => RadiusBottom(radius(value)?),
        "rounded-l" => RadiusLeft(radius(value)?),
        "rounded-tl" => RadiusTopLeft(radius(value)?),
        "rounded-tr" => RadiusTopRight(radius(value)?),
        "rounded-bl" => RadiusBottomLeft(radius(value)?),
        "rounded-br" => RadiusBottomRight(radius(value)?),
        "font" => FontWeight(weight(value)?),
        "bg" => Background(rgb(value)?),
        "text" if value.starts_with("[#") => TextColor(rgb(value)?),
        "text" => FontSize(font_size(value)?),
        _ => return None,
    })
}

// Keep the accepted names, typed keys, and declaration constructors in sync.
macro_rules! inline_properties {
    ($($field:ident => { $($name:literal: $variant:ident),+ $(,)? }),+ $(,)?) => {
        style_enum! { InlineProperty { TranslateX, TranslateY, Opacity, $($($variant,)+)+ } }

        impl InlineProperty {
            pub fn parse(name: &str) -> Result<Self, String> {
                match name {
                    "translate_x" => Ok(Self::TranslateX),
                    "translate_y" => Ok(Self::TranslateY),
                    "opacity" => Ok(Self::Opacity),
                    $($($name => Ok(Self::$variant),)+)+
                    _ => Err(format!("unsupported style property: {name}")),
                }
            }

            /// Inline lengths are logical pixels, never spacing-scale indices.
            pub fn declaration(self, value: f32) -> Result<Declaration, String> {
                $(let $field = inline_properties!(@unit $field, value);)+
                let invalid = |name: &str| Err(format!("invalid value for {name}: {value}"));
                match self {
                    Self::TranslateX if value.is_finite() => Ok(Declaration::Motion(Motion::TranslateX(value))),
                    Self::TranslateY if value.is_finite() => Ok(Declaration::Motion(Motion::TranslateY(value))),
                    Self::Opacity if (0.0..=1.0).contains(&value) => Ok(Declaration::Opacity(value)),
                    Self::TranslateX => invalid("translate_x"),
                    Self::TranslateY => invalid("translate_y"),
                    Self::Opacity => invalid("opacity"),
                    $($(Self::$variant => if value.is_finite() && value >= 0. { Ok(Declaration::$variant($field)) } else { invalid($name) },)+)+
                }
            }
        }
    };
    (@unit px, $v:expr) => { Absolute::Px($v) };
    (@unit length, $v:expr) => { Length::Absolute(Absolute::Px($v)) };
}

inline_properties! {
    length => {
        "width": Width, "height": Height, "size": Size,
        "min_width": MinWidth, "min_height": MinHeight,
        "max_width": MaxWidth, "max_height": MaxHeight,
        "margin": Margin, "margin_x": MarginX, "margin_y": MarginY,
        "margin_top": MarginTop, "margin_right": MarginRight,
        "margin_bottom": MarginBottom, "margin_left": MarginLeft,
    },
    px => {
        "border_width": BorderWidth, "border_radius": Radius, "font_size": FontSize,
        "gap": Gap, "gap_x": GapX, "gap_y": GapY,
        "padding": Padding, "padding_x": PaddingX, "padding_y": PaddingY,
        "padding_top": PaddingTop, "padding_right": PaddingRight,
        "padding_bottom": PaddingBottom, "padding_left": PaddingLeft,
    },
}

// Color expressions stay u32 throughout lowering. Do not route them through
// the numeric pixel conversion used by inline lengths.
style_enum! { InlineColor { Background, TextColor, BorderColor } }

impl InlineColor {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "background_color" => Some(Self::Background),
            "text_color" => Some(Self::TextColor),
            "border_color" => Some(Self::BorderColor),
            _ => None,
        }
    }

    pub fn declaration(self, rgb: u32) -> Result<Declaration, String> {
        if rgb > 0xffffff {
            return Err(format!("expected 0xRRGGBB, got {rgb:#x}"));
        }
        Ok(match self {
            Self::Background => Declaration::Background(rgb),
            Self::TextColor => Declaration::TextColor(rgb),
            Self::BorderColor => Declaration::BorderColor(rgb),
        })
    }
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

// Rust's float parser alone would accept signs, exponents, NaN and infinity.
fn decimal(s: &str) -> Option<f32> {
    let valid = match s.split_once('.') {
        Some((whole, fraction)) => digits(whole) && digits(fraction),
        None => digits(s),
    };
    if !valid {
        return None;
    }
    s.parse::<f32>().ok().filter(|n| n.is_finite())
}

fn explicit(value: &str) -> Option<Absolute> {
    let unit = value.strip_prefix('[')?.strip_suffix(']')?;
    if let Some(n) = unit.strip_suffix("px") {
        Some(Absolute::Px(decimal(n)?))
    } else {
        Some(Absolute::Rem(decimal(unit.strip_suffix("rem")?)?))
    }
}

fn spacing(value: &str) -> Option<Absolute> {
    match value {
        "px" => Some(Absolute::Px(1.)),
        "0" => Some(Absolute::Px(0.)),
        _ if value.starts_with('[') => explicit(value),
        _ => Some(Absolute::Rem(decimal(value)? / 4.)),
    }
}

fn auto_or_spacing(value: &str) -> Option<Length> {
    match value {
        "auto" => Some(Length::Auto),
        _ => spacing(value).map(Length::Absolute),
    }
}

fn dimension(value: &str) -> Option<Length> {
    if value == "full" {
        return Some(Length::Relative(1.));
    }
    if let Some((a, b)) = value.split_once('/') {
        if !digits(a) || !digits(b) {
            return None;
        }
        let (a, b) = (decimal(a)?, decimal(b)?);
        return (b > 0.).then(|| Length::Relative(a / b));
    }
    if let Some(n) = value.strip_prefix('[').and_then(|v| v.strip_suffix("%]")) {
        return Some(Length::Relative(decimal(n)? / 100.));
    }
    auto_or_spacing(value)
}

fn radius(value: &str) -> Option<Absolute> {
    use Absolute::*;
    Some(match value {
        "none" => Px(0.),
        "xs" => Rem(0.125),
        "sm" => Rem(0.25),
        "md" => Rem(0.375),
        "lg" => Rem(0.5),
        "xl" => Rem(0.75),
        "2xl" => Rem(1.),
        "3xl" => Rem(1.5),
        "full" => Px(9999.),
        _ => return absolute(value),
    })
}

fn font_size(value: &str) -> Option<Absolute> {
    use Absolute::*;
    Some(match value {
        "xs" => Rem(0.75),
        "sm" => Rem(0.875),
        "base" => Rem(1.),
        "lg" => Rem(1.125),
        "xl" => Rem(1.25),
        "2xl" => Rem(1.5),
        "3xl" => Rem(1.875),
        _ => return absolute(value),
    })
}

fn absolute(value: &str) -> Option<Absolute> {
    decimal(value).map(Absolute::Px).or_else(|| explicit(value))
}

fn weight(value: &str) -> Option<u16> {
    Some(match value {
        "thin" => 100,
        "extralight" => 200,
        "light" => 300,
        "normal" => 400,
        "medium" => 500,
        "semibold" => 600,
        "bold" => 700,
        "extrabold" => 800,
        "black" => 900,
        _ if digits(value) => value.parse().ok().filter(|v| (1..=1000).contains(v))?,
        _ => return None,
    })
}

fn rgb(value: &str) -> Option<u32> {
    let hex = value.strip_prefix("[#")?.strip_suffix(']')?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}
