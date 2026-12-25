//! Built-in Rui icons or an application-provided SVG.
use crate::Theme;
use rui::native::{
    Scope, View,
    gpui::{canvas, prelude::*, px, rgb},
};

/// Include this notice when distributing the built-in icons.
pub const LICENSE: &str = include_str!("../LICENSE-Lucide");

// Each macro expansion emits only one byte literal. There is intentionally
// no runtime map of names to drawings, even in debug builds.
macro_rules! catalog {
    ($($key:tt => $svg:literal,)*) => {
        #[doc(hidden)]
        #[macro_export]
        macro_rules! __rui_kit_svg {
            $(($key) => { $svg };)*
            ($unknown:literal) => {
                compile_error!(concat!("unknown Rui Kit icon: ", $unknown, "; expected e.g. rui:search"))
            };
        }
    };
}
include!("lucide.rs");

pub type Props = rui::Icon::Props;
#[doc(hidden)]
pub use crate::__rui_kit_icon_props as Props;

// The imported component ABI emits string literals as `"…".into()`.
// Read that token sequence before matching other fields as opaque expressions.
// Both sources occupy the same required builder slot, enforcing exactly one.
#[doc(hidden)]
#[macro_export]
macro_rules! __rui_kit_icon_props {
    (@path $key:tt) => { concat!("lucide-1.96.0:", $key) };
    ($ty:ident { $($fields:tt)* }) => {
        $crate::__rui_kit_icon_props!(@build [$ty::builder()] [] $($fields)*)
    };
    (@build [$builder:expr] []) => {
        compile_error!("Icon requires name or path")
    };
    (@build [$builder:expr] [$data:expr]) => {
        $crate::Icon::Input($builder.finish_props(), $data)
    };
    (@build [$builder:expr] [$data:expr] name: $($rest:tt)*) => {
        compile_error!("Icon accepts only one source: name or path")
    };
    (@build [$builder:expr] [$data:expr] path: $($rest:tt)*) => {
        compile_error!("Icon accepts only one source: name or path")
    };
    (@build [$builder:expr] [] path: $value:expr $(, $($rest:tt)*)?) => {
        $crate::__rui_kit_icon_props!(@build [$builder.path($value)]
            [::core::option::Option::None] $($($rest)*)?)
    };
    (@build [$builder:expr] [] name: $key:tt . into () $(, $($rest:tt)*)?) => {
        $crate::__rui_kit_icon_props!(@build
            [$builder.path($crate::__rui_kit_icon_props!(@path $key).into())]
            [::core::option::Option::Some($crate::__rui_kit_svg!($key))]
            $($($rest)*)?)
    };
    (@build [$builder:expr] [] name: $value:expr $(, $($rest:tt)*)?) => {
        compile_error!("Icon name must be a literal like \"rui:search\"; use path for application SVGs")
    };
    (@build [$builder:expr] [$($data:expr)?] $field:ident: $value:expr $(, $($rest:tt)*)?) => {
        $crate::__rui_kit_icon_props!(@build [$builder.$field($value)] [$($data)?] $($($rest)*)?)
    };
}

// Decorations belong to the control's hit target and accessibility node.
// Use the same atlas keys as <Icon>, without copying or hashing SVGs per row.
pub(crate) struct Glyph {
    path: &'static str,
    data: &'static [u8],
}

macro_rules! glyphs {
    ($($(#[$attr:meta])* $name:ident => $key:tt,)*) => {
        impl Glyph {
            $(
                $(#[$attr])*
                pub(crate) const $name: Self = Self {
                    path: concat!("svg:", __rui_kit_icon_props!(@path $key)),
                    data: __rui_kit_svg!($key),
                };
            )*
        }

        #[test]
        fn control_icons_render_without_application_assets() {
            let renderer = gpui::SvgRenderer::new(std::sync::Arc::new(rui::Assets::default()));
            for icon in [$(Glyph::$name),*] {
                let image = renderer.render_single_frame(icon.data, 1.).expect(icon.path);
                assert!(image.as_bytes(0).unwrap().chunks_exact(4).any(|p| p[3] != 0), "empty {}", icon.path);
            }
        }
    };
}

glyphs! {
    LEFT => "rui:chevron-left",
    RIGHT => "rui:chevron-right",
    DOWN => "rui:chevron-down",
    DOUBLE_LEFT => "rui:chevrons-left",
    DOUBLE_RIGHT => "rui:chevrons-right",
    ASCENDING => "rui:arrow-up",
    DESCENDING => "rui:arrow-down",
    UNSORTED => "rui:arrow-up-down",
    CHECK => "rui:check",
    MINUS => "rui:minus",
    PLUS => "rui:plus",
    CLOSE => "rui:x",
    ELLIPSIS => "rui:ellipsis",
    #[cfg(any(windows, test))]
    MAXIMIZE => "rui:square",
    #[cfg(any(windows, test))]
    RESTORE => "rui:copy",
}

impl Glyph {
    fn paint(self, slot: f32, size: f32, color: Option<u32>) -> impl IntoElement {
        canvas(
            |_, _, _| (),
            move |bounds, (), window, cx| {
                let tint = color
                    .map(|c| rgb(c).into())
                    .unwrap_or_else(|| window.text_style().color);
                let _ = window.paint_svg(
                    bounds.dilate(px((size - slot) / 2.)),
                    self.path.into(),
                    Some(self.data),
                    Default::default(),
                    tint,
                    cx,
                );
            },
        )
        .size(px(slot))
        .flex_none()
    }

    pub(crate) fn inherited(self, size: f32) -> impl IntoElement {
        self.paint(size, size, None)
    }

    pub(crate) fn render(self, color: u32) -> impl IntoElement {
        // Lucide chevrons use only the middle half of their viewBox.
        // Keep the 12px layout slot and center a 16px drawing inside it.
        self.paint(12., 16., Some(color))
    }

    pub(crate) fn control(self, disabled: bool) -> impl IntoElement {
        let colors = Theme::current();
        self.render(if disabled {
            colors.disabled
        } else {
            colors.ink
        })
    }
}

#[doc(hidden)]
pub struct Input(pub Props, pub Option<&'static [u8]>);

impl From<Props> for Input {
    fn from(props: Props) -> Self {
        Self(props, None)
    }
}

pub fn render(scope: &mut Scope<'_>, input: impl Into<Input>) -> View {
    let Input(mut props, data) = input.into();
    props.color.get_or_insert_with(|| Theme::current().ink);
    match data {
        Some(bytes) => rui::Icon::render_svg(scope, props, bytes),
        None => rui::Icon::render(scope, props),
    }
}
