//! Fingerprint only the configured PNG, not every image in the source tree.
use super::Project;
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::Path,
    time::SystemTime,
};

pub(super) type Fingerprint = Option<Result<u64, String>>;

#[derive(Default)]
pub(super) struct Watch {
    cached: Option<(Stamp, Result<u64, String>)>,
}

#[derive(PartialEq)]
struct Stamp {
    path: String,
    modified: SystemTime,
    len: u64,
    #[cfg(unix)]
    identity: (u64, i64, i64),
    #[cfg(windows)]
    identity: (u64, u64),
}

fn fingerprint(value: impl Hash) -> u64 {
    let mut hash = DefaultHasher::new();
    value.hash(&mut hash);
    hash.finish()
}

impl Stamp {
    fn read(root: &Path, relative: &str) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(windows)]
        use std::os::windows::fs::MetadataExt;
        let mut path = root.to_owned();
        let mut parts = relative.split('/').peekable();
        while let Some(part) = parts.next() {
            path.push(part);
            let meta = path.symlink_metadata().ok()?;
            if parts.peek().is_none() && meta.is_file() {
                return Some(Self {
                    path: relative.to_owned(),
                    modified: meta.modified().ok()?,
                    len: meta.len(),
                    // Detect atomic saves preserving length and mtime. On Windows
                    // hash the volume/file index and immediately drop the handle.
                    #[cfg(unix)]
                    identity: (meta.ino(), meta.ctime(), meta.ctime_nsec()),
                    #[cfg(windows)]
                    identity: (
                        meta.creation_time(),
                        fingerprint(same_file::Handle::from_path(&path).ok()?),
                    ),
                });
            }
            if !meta.is_dir() {
                return None; // Never follow an intermediate symlink.
            }
        }
        None
    }
}

impl Watch {
    pub(super) fn read(&mut self, project: &Project) -> Fingerprint {
        #[cfg(target_os = "macos")]
        use crate::icon::read;
        #[cfg(not(target_os = "macos"))]
        use rui_contract::manifest::read_png as read;
        let path = project.app.icon.as_deref()?;
        Some(self.poll(project.root(), path, || read(project.root(), path)))
    }

    fn poll(
        &mut self,
        root: &Path,
        path: &str,
        read: impl FnOnce() -> io::Result<Vec<u8>>,
    ) -> Result<u64, String> {
        let stamp = Stamp::read(root, path);
        if let (Some(now), Some((previous, value))) = (&stamp, &self.cached)
            && now == previous
        {
            return value.clone();
        }
        let value = read().map(fingerprint);
        // Cache deterministic format errors, never a sharing violation or
        // failed stat: these can recover without any change to the file.
        let cacheable = match &value {
            Ok(_) => true,
            Err(e) => matches!(
                e.kind(),
                io::ErrorKind::InvalidInput | io::ErrorKind::InvalidData
            ),
        };
        let value = value.map_err(|e| e.to_string());
        self.cached = stamp
            .filter(|_| cacheable)
            .map(|stamp| (stamp, value.clone()));
        value
    }
}

#[test]
fn atomic_replacement_and_transient_read_failure_do_not_stale_the_icon() -> io::Result<()> {
    use std::fs;
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let path = root.join("app.png");
    fs::write(&path, b"one")?;
    let mut watch = Watch::default();
    let first = watch.poll(root, "app.png", || fs::read(&path)).unwrap();
    assert_eq!(
        watch.poll(root, "app.png", || panic!("reread unchanged icon")),
        Ok(first)
    );
    let next = root.join("next.png");
    fs::write(&next, b"two")?;
    fs::File::options()
        .write(true)
        .open(&next)?
        .set_modified(path.metadata()?.modified()?)?;
    fs::rename(next, &path)?;
    let denied = watch.poll(root, "app.png", || {
        Err(io::ErrorKind::PermissionDenied.into())
    });
    assert!(denied.is_err());
    let second = watch.poll(root, "app.png", || fs::read(&path)).unwrap();
    assert_ne!(first, second);
    fs::remove_file(path)
}
