//! Resolve one explicit import, never crawl a workspace or invoke Cargo.
mod dependency;
use super::{Document, Server};
use serde_json::Value;
use std::{
    borrow::Cow,
    collections::HashSet,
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
        let src = self.package_src(file)?;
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
        Some(src)
    }

    /// Resolve the package even if a path contains an invalid module directory.
    pub(super) fn package_src(&self, file: &Path) -> Option<PathBuf> {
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
            if !metadata(dir).ok()?.is_dir() {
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
        file.strip_prefix(&src).ok()?;
        let config: toml::Table = toml::from_str(&read(&manifest, MANIFEST_LIMIT)?).ok()?;
        config.get("package")?.as_table()?;
        Some(src)
    }

    // Only enumerate names, never read SVG bytes or construct a path from a
    // completion prefix. Check the entire set before filtering by prefix.
    pub(super) fn asset_keys(&self, uri: &str) -> Option<Vec<String>> {
        let root = self.source_root(&local_path(uri)?)?.join("assets");
        let mut pending = vec![(root, String::new(), 0)];
        let mut remaining = 4096_usize;
        let mut bytes = SOURCE_LIMIT;
        let mut seen = HashSet::new();
        let mut keys = Vec::new();
        while let Some((dir, prefix, depth)) = pending.pop() {
            if depth > 32 || !metadata(&dir).ok()?.is_dir() {
                return None;
            }
            asset_entries(&dir, |name, directory| {
                remaining = remaining.checked_sub(1)?;
                bytes = bytes.checked_sub(prefix.len() + name.len())?;
                // Do not descend into a nested package, even if its other
                // entries happened to be listed before its manifest.
                if name.eq_ignore_ascii_case("Cargo.toml") {
                    return None;
                }
                if directory {
                    pending.push((dir.join(name), format!("{prefix}{name}/"), depth + 1));
                } else if rui_contract::AssetKind::from_path(Path::new(name)).is_some() {
                    let key = format!("{prefix}{name}");
                    if !rui_contract::valid_asset_key(&key)
                        || !seen.insert(rui_contract::fold_asset_key(&key))
                    {
                        return None;
                    }
                    keys.push(key);
                }
                Some(())
            })?;
        }
        keys.sort_unstable();
        Some(keys)
    }
}

#[cfg(target_os = "macos")]
fn asset_entries(dir: &Path, mut visit: impl FnMut(&str, bool) -> Option<()>) -> Option<()> {
    use rustix::fs::{Dir, FileType};
    // Reuse the descriptor-relative, NOFOLLOW open for every directory.
    for entry in Dir::new(open(dir)?).ok()? {
        let entry = entry.ok()?;
        let name = entry.file_name().to_str().ok()?;
        if matches!(name, "." | "..") {
            continue;
        }
        let directory = match entry.file_type() {
            FileType::Directory => true,
            FileType::RegularFile => false,
            _ => return None,
        };
        visit(name, directory)?;
    }
    Some(())
}

#[cfg(not(target_os = "macos"))]
fn asset_entries(dir: &Path, mut visit: impl FnMut(&str, bool) -> Option<()>) -> Option<()> {
    for entry in fs::read_dir(dir).ok()? {
        let entry = entry.ok()?;
        let meta = metadata(&entry.path()).ok()?;
        if !meta.is_dir() && !meta.is_file() {
            return None;
        }
        visit(entry.file_name().to_str()?, meta.is_dir())?;
    }
    Some(())
}

use rui_syntax::valid_module_name as module_name;

pub(super) enum Target<'a> {
    Source(String, Cow<'a, Document>),
    Bundled(&'static str),
}

impl Server {
    pub(super) fn target(&self, uri: &str, modules: &[String]) -> Option<Target<'_>> {
        let src = self.workspace.source_root(&local_path(uri)?)?;
        let (binding, modules) = modules.split_first()?;
        let resolved;
        let (src, modules) = if binding == "crate" {
            (src, modules)
        } else {
            match self.workspace.dependency(&src, binding, modules)? {
                dependency::Dependency::Source(src, path) => {
                    resolved = path;
                    (src, resolved.as_slice())
                }
                dependency::Dependency::Bundled(package) => return Some(Target::Bundled(package)),
            }
        };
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
            if !metadata(&path).ok()?.is_dir()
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
                .then(|| Target::Source(key.clone(), Cow::Borrowed(doc)));
        }
        if !exists || (cfg!(unix) && path.canonicalize().ok()? != path) {
            return None;
        }
        let text = read(&path, SOURCE_LIMIT)?;
        Some(Target::Source(
            file_uri(&path)?,
            Cow::Owned(Document::new(&text)),
        ))
    }
}

fn metadata(path: &Path) -> std::io::Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    {
        // Junctions are not always reported as symlinks.
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return Err(ErrorKind::InvalidData.into());
        }
    }
    Ok(meta)
}

// A link (including a dangling one), device or inaccessible path must not
// be mistaken for a missing file or skipped package boundary.
fn regular_or_missing(path: &Path) -> Option<bool> {
    match metadata(path) {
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
pub(super) fn local_path(uri: &str) -> Option<PathBuf> {
    let path = decode_path(uri, cfg!(windows))?;
    path.is_absolute().then_some(path)
}

fn decode_path(uri: &str, windows: bool) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file:///")?;
    if raw.len() > 16 * 1024 || raw.contains(['?', '#']) || (windows && !raw.contains('/')) {
        return None;
    }
    let mut path = PathBuf::from(if windows { "" } else { "/" });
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
        if path.as_os_str().is_empty() {
            // Editors may send either c%3A or C:. Normalize only the drive,
            // not directory names (Windows also supports case-sensitive dirs).
            let [letter, b':'] = part.as_bytes() else {
                return None;
            };
            if !letter.is_ascii_alphabetic() {
                return None;
            }
            path.push(format!("{}:/", char::from(letter.to_ascii_uppercase())));
            continue;
        }
        if windows && (part.contains(':') || part.ends_with(['.', ' '])) {
            return None;
        }
        path.push(part);
    }
    Some(path)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_file_uris_require_an_absolute_local_drive() {
        for drive in ["D:", "d%3A", "D%3a"] {
            let uri = format!("file:///{drive}/%E7%A4%BA%E4%BE%8B%20App/src/Card.rui");
            assert_eq!(
                decode_path(&uri, true).as_deref(),
                Some(Path::new("D:/示例 App/src/Card.rui"))
            );
        }
        assert_eq!(
            decode_path("file:///d:/", true).as_deref(),
            Some(Path::new("D:/"))
        );
        for uri in [
            "file://host/D:/App.rui",
            "file:////host/share/App.rui",
            "file:///src/App.rui",
            "file:///D:",
            "file:///D:src/App.rui",
            "file:///1:/App.rui",
            "file:///D:/C%3A/App.rui",
            "file:///D:/App.rui%3Astream",
            "file:///D:/src./App.rui",
            "file:///D:/src%20/App.rui",
            "file:///D:/src/%2E%2e/App.rui",
            "file:///D:/src%2fApp.rui",
            "file:///D:/src%5CApp.rui",
            "file:///D:/src\\App.rui",
            "file:///D:/%00/App.rui",
            "file:///D:/%FF/App.rui",
            "file:///D:/App.rui?x",
            "file:///D:/App.rui#x",
        ] {
            assert!(decode_path(uri, true).is_none(), "{uri}");
        }
    }

    #[test]
    fn local_uri_round_trip_escapes_path_segments_once() {
        let root = if cfg!(windows) {
            "file:///C:/"
        } else {
            "file:///"
        };
        let uri = format!("{root}%E7%A4%BA%E4%BE%8B%20%23%2520/App.rui");
        let path = local_path(&uri).unwrap();
        assert!(path.ends_with("示例 #%20/App.rui"));
        assert_eq!(file_uri(&path).as_deref(), Some(uri.as_str()));
    }
}
