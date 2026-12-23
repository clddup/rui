use super::{ClipboardEntry, ClipboardItem, ReadError, Task, read_error};
use gpui::ImageFormat as Native;

/// Encoded raster formats. Actual availability depends on the clipboard backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageFormat {
    Png,
    Jpeg,
    Gif,
    Webp,
    Bmp,
    Tiff,
}

/// Encoded bytes, not raw pixels. Rui does not decode, verify, or transcode
/// these bytes. Treat images from the clipboard as untrusted input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodedImage {
    pub format: ImageFormat,
    pub bytes: Vec<u8>,
}

/// Dispatch a single image write. As with text, the platform gives no receipt.
pub fn write_image<S: 'static>(image: EncodedImage) -> Task<S> {
    let format = match image.format {
        ImageFormat::Png => Native::Png,
        ImageFormat::Jpeg => Native::Jpeg,
        ImageFormat::Gif => Native::Gif,
        ImageFormat::Webp => Native::Webp,
        ImageFormat::Bmp => Native::Bmp,
        ImageFormat::Tiff => Native::Tiff,
    };
    let entry = ClipboardEntry::Image(gpui::Image::from_bytes(format, image.bytes));
    Task::dispatch(move |cx| {
        cx.write_to_clipboard(ClipboardItem {
            entries: vec![entry],
        })
    })
}

/// Return the first image offered by the backend, or `Ok(None)` if there
/// isn't one. File paths and text are never interpreted as image sources.
pub fn read_image<S: 'static, R: Into<Task<S>>>(
    apply: impl FnOnce(&mut S, Result<Option<EncodedImage>, ReadError>) -> R + 'static,
) -> Task<S> {
    Task::foreground(
        |cx| cx.read_from_clipboard_async(),
        move |state, result| apply(state, result.map_err(read_error).and_then(decode)),
    )
}

fn decode(item: Option<ClipboardItem>) -> Result<Option<EncodedImage>, ReadError> {
    for entry in item.into_iter().flat_map(ClipboardItem::into_entries) {
        let ClipboardEntry::Image(image) = entry else {
            continue;
        };
        let format = match image.format {
            Native::Png => ImageFormat::Png,
            Native::Jpeg => ImageFormat::Jpeg,
            Native::Gif => ImageFormat::Gif,
            Native::Webp => ImageFormat::Webp,
            Native::Bmp => ImageFormat::Bmp,
            Native::Tiff => ImageFormat::Tiff,
            _ => return Err(ReadError::UnsupportedContent),
        };
        return Ok(Some(EncodedImage {
            format,
            bytes: image.bytes,
        }));
    }
    Ok(None)
}

#[cfg(test)]
#[test]
fn first_image_is_not_a_file_or_text_entry() {
    let mut item = ClipboardItem::new_string("icon.png".into());
    item.entries
        .push(ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
            ["file.png".into()].into_iter().collect(),
        )));
    assert_eq!(decode(Some(item.clone())), Ok(None));
    let image = |format| ClipboardEntry::Image(gpui::Image::from_bytes(format, vec![0, 255]));
    item.entries.push(image(Native::Jpeg));
    item.entries.push(image(Native::Png));
    assert_eq!(
        decode(Some(item)),
        Ok(Some(EncodedImage {
            format: ImageFormat::Jpeg,
            bytes: vec![0, 255]
        }))
    );
    assert_eq!(
        decode(Some(ClipboardItem {
            entries: vec![image(Native::Svg)]
        })),
        Err(ReadError::UnsupportedContent)
    );
}
