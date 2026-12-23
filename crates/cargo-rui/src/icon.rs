//! Validate PNG inputs before macOS icon conversion or preview launch.
use std::{io, path::Path};

pub(crate) fn read(root: &Path, relative: &str) -> io::Result<Vec<u8>> {
    let bytes = rui_contract::manifest::read_png(root, relative)?;
    // ImageIO can accept a truncated PNG. Check every row and IEND first,
    // without allocating a second, fully expanded image.
    decode(&bytes).map_err(|e| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("icon {relative}: invalid PNG: {e}"),
        )
    })?;
    Ok(bytes)
}

fn decode(bytes: &[u8]) -> Result<(), png::DecodingError> {
    let mut decoder = png::Decoder::new(io::Cursor::new(bytes));
    decoder.ignore_checksums(false);
    let mut reader = decoder.read_info()?;
    while reader.next_row()?.is_some() {}
    reader.finish()
}
