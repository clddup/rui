//! Shared checks for bundled bitmaps and explicitly loaded user images.
use crate::AssetKind;
use image::{
    DynamicImage, ImageDecoder, ImageFormat,
    codecs::{jpeg::JpegDecoder, png::PngDecoder, webp::WebPDecoder},
};
use std::{
    fs,
    io::{self, Cursor, Read},
    path::Path,
};

const MAX_BYTES: usize = 32 * 1024 * 1024;

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

/// Read a user-selected local file. This is not a sandbox for untrusted paths.
pub fn read_file(path: &Path) -> io::Result<Vec<u8>> {
    let metadata = fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a regular file",
        ));
    }
    if metadata.len() > MAX_BYTES as u64 {
        return Err(invalid("image exceeds 32 MiB"));
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(invalid("image exceeds 32 MiB"));
    }
    Ok(bytes)
}

/// Builds enforce the extension; external content is detected by signature.
pub fn decode(bytes: &[u8], expected: Option<AssetKind>) -> io::Result<DynamicImage> {
    if bytes.len() > MAX_BYTES {
        return Err(invalid("image exceeds 32 MiB"));
    }
    let kind = match expected {
        Some(kind) => kind,
        None => match image::guess_format(bytes) {
            Ok(ImageFormat::Png) => AssetKind::Png,
            Ok(ImageFormat::Jpeg) => AssetKind::Jpeg,
            Ok(ImageFormat::WebP) => AssetKind::WebP,
            _ => return Err(invalid("expected PNG, JPEG or WebP")),
        },
    };
    let problem = |e| invalid(&format!("invalid {kind:?} image: {e}"));
    let cursor = Cursor::new(bytes);
    let mut decoder: Box<dyn ImageDecoder + '_> = match kind {
        AssetKind::Png => {
            let d = PngDecoder::with_limits(cursor, image::Limits::default()).map_err(problem)?;
            if d.is_apng().map_err(problem)? {
                return Err(invalid("animated PNG is not supported"));
            }
            Box::new(d)
        }
        AssetKind::Jpeg => Box::new(JpegDecoder::new(cursor).map_err(problem)?),
        AssetKind::WebP => {
            let d = WebPDecoder::new(cursor).map_err(problem)?;
            if d.has_animation() {
                return Err(invalid("animated WebP is not supported"));
            }
            Box::new(d)
        }
        AssetKind::Svg => return Err(invalid("expected PNG, JPEG or WebP")),
    };
    let (w, h) = decoder.dimensions();
    if w == 0 || h == 0 || w > 8192 || h > 8192 || w * h > 16_777_216 {
        return Err(invalid(
            "expected 1–8192 pixels per side and at most 16777216 pixels",
        ));
    }
    decoder
        .set_limits(image::Limits::default())
        .map_err(problem)?;
    let orientation = decoder.orientation().map_err(problem)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(problem)?;
    image.apply_orientation(orientation);
    Ok(image)
}
