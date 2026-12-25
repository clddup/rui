use rui_contract::{AssetKind, fold_asset_key, valid_asset_key};
use std::{collections::HashMap, fs, io, path::Path};

pub(super) fn discover(src: &Path) -> io::Result<Vec<(String, Vec<u8>)>> {
    let root = src.join("assets");
    match file_type(&root) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
        Ok(kind) if !kind.is_dir() => return Err(invalid(&root, "expected an asset directory")),
        Ok(_) => {}
    }

    let mut keys = Vec::new();
    collect(&root, "", &mut keys)?;
    keys.sort_unstable();
    check_keys(&root, &keys)?;
    keys.into_iter()
        .map(|key| {
            let path = root.join(&key);
            let kind = AssetKind::from_path(&path).expect("collected asset");
            let bytes = if kind == AssetKind::Svg {
                let source = fs::read_to_string(&path).map_err(|error| at(&path, error))?;
                validate_svg(&path, &source)?;
                source.into_bytes()
            } else {
                let data = rui_contract::raster::read_file(&path).map_err(|e| at(&path, e))?;
                rui_contract::raster::decode(&data, Some(kind)).map_err(|e| at(&path, e))?;
                data
            };
            Ok((key, bytes))
        })
        .collect()
}

fn at(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn invalid(path: &Path, message: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("{}: {message}", path.display()),
    )
}

fn file_type(path: &Path) -> io::Result<fs::FileType> {
    let metadata = fs::symlink_metadata(path).map_err(|error| at(path, error))?;
    #[cfg(windows)]
    {
        // Junctions are reparse points but not necessarily reported as symlinks.
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(invalid(path, "asset reparse points are not allowed"));
        }
    }
    if metadata.is_symlink() {
        return Err(invalid(path, "asset symlinks are not allowed"));
    }
    if !metadata.is_file() && !metadata.is_dir() {
        return Err(invalid(path, "expected a regular file or directory"));
    }
    Ok(metadata.file_type())
}

fn asset_name(path: &Path) -> io::Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| invalid(path, "asset name is not UTF-8"))
}

fn collect(dir: &Path, prefix: &str, keys: &mut Vec<String>) -> io::Result<()> {
    for entry in fs::read_dir(dir).map_err(|error| at(dir, error))? {
        let entry = entry.map_err(|error| at(dir, error))?;
        let path = entry.path();
        let name = asset_name(&path)?;
        if file_type(&path)?.is_dir() {
            collect(&path, &format!("{prefix}{name}/"), keys)?;
        } else if AssetKind::from_path(&path).is_some() {
            keys.push(format!("{prefix}{name}"));
        }
    }
    Ok(())
}

fn check_keys(root: &Path, keys: &[String]) -> io::Result<()> {
    let mut seen = HashMap::new();
    for key in keys {
        if !valid_asset_key(key) {
            return Err(invalid(root, &format!("invalid asset key `{key}`")));
        }
        if let Some(previous) = seen.insert(fold_asset_key(key), key) {
            return Err(invalid(
                root,
                &format!("duplicate asset keys `{previous}` and `{key}` (case-insensitive)"),
            ));
        }
    }
    Ok(())
}

fn validate_svg(path: &Path, source: &str) -> io::Result<()> {
    // roxmltree rejects DTDs by default; usvg's from_str explicitly enables them.
    let doc = usvg::roxmltree::Document::parse(source)
        .map_err(|error| invalid(path, &format!("invalid SVG: {error}")))?;
    for node in doc.descendants().filter(|node| node.is_element()) {
        if matches!(node.tag_name().name(), "image" | "feImage") {
            return Err(invalid(path, "SVG image references are not allowed"));
        }
        // Attribute names are local names, including for xlink:href.
        for attr in node.attributes().filter(|attr| attr.name() == "href") {
            if attr.value().strip_prefix('#').is_none_or(str::is_empty) {
                return Err(invalid(path, "SVG href must reference a local fragment"));
            }
        }
    }
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&doc, &options)
        .map_err(|error| invalid(path, &format!("invalid SVG: {error}")))?;
    if !has_drawing(tree.root()) {
        return Err(invalid(path, "SVG has no drawable content"));
    }
    Ok(())
}

fn has_drawing(group: &usvg::Group) -> bool {
    group.opacity().get() > 0.0
        && group.children().iter().any(|node| match node {
            usvg::Node::Group(group) => has_drawing(group),
            usvg::Node::Path(path) => {
                path.is_visible()
                    && path.abs_stroke_bounding_box().to_non_zero_rect().is_some()
                    && (path.fill().is_some_and(|fill| fill.opacity().get() > 0.0)
                        || path
                            .stroke()
                            .is_some_and(|stroke| stroke.opacity().get() > 0.0))
            }
            usvg::Node::Image(_) | usvg::Node::Text(_) => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16">
        <defs><path id="bar" d="M1 8H15" stroke="black"/></defs>
        <use href="#bar"/>
    </svg>"##;

    #[test]
    fn raster_keys_validate_pixels_format_and_limits_without_transcoding() -> io::Result<()> {
        use image::{DynamicImage, ImageFormat};
        let dir = tempfile::tempdir()?;
        let assets = dir.path().join("assets");
        fs::create_dir(&assets)?;
        let mut expected = Vec::new();
        for name in ["a.JPEG", "b.jpg", "c.Png", "d.WeBp"] {
            let path = assets.join(name);
            let format = ImageFormat::from_path(&path).unwrap();
            DynamicImage::new_rgb8(8, 4)
                .save_with_format(&path, format)
                .unwrap();
            expected.push((name.to_owned(), fs::read(&path)?));
        }
        assert_eq!(discover(dir.path())?, expected);
        let bad = assets.join("wrong.png");
        for bytes in [&expected[0].1[..], &expected[2].1[..32], b"not a png"] {
            fs::write(&bad, bytes)?;
            assert!(
                discover(dir.path())
                    .unwrap_err()
                    .to_string()
                    .contains("wrong.png")
            );
        }
        DynamicImage::new_rgb8(8193, 1).save(&bad).unwrap();
        assert!(
            discover(dir.path())
                .unwrap_err()
                .to_string()
                .contains("8192")
        );
        Ok(())
    }

    #[test]
    fn discovers_sorted_keys_and_tracks_creation_rename_and_removal() -> io::Result<()> {
        let src = tempfile::tempdir()?;
        let assets = src.path().join("assets");
        let keys = || -> io::Result<Vec<_>> {
            Ok(discover(src.path())?.into_iter().map(|(k, _)| k).collect())
        };
        assert!(keys()?.is_empty());
        fs::create_dir_all(assets.join("icons/中文"))?;
        fs::write(assets.join("ignored.txt"), b"not an SVG")?;
        fs::write(assets.join("icons/中文/新 建.SvG"), ICON)?;
        fs::write(assets.join("icons.svg"), ICON)?;
        fs::write(assets.join("Z.SVG"), ICON)?;
        assert_eq!(keys()?, ["Z.SVG", "icons.svg", "icons/中文/新 建.SvG"]);
        fs::rename(assets.join("Z.SVG"), assets.join("icons/edit.svg"))?;
        fs::remove_file(assets.join("icons.svg"))?;
        assert_eq!(keys()?, ["icons/edit.svg", "icons/中文/新 建.SvG"]);
        fs::remove_dir_all(assets)?;
        assert!(keys()?.is_empty());
        Ok(())
    }

    #[test]
    fn checks_key_conflicts_even_on_case_insensitive_filesystems() {
        let root = Path::new("src/assets");
        for key in [
            "../escape.svg",
            "a/../escape.svg",
            "/root.svg",
            r"..\escape.svg",
        ] {
            assert!(check_keys(root, &[key.into()]).is_err(), "{key}");
        }
        for other in ["icons/add.svg", "Icons/ADD.SVG"] {
            let error = check_keys(root, &["icons/add.svg".into(), other.into()]).unwrap_err();
            let message = error.to_string();
            assert!(message.contains("icons/add.svg") && message.contains(other));
        }
    }

    #[test]
    fn rejects_invalid_or_empty_icons_with_their_path() -> io::Result<()> {
        let src = tempfile::tempdir()?;
        let assets = src.path().join("assets");
        fs::create_dir(&assets)?;
        let path = assets.join("broken.svg");
        for svg in [
            "<svg>",
            "<html/>",
            "<svg/>",
            r#"<svg width="0"><circle r="2"/></svg>"#,
            r#"<svg><path d="invalid"/></svg>"#,
            r#"<svg><defs><circle r="2"/></defs></svg>"#,
            r#"<svg><circle visibility="hidden" r="2"/></svg>"#,
            r#"<svg><g opacity="0"><circle r="2"/></g></svg>"#,
        ] {
            fs::write(&path, svg)?;
            let error = discover(src.path()).unwrap_err();
            assert!(
                error.to_string().contains(&path.display().to_string()),
                "{svg}: {error}"
            );
        }
        fs::write(&path, [0xff])?;
        assert!(
            discover(src.path())
                .unwrap_err()
                .to_string()
                .contains("broken.svg")
        );
        Ok(())
    }

    #[test]
    fn allows_local_xlink_fragments_and_filled_paths() -> io::Result<()> {
        let svg = r##"<svg xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 10 10">
            <defs><circle id="dot" cx="5" cy="5" r="4"/></defs>
            <use xlink:href="#dot"/>
        </svg>"##;
        validate_svg(Path::new("icon.svg"), svg)
    }

    #[test]
    fn rejects_dtd_and_external_references_even_alongside_a_valid_shape() {
        let path = Path::new("icon.svg");
        assert!(validate_svg(path, &format!("<!DOCTYPE svg>{ICON}")).is_err());
        for element in [
            r#"<image href="../outside.png"/>"#,
            r#"<feImage href="file:///tmp/icon.png"/>"#,
            r#"<use href="external.svg#bar"/>"#,
            r#"<use xmlns:xlink="http://www.w3.org/1999/xlink" xlink:href="https://example.org/icon.svg"/>"#,
            r#"<image href="data:image/png;base64,AAAA"/>"#,
            r#"<use href="&#46;&#46;/outside.svg"/>"#,
        ] {
            let source = ICON.replace("</svg>", &format!("{element}</svg>"));
            assert!(validate_svg(path, &source).is_err(), "{element}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_root_and_nested_links_and_special_entries() -> io::Result<()> {
        use std::os::unix::{fs::symlink, net::UnixListener};
        let src = tempfile::tempdir()?;
        let assets = src.path().join("assets");
        let outside = src.path().join("outside");
        fs::create_dir(&outside)?;
        fs::write(outside.join("icon.svg"), ICON)?;
        fs::write(&assets, ICON)?;
        assert!(discover(src.path()).is_err());
        fs::remove_file(&assets)?;
        for target in [&outside, &src.path().join("missing")] {
            symlink(target, &assets)?;
            assert!(discover(src.path()).is_err());
            fs::remove_file(&assets)?;
        }
        fs::create_dir_all(assets.join("icons"))?;
        let link = assets.join("icons/link.svg");
        for target in [&outside, &outside.join("icon.svg")] {
            symlink(target, &link)?;
            let error = discover(src.path()).unwrap_err();
            assert!(error.to_string().contains("link.svg"));
            fs::remove_file(&link)?;
        }
        let _socket = UnixListener::bind(assets.join("socket"))?;
        assert!(discover(src.path()).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn rejects_non_utf8_names() {
        use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
        // Some filesystems reject such names before they can reach read_dir.
        let path = Path::new(OsStr::from_bytes(b"icons/\xff.svg"));
        assert!(asset_name(path).unwrap_err().to_string().contains("UTF-8"));
    }
}
