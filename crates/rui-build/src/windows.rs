use image::{
    ExtendedColorType, ImageFormat, ImageResult,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops::{FilterType, resize},
};
use rui_contract::manifest::{AppConfig, read_png};
use sha2::{Digest, Sha256};
use std::{env, fmt::Write, fs, io, path::Path};

pub(super) fn embed(out: &Path, app: &AppConfig) -> io::Result<()> {
    let root = Path::new("."); // Cargo runs build.rs from the package root.
    if *app == AppConfig::default() {
        return Ok(());
    }

    let package = env::var("CARGO_PKG_NAME").map_err(io::Error::other)?;
    let version = env::var("CARGO_PKG_VERSION").map_err(io::Error::other)?;
    let number = |key| {
        env::var(key)
            .ok()
            .and_then(|s| s.parse::<u16>().ok())
            .ok_or_else(|| {
                io::Error::other(format!("Windows VERSIONINFO requires {key} in 0..=65535"))
            })
    };
    let numbers = [
        number("CARGO_PKG_VERSION_MAJOR")?,
        number("CARGO_PKG_VERSION_MINOR")?,
        number("CARGO_PKG_VERSION_PATCH")?,
    ];
    if let Some(icon) = &app.icon {
        println!("cargo:rerun-if-changed={icon}");
        let png = read_png(root, icon)?;
        write_icon(out, &png).map_err(|e| io::Error::new(e.kind(), format!("icon {icon}: {e}")))?;
    }

    let rc = out.join("rui-app.rc");
    let script = resource_script(app, &package, &version, numbers);
    super::write_changed(&rc, script.as_bytes())?;
    // Require compilation when opted in. GPUI alone supplies the application manifest.
    embed_resource::compile(rc, embed_resource::NONE)
        .manifest_required()
        .map_err(io::Error::other)
}

// Every src edit reruns build.rs. Reuse expensive resampling only when both
// the input and the generated ICO still match the last successful conversion.
fn write_icon(out: &Path, png: &[u8]) -> io::Result<()> {
    let path = out.join("rui-app.ico");
    let stamp = out.join("rui-app.ico.sha256");
    let source = Sha256::new()
        .chain_update(b"rui-ico-v1")
        .chain_update(Sha256::digest(png));
    let digest = |ico: &[u8]| source.clone().chain_update(ico).finalize();
    if let Ok(previous) = fs::read(&stamp)
        && let Ok(ico) = fs::read(&path)
        && previous == digest(&ico)[..]
    {
        return Ok(());
    }
    let ico = make_ico(png).map_err(io::Error::other)?;
    super::write_changed(&path, &ico)?;
    let _ = fs::write(stamp, digest(&ico));
    Ok(())
}

fn make_ico(png: &[u8]) -> ImageResult<Vec<u8>> {
    let mut source = image::load_from_memory_with_format(png, ImageFormat::Png)?.into_rgba8();
    // Reduce large originals only once, not once for each DPI variant.
    if source.width() > 256 {
        source = resize(&source, 256, 256, FilterType::Lanczos3);
    }
    let mut frames = Vec::new();
    for size in [16, 20, 24, 32, 40, 48, 64, 96, 128, 256] {
        let rgba = resize(&source, size, size, FilterType::Lanczos3);
        frames.push(IcoFrame::as_png(
            &rgba,
            size,
            size,
            ExtendedColorType::Rgba8,
        )?);
    }
    let mut ico = Vec::new();
    IcoEncoder::new(&mut ico).encode_images(&frames)?;
    Ok(ico)
}

// ASCII-only RC with explicit UTF-16 code units: independent of the host code
// page, and no user text can become a directive, quote, or escape sequence.
fn wide(value: &str) -> String {
    let mut result = String::new();
    for unit in value.encode_utf16() {
        write!(result, "\\x{unit:04x}").unwrap();
    }
    result
}

fn resource_script(
    app: &AppConfig,
    package: &str,
    version: &str,
    [major, minor, patch]: [u16; 3],
) -> String {
    // GPUI loads group 1. embed-resource passes OUT_DIR as an include directory,
    // so neither the package path nor the source icon path goes into the RC.
    let icon = if app.icon.is_some() {
        r#"1 ICON "rui-app.ico""#
    } else {
        ""
    };
    let name = wide(app.name.as_deref().unwrap_or(package));
    let id = wide(app.identifier.as_deref().unwrap_or(package));
    let version = wide(version);
    format!(
        r#"{icon}
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEOS 0x40004
FILETYPE 1
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904B0"
        BEGIN
            VALUE "FileDescription", L"{name}"
            VALUE "FileVersion", L"{version}"
            VALUE "InternalName", L"{id}"
            VALUE "ProductName", L"{name}"
            VALUE "ProductVersion", L"{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x0409, 1200
    END
END
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rc_strings_are_data_even_for_quotes_and_newlines() {
        assert_eq!(wide("\"\\\n#𐐀"), r"\x0022\x005c\x000a\x0023\xd801\xdc00");
    }

    #[test]
    fn corrupted_icon_is_regenerated() {
        let dir = tempfile::tempdir().unwrap();
        let mut png = io::Cursor::new(Vec::new());
        image::RgbaImage::new(24, 24)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        let png = png.into_inner();
        let path = dir.path().join("rui-app.ico");
        write_icon(dir.path(), &png).unwrap();
        let ico = fs::read(&path).unwrap();
        fs::write(&path, b"truncated").unwrap();
        write_icon(dir.path(), &png).unwrap();
        assert_eq!(fs::read(path).unwrap(), ico);
        assert!(write_icon(dir.path(), &png[..33]).is_err());
    }
}
