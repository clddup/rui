//! Package-local Rui.toml shared by the CLI and build helper. Not a runtime feature.
use std::{
    fs,
    io::{self, Read},
    path::Path,
};
use toml::Table;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppConfig {
    pub name: Option<String>,
    pub identifier: Option<String>,
    pub icon: Option<String>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message.into())
}

fn table<'a>(parent: &'a Table, key: &str) -> io::Result<Option<&'a Table>> {
    parent
        .get(key)
        .map(|v| {
            v.as_table()
                .ok_or_else(|| invalid(format!("expected a table for {key}")))
        })
        .transpose()
}

pub const CONFIG_FILE: &str = "Rui.toml";

/// Absence is distinct from an empty file for preview change detection.
pub fn read_config(root: &Path) -> io::Result<Option<Vec<u8>>> {
    let path = root.join(CONFIG_FILE);
    match path.symlink_metadata() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(meta) if !meta.is_file() => {
            return Err(invalid(format!(
                "expected a regular file: {}",
                path.display()
            )));
        }
        Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", path.display()))),
        Ok(_) => {}
    }
    fs::read(&path)
        .map(Some)
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))
}

pub fn read_cargo(root: &Path) -> io::Result<Table> {
    fs::read_to_string(root.join("Cargo.toml"))?
        .parse()
        .map_err(io::Error::other)
}

impl AppConfig {
    pub fn load(root: &Path) -> io::Result<Self> {
        let cargo = read_cargo(root)?;
        Self::from_manifests(&cargo, read_config(root)?.as_deref(), Self::default())
    }

    pub fn from_manifests(
        cargo: &Table,
        config: Option<&[u8]>,
        overrides: Self,
    ) -> io::Result<Self> {
        let package = table(cargo, "package")?.ok_or_else(|| invalid("expected [package]"))?;
        if table(package, "metadata")?.is_some_and(|m| m.contains_key("rui")) {
            return Err(invalid(
                "move [package.metadata.rui] and [package.metadata.rui.bundle] from Cargo.toml to [app] and [bundle] in Rui.toml",
            ));
        }
        let doc: Table = toml::from_slice(config.unwrap_or_default())
            .map_err(|e| invalid(format!("Rui.toml: {e}")))?;
        Self::parse_with(&doc, overrides).map_err(|e| invalid(format!("Rui.toml: {e}")))
    }

    /// Check the entire schema before overriding strings, then validate effective values.
    fn parse_with(doc: &Table, overrides: Self) -> io::Result<Self> {
        let mut result = Self::default();
        for (section, value) in doc {
            if !matches!(section.as_str(), "app" | "bundle") {
                return Err(invalid(format!("unknown section {section}")));
            }
            let fields = value
                .as_table()
                .ok_or_else(|| invalid(format!("expected [{section}]")))?;
            for (key, value) in fields {
                let slot = match (section.as_str(), key.as_str()) {
                    ("app", "name") => &mut result.name,
                    ("app", "identifier") => &mut result.identifier,
                    ("bundle", "icon") => &mut result.icon,
                    _ => return Err(invalid(format!("unknown field {section}.{key}"))),
                };
                *slot = Some(
                    value
                        .as_str()
                        .ok_or_else(|| invalid(format!("{section}.{key} must be a string")))?
                        .to_owned(),
                );
            }
        }
        result.name = overrides.name.or(result.name);
        result.identifier = overrides.identifier.or(result.identifier);
        result.icon = overrides.icon.or(result.icon);
        if let Some(name) = &result.name {
            validate_name(name)?;
        }
        if let Some(id) = &result.identifier {
            validate_identifier(id)?;
        }
        if let Some(icon) = &result.icon {
            validate_icon(icon)?;
        }
        Ok(result)
    }
}

pub fn validate_name(value: &str) -> io::Result<()> {
    if value.trim() != value
        || value.starts_with('.')
        || value.len() > 251
        || value.contains('/')
        || !crate::valid_asset_key(value)
    {
        return Err(invalid(
            "expected an application display name without path separators or reserved characters",
        ));
    }
    Ok(())
}

pub fn validate_identifier(value: &str) -> io::Result<()> {
    if !crate::valid_identifier(value) {
        return Err(invalid(
            "expected a reverse-DNS application identifier, e.g. org.example.app",
        ));
    }
    Ok(())
}

fn validate_icon(key: &str) -> io::Result<()> {
    if !crate::valid_asset_key(key)
        || !Path::new(key)
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("png"))
    {
        return Err(invalid(format!(
            "expected a package-relative PNG icon path, got {key:?}"
        )));
    }
    Ok(())
}

/// Bound inputs before handing the same bytes to a platform decoder. The header
/// check is not a substitute for decoding the image in the backend.
pub fn read_png(root: &Path, relative: &str) -> io::Result<Vec<u8>> {
    validate_icon(relative)?;
    let mut path = root.to_path_buf();
    for segment in relative.split('/') {
        path.push(segment);
        let meta = path
            .symlink_metadata()
            .map_err(|e| io::Error::new(e.kind(), format!("icon {}: {e}", path.display())))?;
        if !(meta.is_file() || meta.is_dir()) || meta.is_symlink() {
            return Err(invalid(format!(
                "icon path must not contain links or special files: {relative}"
            )));
        }
    }
    const MAX_BYTES: u64 = 16 * 1024 * 1024;
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_BYTES
        || data.len() < 33
        || !data.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
        || data[16..20] != data[20..24]
        || !(16..=4096).contains(&u32::from_be_bytes(data[16..20].try_into().unwrap()))
    {
        return Err(invalid(format!(
            "icon {relative}: expected a square PNG (16–4096 px, at most 16 MiB)"
        )));
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_are_validated_after_merging() {
        let package = "[app]\nidentifier='bad'\nname='ok'\n[bundle]\nicon='../x.png'"
            .parse()
            .unwrap();
        let options = AppConfig {
            name: None,
            identifier: Some("org.app".into()),
            icon: Some("ok.png".into()),
        };
        let config = AppConfig::parse_with(&package, options).unwrap();
        assert_eq!(config.name.as_deref(), Some("ok"));
        assert_eq!(config.identifier.as_deref(), Some("org.app"));
        assert_eq!(config.icon.as_deref(), Some("ok.png"));
        assert!(
            AppConfig::parse_with(
                &Table::new(),
                AppConfig {
                    name: Some("..".into()),
                    ..Default::default()
                }
            )
            .is_err()
        );
    }

    #[test]
    fn config_is_optional_and_strict() {
        let cargo = "[package]\nname='test'\n[package.metadata.other]\nname=1"
            .parse()
            .unwrap();
        let parse =
            |s: &str| AppConfig::from_manifests(&cargo, Some(s.as_bytes()), AppConfig::default());
        assert_eq!(
            AppConfig::from_manifests(&cargo, None, Default::default()).unwrap(),
            AppConfig::default()
        );
        let app = parse("[app]\nname='文件 Desk'\nidentifier='org.example.my-app'\n[bundle]\nicon='resources/图标.PNG'").unwrap();
        assert_eq!(app.name.as_deref(), Some("文件 Desk"));
        assert_eq!(app.icon.as_deref(), Some("resources/图标.PNG"));
        for bad in [
            "app.name=1",
            "app.name='a/b'",
            "app.name='NUL'",
            "app.name='..'",
            "app.identifier='a..b'",
            "bundle.icon='../a.png'",
            "bundle.icon='/a.png'",
            "bundle.icon='C:/a.png'",
            "bundle.icon='a.svg'",
            "bundle.icons=[]",
            "app.icon='a.png'",
            "app.version='1'",
            "bundle=false",
            "[package]",
            "[app",
            "[bundle.macos]",
        ] {
            assert!(
                parse(bad).unwrap_err().to_string().contains("Rui.toml"),
                "{bad}"
            );
        }
        let legacy = "[package.metadata.rui]\nidentifier='org.legacy'"
            .parse()
            .unwrap();
        for config in [None, Some(b"[app]".as_slice())] {
            assert!(
                AppConfig::from_manifests(&legacy, config, Default::default())
                    .unwrap_err()
                    .to_string()
                    .contains("move [package.metadata.rui]")
            );
        }
    }
}
