//! Resolve one explicit import, never crawl a workspace or invoke Cargo.
use super::{Document, Server};
use serde_json::Value;
use std::{
    borrow::Cow,
    fs::{self, File},
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

const SOURCE_LIMIT: usize = 512 * 1024;
const MANIFEST_LIMIT: usize = 128 * 1024;

#[derive(Default)]
pub(super) struct Workspace {
    roots: Vec<PathBuf>,
}

impl Workspace {
    pub fn initialize(params: &Value) -> Self {
        let roots = match &params["workspaceFolders"] {
            Value::Null => params["rootUri"]
                .as_str()
                .and_then(local_path)
                .into_iter()
                .collect(),
            Value::Array(folders) => folders
                .iter()
                .filter_map(|f| local_path(f["uri"].as_str()?))
                .collect(),
            _ => Vec::new(),
        };
        Self { roots }
    }

    // Check from the filesystem root down, before probing anything through
    // a directory. Even a symlink to another directory in the package is out.
    fn source_root(&self, file: &Path) -> Option<PathBuf> {
        let root = self
            .roots
            .iter()
            .filter(|root| file.starts_with(root))
            .max_by_key(|root| root.as_os_str().len())?;
        if file.extension()? != "rui" || file.components().count() > 64 {
            return None;
        }
        let mut manifest = None;
        let ancestors: Vec<_> = file.parent()?.ancestors().collect();
        for dir in ancestors.into_iter().rev() {
            if !dir.symlink_metadata().ok()?.is_dir() {
                return None;
            }
            if dir.starts_with(root) {
                let path = dir.join("Cargo.toml");
                if regular_or_missing(&path)? {
                    manifest = Some(path);
                }
            }
        }
        regular_or_missing(file)?;
        let manifest = manifest?;
        let src = manifest.parent()?.join("src");
        let relative = file.strip_prefix(&src).ok()?;
        if !relative
            .file_stem()?
            .to_str()?
            .starts_with(char::is_uppercase)
            || !relative
                .with_extension("")
                .iter()
                .all(|part| part.to_str().is_some_and(module_name))
        {
            return None;
        }
        let config: toml::Table = toml::from_str(&read(&manifest, MANIFEST_LIMIT)?).ok()?;
        config.get("package")?.as_table()?;
        Some(src)
    }
}

fn module_name(name: &str) -> bool {
    !name.starts_with("r#") && syn::parse_str::<syn::Ident>(name).is_ok_and(|ident| ident == name)
}

impl Server {
    pub(super) fn target(
        &self,
        uri: &str,
        modules: &[String],
    ) -> Option<(String, Cow<'_, Document>)> {
        let src = self.workspace.source_root(&local_path(uri)?)?;
        let (name, parents) = modules.split_last()?;
        if modules.len() > 32
            || !name.starts_with(char::is_uppercase)
            || !modules.iter().all(|s| module_name(s))
        {
            return None;
        }
        let mut path = src;
        for parent in parents {
            path.push(parent);
            if !path.symlink_metadata().ok()?.is_dir()
                || regular_or_missing(&path.join("Cargo.toml"))?
                || regular_or_missing(&path.with_extension("rui"))?
            {
                return None;
            }
        }
        path.push(name);
        if !matches!(path.symlink_metadata(), Err(e) if e.kind() == ErrorKind::NotFound) {
            return None; // component/directory name collision
        }
        path.set_extension("rui");
        let exists = regular_or_missing(&path)?;
        // Different URI encodings of the same path refer to the same buffer.
        // If the client opened it twice, neither version is authoritative.
        let mut open = self
            .documents
            .iter()
            .filter(|(key, _)| local_path(key).as_ref() == Some(&path));
        if let Some((key, doc)) = open.next() {
            return (open.next().is_none() && doc.text.len() <= SOURCE_LIMIT)
                .then(|| (key.clone(), Cow::Borrowed(doc)));
        }
        if !exists || (cfg!(unix) && path.canonicalize().ok()? != path) {
            return None;
        }
        let text = read(&path, SOURCE_LIMIT)?;
        Some((file_uri(&path)?, Cow::Owned(Document::new(&text))))
    }
}

// A link (including a dangling one), device or inaccessible path must not
// be mistaken for a missing file or skipped package boundary.
fn regular_or_missing(path: &Path) -> Option<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => Some(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Some(false),
        _ => None,
    }
}

// On macOS also pin each directory during the actual open: a symlink
// substituted after a metadata check must not redirect a read.
#[cfg(target_os = "macos")]
fn open(path: &Path) -> Option<File> {
    use rustix::fs::{Mode, OFlags, open, openat};
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let mut dir = open("/", flags | OFlags::DIRECTORY, Mode::empty()).ok()?;
    for part in path.parent()?.strip_prefix("/").ok()?.iter() {
        dir = openat(&dir, part, flags | OFlags::DIRECTORY, Mode::empty()).ok()?;
    }
    Some(
        openat(&dir, path.file_name()?, flags, Mode::empty())
            .ok()?
            .into(),
    )
}

#[cfg(not(target_os = "macos"))]
fn open(path: &Path) -> Option<File> {
    File::open(path).ok()
}

fn read(path: &Path, limit: usize) -> Option<String> {
    let mut text = String::new();
    let file = open(path)?;
    let metadata = file.metadata().ok()?;
    if !metadata.is_file() || metadata.len() > limit as u64 {
        return None;
    }
    file.take(limit as u64 + 1).read_to_string(&mut text).ok()?;
    (text.len() <= limit).then_some(text)
}

// Strict local file URIs only. Decode each segment separately so encoded
// separators, dot segments, UNC paths and authorities can't change the root.
fn local_path(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file:///")?;
    if raw.len() > 16 * 1024 || raw.contains(['?', '#']) {
        return None;
    }
    let mut path = PathBuf::from(if cfg!(windows) { "" } else { "/" });
    for segment in raw.strip_suffix('/').unwrap_or(raw).split('/') {
        let mut bytes = segment.bytes();
        let mut decoded = Vec::new();
        while let Some(byte) = bytes.next() {
            decoded.push(if byte == b'%' {
                let mut hex = || (bytes.next()? as char).to_digit(16);
                (hex()? * 16 + hex()?) as u8
            } else {
                byte
            });
        }
        let part = String::from_utf8(decoded).ok()?;
        if matches!(part.as_str(), "" | "." | "..") || part.contains(['/', '\\', '\0']) {
            return None;
        }
        #[cfg(windows)]
        if path.as_os_str().is_empty() {
            if part.len() != 2 || !part.as_bytes()[0].is_ascii_alphabetic() || !part.ends_with(':')
            {
                return None;
            }
            path.push(format!("{part}/"));
            continue;
        } else if part.contains(':') || part.ends_with(['.', ' ']) {
            return None;
        }
        path.push(part);
    }
    path.is_absolute().then_some(path)
}

fn file_uri(path: &Path) -> Option<String> {
    use std::fmt::Write;
    let mut uri = String::from(if cfg!(windows) { "file:///" } else { "file://" });
    for byte in path.to_str()?.bytes() {
        if cfg!(windows) && byte == b'\\' {
            uri.push('/');
        } else if byte.is_ascii_alphanumeric() || b"/-_.~:".contains(&byte) {
            uri.push(byte as char);
        } else {
            write!(uri, "%{byte:02X}").ok()?;
        }
    }
    Some(uri)
}
