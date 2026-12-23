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
mod setters;
pub use motion::{Animation, Curve, Motion, Step, Target};

style_enum! {
    Declaration {
        Motion(rule: Motion),
        CursorPointer, CursorDefault, CursorText, CursorNotAllowed, Opacity(value: f32),
        Hover(paint: Paint), Active(paint: Paint), FocusVisible(paint: Paint), Disabled(paint: Paint),
        Block, Hidden, Flex, FlexRow, FlexRowReverse, FlexCol, FlexColReverse,
        Grid, GridCols(count: u16), GridRows(count: u16),
        ColSpan(count: u16), ColSpanFull, RowSpan(count: u16), RowSpanFull,
        ColStart(line: i16), ColEnd(line: i16), RowStart(line: i16), RowEnd(line: i16),
        ColStartAuto, ColEndAuto, RowStartAuto, RowEndAuto,
        PositionRelative, PositionAbsolute, Inset(value: Length),
        Top(value: Length), Right(value: Length), Bottom(value: Length), Left(value: Length),
        OverflowHidden, OverflowXHidden, OverflowYHidden,
        Truncate, TextEllipsis, TextEllipsisStart, TextEllipsisMiddle, LineClamp(lines: u16),
        WhitespaceNormal, WhitespaceNowrap, TextLeft, TextCenter, TextRight,
        ShadowNone, Shadow2Xs, ShadowXs, ShadowSm, ShadowMd, ShadowLg, ShadowXl, Shadow2Xl,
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

// Keep exact spellings and editor completions together. Parameterized classes
// are parsed separately; the editor only suggests examples of those.
macro_rules! fixed_classes {
    ($($token:literal => $variant:ident $(($arg:expr))?),* $(,)?) => {
        pub const FIXED_CLASSES: &[&str] = &[$($token),*];

        fn fixed(token: &str) -> Option<Declaration> {
            Some(match token {
                $($token => Declaration::$variant $(($arg))?,)*
                _ => return None,
            })
        }
    };
}

fixed_classes! {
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
    "grid" => Grid,
    "col-span-full" => ColSpanFull,
    "row-span-full" => RowSpanFull,
    "col-start-auto" => ColStartAuto,
    "col-end-auto" => ColEndAuto,
    "row-start-auto" => RowStartAuto,
    "row-end-auto" => RowEndAuto,
    "relative" => PositionRelative,
    "absolute" => PositionAbsolute,
    "overflow-hidden" => OverflowHidden,
    "overflow-x-hidden" => OverflowXHidden,
    "overflow-y-hidden" => OverflowYHidden,
    "truncate" => Truncate,
    "text-ellipsis" => TextEllipsis,
    "text-ellipsis-start" => TextEllipsisStart,
    "text-ellipsis-middle" => TextEllipsisMiddle,
    "whitespace-normal" => WhitespaceNormal,
    "whitespace-nowrap" => WhitespaceNowrap,
    "text-left" => TextLeft,
    "text-center" => TextCenter,
    "text-right" => TextRight,
    "shadow-none" => ShadowNone,
    "shadow-2xs" => Shadow2Xs,
    "shadow-xs" => ShadowXs,
    "shadow-sm" => ShadowSm,
    "shadow-md" => ShadowMd,
    "shadow-lg" => ShadowLg,
    "shadow-xl" => ShadowXl,
    "shadow-2xl" => Shadow2Xl,
}

fn base(token: &str) -> Result<Declaration, String> {
    if let Some(rule) = fixed(token) {
        return Ok(rule);
    }
    if motion::recognized(token) {
        return motion::parse(token).map(Declaration::Motion);
    }
    // Split before a bracketed value so a minus sign inside it stays intact.
    let pair = token
        .split_once("-[")
        .map(|(key, _)| (key, &token[key.len() + 1..]))
        .or_else(|| token.rsplit_once('-'));
    pair.and_then(|(property, value)| utility(property, value))
        .ok_or_else(|| format!("unsupported class: {token}"))
}

// Bound implicit as well as explicit grid growth. N tracks have N+1 lines.
const MAX_TRACKS: u16 = 1024;

fn count(value: &str, max: u16) -> Option<u16> {
    if !digits(value) {
        return None;
    }
    value.parse().ok().filter(|n| (1..=max).contains(n))
}

fn grid_line(value: &str) -> Option<i16> {
    count(value, MAX_TRACKS + 1)?.try_into().ok()
}

fn utility(property: &str, value: &str) -> Option<Declaration> {
    use Declaration::*;
    Some(match property {
        "grid-cols" => GridCols(count(value, MAX_TRACKS)?),
        "grid-rows" => GridRows(count(value, MAX_TRACKS)?),
        "col-span" => ColSpan(count(value, MAX_TRACKS)?),
        "row-span" => RowSpan(count(value, MAX_TRACKS)?),
        "col-start" => ColStart(grid_line(value)?),
        "col-end" => ColEnd(grid_line(value)?),
        "row-start" => RowStart(grid_line(value)?),
        "row-end" => RowEnd(grid_line(value)?),
        "line-clamp" => LineClamp(count(value, u16::MAX)?),
        "inset" | "-inset" => Inset(offset(property, value)?),
        "top" | "-top" => Top(offset(property, value)?),
        "right" | "-right" => Right(offset(property, value)?),
        "bottom" | "-bottom" => Bottom(offset(property, value)?),
        "left" | "-left" => Left(offset(property, value)?),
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
                    $($(Self::$variant => if inline_properties!(@valid $field, value) {
                        Ok(Declaration::$variant($field))
                    } else { invalid($name) },)+)+
                }
            }
        }
    };
    (@valid signed, $v:expr) => { $v.is_finite() };
    (@valid $unit:ident, $v:expr) => { $v.is_finite() && $v >= 0. };
    (@unit px, $v:expr) => { Absolute::Px($v) };
    (@unit length, $v:expr) => { Length::Absolute(Absolute::Px($v)) };
    (@unit signed, $v:expr) => { Length::Absolute(Absolute::Px($v)) };
}

inline_properties! {
    signed => {
        "inset": Inset, "top": Top, "right": Right, "bottom": Bottom, "left": Left,
    },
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
    explicit_unit(value.strip_prefix('[')?.strip_suffix(']')?)
}

fn explicit_unit(unit: &str) -> Option<Absolute> {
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

// Negative lengths are only valid for offsets, never for sizes or padding.
fn offset(property: &str, value: &str) -> Option<Length> {
    let magnitude = if property.starts_with('-') {
        dimension(value)?
    } else if let Some(unit) = value.strip_prefix("[-").and_then(|s| s.strip_suffix(']')) {
        match unit.strip_suffix('%') {
            Some(n) => Length::Relative(decimal(n)? / 100.),
            None => Length::Absolute(explicit_unit(unit)?),
        }
    } else {
        return dimension(value);
    };
    Some(match magnitude {
        Length::Relative(n) => Length::Relative(-n),
        Length::Absolute(Absolute::Px(n)) => Length::Absolute(Absolute::Px(-n)),
        Length::Absolute(Absolute::Rem(n)) => Length::Absolute(Absolute::Rem(-n)),
        Length::Auto => return None,
    })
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
