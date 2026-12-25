//! Immutable in-memory bitmap for application-provided pixels.
use rui::native::{
    Scope, View,
    gpui::{RenderImage, img, prelude::*, px},
};
use std::sync::Arc;

#[derive(Clone, PartialEq)]
pub struct BitmapData(Arc<RenderImage>);
impl BitmapData {
    /// Tightly packed, top-down BGRA8. Decode once and reuse the returned handle.
    pub fn from_bgra(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        let expected = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if expected == 0 || expected != pixels.len() {
            return None;
        }
        let raw = image::RgbaImage::from_raw(width, height, pixels)?;
        Some(Self(Arc::new(RenderImage::new(vec![image::Frame::new(
            raw,
        )]))))
    }
}

pub struct Props {
    pub source: BitmapData,
    pub size: f32,
}
pub fn render(_: &mut Scope<'_>, props: Props) -> View {
    let size = if props.size.is_finite() {
        props.size.clamp(1., 4096.)
    } else {
        16.
    };
    img(props.source.0)
        .size(px(size))
        .flex_shrink_0()
        .into_any_element()
}
