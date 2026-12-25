//! Importable SVG icon without a dependency on Rui Kit.
use crate::native::{Scope, View};

#[doc(hidden)]
pub use crate::native::builder_props as Props;

#[derive(Clone, typed_builder::TypedBuilder)]
#[builder(build_method(name = finish_props))]
pub struct Props {
    pub path: String,
    #[builder(default = 16.)]
    pub size: f32,
    #[builder(default, setter(into))]
    pub color: Option<u32>,
    #[builder(default)]
    pub label: String,
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    draw(scope, props, None)
}

/// Draw trusted static SVG bytes from a component library. Supply a stable,
/// versioned path per drawing. The atlas namespace is separate from assets.
pub fn render_svg(scope: &mut Scope<'_>, mut props: Props, svg: &'static [u8]) -> View {
    props.path.insert_str(0, "svg:");
    draw(scope, props, Some(svg))
}

fn draw(scope: &mut Scope<'_>, props: Props, data: Option<&'static [u8]>) -> View {
    crate::elements::media::icon_with_data(
        scope,
        crate::elements::icon::Props {
            path: props.path,
            size: Some(props.size),
            color: props.color,
            label: Some(props.label),
            style: Default::default(),
        },
        data,
    )
}
