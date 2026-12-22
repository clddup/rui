use gpui::{AssetSource, SharedString};
use std::{borrow::Cow, collections::BTreeMap, io};

/// Application-wide static resources. Names are relative identifiers, never filesystem paths.
#[derive(Default)]
pub struct Assets(BTreeMap<String, &'static [u8]>);

impl Assets {
    /// Register `include_bytes!(...)` without copying the underlying data.
    pub fn with(mut self, name: &str, data: &'static [u8]) -> io::Result<Self> {
        if name.contains(['\\', ':'])
            || name.chars().any(char::is_control)
            || name.split('/').any(|part| matches!(part, "" | "." | ".."))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid asset name: {name:?}"),
            ));
        }
        if self.0.insert(name.to_owned(), data).is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("duplicate asset: {name}"),
            ));
        }
        Ok(self)
    }
}

impl AssetSource for Assets {
    fn load(&self, name: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(self.0.get(name).copied().map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let prefix = path.trim_end_matches('/');
        Ok(self
            .0
            .keys()
            .filter(|key| {
                prefix.is_empty() || key.strip_prefix(prefix).is_some_and(|s| s.starts_with('/'))
            })
            .cloned()
            .map(Into::into)
            .collect())
    }
}

#[test]
fn assets_are_exact_and_do_not_fall_back_to_files() {
    for path in ["/a", "", "a//b", "a/../b", "./b", "file://a", "C:\\a"] {
        assert!(Assets::default().with(path, b"x").is_err());
    }
    let assets = Assets::default()
        .with("icons/x.svg", b"one")
        .unwrap()
        .with("icons2/y.svg", b"two")
        .unwrap();
    assert_eq!(
        assets.list("icons/").unwrap(),
        vec![SharedString::from("icons/x.svg")]
    );
    assert_eq!(
        assets.load("icons/x.svg").unwrap().unwrap().as_ref(),
        b"one"
    );
    assert!(assets.load("Cargo.toml").unwrap().is_none());
    assert!(assets.with("icons/x.svg", b"replace").is_err());
}
