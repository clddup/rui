use gpui::{AssetSource, SharedString};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    io,
};

/// Embed this package's validated SVG, PNG, JPEG and WebP assets.
#[macro_export]
macro_rules! assets {
    () => {{
        let entries: &[(&str, &'static [u8])] =
            include!(concat!(env!("OUT_DIR"), "/rui/assets.generated.rs"));
        entries
            .iter()
            .try_fold($crate::Assets::default(), |assets, &(key, bytes)| {
                assets.with(key, bytes)
            })
    }};
}

/// Check a literal against the current package's asset index and return a String.
#[macro_export]
macro_rules! asset {
    ($key:literal $(,)?) => {{
        const _: () = assert!(
            $crate::Assets::contains_key(
                include!(concat!(env!("OUT_DIR"), "/rui/asset_keys.generated.rs")),
                $key
            ),
            "{}",
            concat!("missing Rui asset: ", $key)
        );
        ::std::string::String::from($key)
    }};
}

/// Run one default-props root with this package's embedded resources.
#[macro_export]
macro_rules! run {
    ($window:expr, $render:expr $(,)?) => {{
        $crate::assets!().and_then(|assets| {
            $crate::Application::new()
                .assets(assets)
                .window($window, $render)
                .try_run()
        })
    }};
}

/// Application-wide static resources. Names are relative identifiers, never filesystem paths.
#[derive(Default)]
pub struct Assets {
    entries: BTreeMap<String, &'static [u8]>,
    folded: BTreeSet<String>,
}

impl Assets {
    /// Combine independently built asset tables before calling
    /// [`crate::Application::assets`]. Each library should own a distinct
    /// key prefix. Even case-only duplicates fail; bytes are never copied.
    pub fn merge(mut self, other: Self) -> io::Result<Self> {
        for (name, bytes) in other.entries {
            self.insert(name, bytes)?;
        }
        Ok(self)
    }

    #[doc(hidden)]
    pub const fn contains_key(keys: &[&str], key: &str) -> bool {
        let needle = key.as_bytes();
        let mut i = 0;
        while i < keys.len() {
            let candidate = keys[i].as_bytes();
            if candidate.len() == needle.len() {
                let mut j = 0;
                while j < needle.len() && candidate[j] == needle[j] {
                    j += 1;
                }
                if j == needle.len() {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    /// Register `include_bytes!(...)` without copying the underlying data.
    pub fn with(mut self, name: &str, data: &'static [u8]) -> io::Result<Self> {
        self.insert(name.to_owned(), data)?;
        Ok(self)
    }

    fn insert(&mut self, name: String, data: &'static [u8]) -> io::Result<()> {
        if !rui_contract::valid_asset_key(&name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid asset name: {name:?}"),
            ));
        }
        if !self.folded.insert(rui_contract::fold_asset_key(&name)) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("duplicate asset: {name}"),
            ));
        }
        self.entries.insert(name, data);
        Ok(())
    }
}

impl AssetSource for Assets {
    fn load(&self, name: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(self.entries.get(name).copied().map(Cow::Borrowed))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<SharedString>> {
        let prefix = path.trim_end_matches('/');
        Ok(self
            .entries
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
fn merged_libraries_share_bytes_and_keep_the_collision_index() {
    let one = |key| Assets::default().with(key, b"svg").unwrap();
    for conflict in ["app/edit.svg", "APP/Edit.svg"] {
        assert!(matches!(one("app/edit.svg").merge(one(conflict)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists));
    }
    let assets = one("app/edit.svg")
        .merge(one("library/edit.svg"))
        .unwrap()
        .merge(Assets::default())
        .unwrap();
    assert_eq!(assets.list("").unwrap().len(), 2);
    assert!(matches!(
        assets.load("library/edit.svg").unwrap(),
        Some(Cow::Borrowed(_))
    ));
    assert!(assets.with("Library/Edit.svg", b"override").is_err());
}

#[test]
fn assets_are_exact_and_do_not_fall_back_to_files() {
    for path in [
        "/a",
        "",
        "a//b",
        "a/../b",
        "./b",
        "file://a",
        "C:\\a",
        "Nul.svg",
        "com1/x",
        "a./b",
        "lpt².txt",
        "a?b",
    ] {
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
    assert!(assets.load("Icons/X.svg").unwrap().is_none());
    assert!(assets.with("Icons/X.svg", b"replace").is_err());
    assert!(
        Assets::default()
            .with("a", b"x")
            .unwrap()
            .with("a", b"y")
            .is_err()
    );
}
