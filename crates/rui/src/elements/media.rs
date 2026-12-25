use crate::{
    motion::Presentation,
    native::{Scope, View},
};
use gpui::{Div, ObjectFit, Role, StyledImage, canvas, div, img, prelude::*, px, rgb};
use rui_contract::{AssetKind, valid_asset_key};

fn finish(scope: &Scope<'_>, node: Div, label: Option<String>, presentation: Presentation) -> View {
    match label.filter(|name| !name.trim().is_empty()) {
        Some(name) => presentation.wrap(
            node.id(scope.click_id(0))
                .role(Role::Image)
                .aria_label(name),
        ),
        None => presentation.wrap(node),
    }
}

pub(super) fn icon(scope: &mut Scope<'_>, props: super::icon::Props) -> View {
    icon_with_data(scope, props, None)
}

pub(crate) fn icon_with_data(
    scope: &mut Scope<'_>,
    props: super::icon::Props,
    data: Option<&'static [u8]>,
) -> View {
    let size = props
        .size
        .filter(|s| s.is_finite())
        .unwrap_or(16.)
        .clamp(1., 1024.);
    let (mut node, presentation) =
        props
            .style
            .apply_in(scope, 0, div().size(px(size)).flex_shrink_0());
    // Assets::with also permits hand-registered SVGs without a suffix.
    if data.is_some()
        || (valid_asset_key(&props.path)
            && !AssetKind::from_path(props.path.as_ref()).is_some_and(AssetKind::is_image))
    {
        // GPUI's Svg requires an explicit color. Resolve the inherited text
        // color during paint, while the parent's style stack is active.
        node = node.child(
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    let color = props
                        .color
                        .map(|c| rgb(c).into())
                        .unwrap_or_else(|| window.text_style().color);
                    let _ = window.paint_svg(
                        bounds,
                        props.path.into(),
                        data,
                        Default::default(),
                        color,
                        cx,
                    );
                },
            )
            .size_full(),
        );
    }
    finish(scope, node, props.label, presentation)
}

pub(super) fn image(scope: &mut Scope<'_>, props: super::image::Props) -> View {
    let (mut node, presentation) = props.style.apply_in(scope, 0, div());
    if let Some(source) = props.src.into_source() {
        let fit = match props.fit.as_deref() {
            Some("cover") => ObjectFit::Cover,
            Some("fill") => ObjectFit::Fill,
            Some("none") => ObjectFit::None,
            Some("scale-down") => ObjectFit::ScaleDown,
            _ => ObjectFit::Contain,
        };
        let mut picture = img(source).object_fit(fit);
        let style = node.style();
        picture.style().corner_radii = style.corner_radii.clone();
        // Leave unconstrained images at their natural dimensions. The wrapper
        // owns the outer layout, motion, padding and accessible name.
        if style.size.width.is_some() {
            picture = picture.w_full();
        }
        if style.size.height.is_some() {
            picture = picture.h_full();
        }
        node = node.child(picture);
    }
    finish(scope, node, props.alt, presentation)
}
