use gpui::{ImageSource, RenderImage, Resource, SharedString};
use rui_contract::{AssetKind, raster, valid_asset_key};
use std::{io, path::Path, sync::Arc};

/// An embedded bitmap key or a decoded, immutable snapshot. Cloning shares
/// the pixels. A new load, even at the same path, gets a new render identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Image(Source);

#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    Asset(SharedString),
    Decoded(Arc<RenderImage>),
}

impl Image {
    /// Look up a bitmap in the application's asset table at render time.
    /// This never opens a file or URL.
    pub fn asset(key: impl Into<String>) -> Self {
        Self(Source::Asset(key.into().into()))
    }

    /// Synchronously read a trusted local path and decode a static PNG, JPEG
    /// or WebP. Use this at startup or inside a background `Task::run`, not
    /// in a render expression. Reload explicitly to pick up file changes.
    pub fn from_file(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::from_bytes(&raster::read_file(path.as_ref())?)
    }

    /// Decode by file signature. The input is not retained.
    pub fn from_bytes(bytes: &[u8]) -> io::Result<Self> {
        let mut pixels = raster::decode(bytes, None)?.into_rgba8();
        // GPUI expects BGRA, including on high-DPI displays.
        for pixel in pixels.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        let frames = smallvec::SmallVec::<[_; 1]>::from_elem(image::Frame::new(pixels), 1);
        Ok(Self(Source::Decoded(Arc::new(RenderImage::new(frames)))))
    }

    pub(crate) fn into_source(self) -> Option<ImageSource> {
        match self.0 {
            Source::Decoded(image) => Some(ImageSource::Render(image)),
            // Avoid GPUI's string conversion, which also accepts URLs.
            Source::Asset(key)
                if valid_asset_key(&key)
                    && AssetKind::from_path(Path::new(key.as_str()))
                        .is_some_and(AssetKind::is_image) =>
            {
                Some(ImageSource::Resource(Resource::Embedded(key)))
            }
            Source::Asset(_) => None,
        }
    }
}

impl<T: AsRef<str> + ?Sized> From<&T> for Image {
    fn from(key: &T) -> Self {
        Self::asset(key.as_ref())
    }
}

impl From<String> for Image {
    fn from(key: String) -> Self {
        Self::asset(key)
    }
}

impl From<&Image> for Image {
    fn from(image: &Image) -> Self {
        image.clone()
    }
}

impl From<&&Image> for Image {
    fn from(image: &&Image) -> Self {
        (*image).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageEncoder, ImageFormat, Rgba, RgbaImage, codecs::jpeg::JpegEncoder};
    use std::{fs, io::Cursor};

    #[test]
    fn decoded_handles_share_pixels_and_reload_independently() {
        for format in [ImageFormat::Png, ImageFormat::WebP] {
            let mut bytes = Cursor::new(Vec::new());
            RgbaImage::from_pixel(1, 1, Rgba([1, 2, 3, 128]))
                .write_to(&mut bytes, format)
                .unwrap();
            let image = Image::from_bytes(bytes.get_ref()).unwrap();
            let other = Image::from_bytes(bytes.get_ref()).unwrap();
            assert_ne!(image, other);
            let clone = Image::from(&&image);
            let Source::Decoded(a) = image.0 else {
                panic!()
            };
            let Source::Decoded(b) = clone.0 else {
                panic!()
            };
            assert!(Arc::ptr_eq(&a, &b));
            assert_eq!(a.as_bytes(0).unwrap(), [3, 2, 1, 128]);
            let weak = Arc::downgrade(&a);
            drop((a, b));
            assert!(weak.upgrade().is_none());
        }
    }

    #[test]
    fn jpeg_applies_camera_orientation() {
        let mut data = Vec::new();
        let mut encoder = JpegEncoder::new(&mut data);
        // Little-endian TIFF: a single orientation entry (6 = 90° clockwise).
        encoder
            .set_exif_metadata(vec![
                73, 73, 42, 0, 8, 0, 0, 0, 1, 0, 18, 1, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
            ])
            .unwrap();
        encoder
            .encode(&[0; 6], 2, 1, image::ExtendedColorType::Rgb8)
            .unwrap();
        let image = Image::from_bytes(&data).unwrap();
        let Source::Decoded(frame) = image.0 else {
            panic!()
        };
        assert_eq!(frame.size(0), gpui::size(1u32.into(), 2u32.into()));
    }

    #[test]
    fn external_files_require_explicit_io_and_valid_bitmaps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.png");
        assert!(Image::from_file(dir.path()).is_err());
        assert_eq!(
            Image::from_file(&path).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        for data in [&b"<svg/>"[..], b"GIF89a", b"broken"] {
            fs::write(&path, data).unwrap();
            assert!(Image::from_file(&path).is_err());
        }
        fs::File::create(&path)
            .unwrap()
            .set_len(32 * 1024 * 1024 + 1)
            .unwrap();
        assert!(
            Image::from_file(&path)
                .unwrap_err()
                .to_string()
                .contains("32 MiB")
        );
        for key in [
            path.to_str().unwrap(),
            "../photo.png",
            "https://host/photo.png",
        ] {
            assert!(Image::asset(key).into_source().is_none());
        }
        assert!(matches!(
            Image::from(&"photo.png").into_source(),
            Some(ImageSource::Resource(Resource::Embedded(_)))
        ));
    }
}
