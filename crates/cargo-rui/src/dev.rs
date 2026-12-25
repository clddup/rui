//! Build after a quiet source change. Replacing a process is explicitly opt-in.
mod icon;
mod live;
mod preview;
#[cfg(test)]
mod tests;
use crate::project::{Build, Project};
use preview::Preview;
use rui_contract::manifest::read_config;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::{Component, Path, PathBuf},
    thread,
    time::{Duration, SystemTime},
};

struct Options {
    manifest: PathBuf,
    bin_override: Option<String>,
    restart: bool,
    live: bool,
}

fn parse(options: &[OsString]) -> io::Result<Options> {
    let mut manifest = None;
    let mut bin = None;
    let mut restart = false;
    let mut live = false;
    let mut args = options.iter();
    while let Some(flag) = args.next() {
        let mut value = || {
            args.next()
                .filter(|s| !s.is_empty() && !s.as_encoded_bytes().starts_with(b"-"))
        };
        match flag.to_str() {
            Some("--manifest-path") => {
                manifest =
                    Some(PathBuf::from(value().ok_or_else(|| {
                        io::Error::other("expected Cargo.toml path")
                    })?))
            }
            Some("--bin") => {
                bin = Some(
                    value()
                        .and_then(|s| s.to_str())
                        .ok_or_else(|| io::Error::other("expected binary name"))?
                        .to_owned(),
                )
            }
            Some("--restart") => restart = true,
            Some("--live") => live = true,
            _ => return Err(io::Error::other(format!("unexpected option {flag:?}"))),
        }
    }
    if restart && live {
        return Err(io::Error::other(
            "--live and --restart are mutually exclusive",
        ));
    }
    // Do not let Cargo walk up to an unrelated package and run its build script.
    let manifest = manifest.unwrap_or_else(|| PathBuf::from("Cargo.toml"));
    if !manifest.try_exists()? {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            format!(
                "{} not found; pass --manifest-path <package/Cargo.toml>",
                manifest.display()
            ),
        ));
    }
    Ok(Options {
        manifest: manifest.canonicalize()?,
        bin_override: bin,
        restart,
        live,
    })
}

#[derive(Default, PartialEq)]
struct Snapshot {
    manifests: Manifests,
    script: Script,
    icon: icon::Fingerprint,
    sources: BTreeMap<PathBuf, (SystemTime, u64)>,
    // Atomic replacements can preserve both length and modification time.
    assets: BTreeMap<PathBuf, Vec<u8>>,
}

// Compare the bytes, not a partial parse of whichever file changed last.
// A live session pins these for its entire lifetime.
#[derive(Clone, Default, PartialEq)]
struct Manifests {
    cargo: Vec<u8>,
    config: Option<Result<Vec<u8>, String>>,
}

impl Manifests {
    fn read(path: &Path) -> io::Result<Self> {
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || linked(&meta) {
            return Err(io::Error::other("expected a regular package manifest"));
        }
        Ok(Self {
            cargo: fs::read(path)?,
            config: read_config(path.parent().unwrap())
                .transpose()
                .map(|v| v.map_err(|e| e.to_string())),
        })
    }

    fn project(&self, options: &Options) -> io::Result<Project> {
        let config = self
            .config
            .as_ref()
            .map(|v| v.as_deref())
            .transpose()
            .map_err(|e| io::Error::other(e.clone()))?;
        Project::from_manifests(
            &options.manifest,
            options.bin_override.as_deref(),
            &self.cargo,
            config,
            Default::default(),
        )
    }
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        // Junctions are reparse points, but not always reported as symlinks.
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

#[derive(Clone, Default, PartialEq, Hash)]
enum Script {
    #[default]
    Absent,
    File {
        path: PathBuf,
        modified: SystemTime,
        bytes: Vec<u8>,
    },
    Unwatched,
    Error(String),
}

impl Script {
    fn same_source(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::File { bytes, path, .. },
                Self::File {
                    bytes: prior,
                    path: old,
                    ..
                },
            ) => path == old && bytes == prior,
            _ => self == other,
        }
    }

    // Cargo may rerun an old build-script executable without recompiling it.
    // A backdated script can be newer than the old source yet still predate
    // Cargo's output. Use the end of the last attempt as a conservative bound.
    fn stale_against(&self, previous: &Self, built: Option<SystemTime>) -> bool {
        matches!((self, previous),
            (Self::File {path, modified, bytes}, Self::File {path: old, modified: then, bytes: prior})
                if path == old && bytes != prior
                    && (modified <= then || built.is_some_and(|end| *modified <= end)))
    }

    fn read(project: &Project) -> Self {
        let Some(relative) = &project.build_script else {
            return Self::Absent;
        };
        // Do not canonicalize first: a missing file must still be watched,
        // and neither a parent traversal nor a link authorizes another tree.
        let mut path = project.root().to_owned();
        let mut parts = relative.components().peekable();
        while let Some(part) = parts.next() {
            match part {
                Component::CurDir => continue,
                Component::Normal(name) => path.push(name),
                _ => return Self::Unwatched,
            }
            let meta = match path.symlink_metadata() {
                Ok(meta) => meta,
                Err(e) if e.kind() == io::ErrorKind::NotFound => return Self::Absent,
                Err(e) => return Self::Error(e.to_string()),
            };
            if linked(&meta) {
                return Self::Unwatched;
            }
            if parts.peek().is_none() && meta.is_file() {
                return meta
                    .modified()
                    .and_then(|modified| {
                        let bytes = fs::read(&path)?;
                        Ok(Self::File {
                            path,
                            modified,
                            bytes,
                        })
                    })
                    .unwrap_or_else(|e| Self::Error(e.to_string()));
            }
            if !meta.is_dir() {
                return Self::Unwatched;
            }
        }
        Self::Unwatched
    }
}

impl Project {
    fn snapshot(&self, icon: &mut icon::Watch) -> io::Result<Snapshot> {
        let mut files = Snapshot {
            manifests: Manifests::read(&self.manifest)?,
            script: Script::read(self),
            icon: icon.read(self),
            ..Snapshot::default()
        };
        let assets = self.root().join("src/assets");
        let mut stack = vec![self.root().join("src")];
        while let Some(path) = stack.pop() {
            let meta = match path.symlink_metadata() {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                other => other?,
            };
            if linked(&meta) {
                continue;
            }
            if meta.is_dir() {
                for item in fs::read_dir(path)? {
                    stack.push(item?.path());
                }
            } else if meta.is_file() {
                match path.extension().and_then(|e| e.to_str()) {
                    Some("rui" | "rs" | "toml") => {
                        files.sources.insert(path, (meta.modified()?, meta.len()));
                    }
                    Some(_)
                        if path.starts_with(&assets)
                            && rui_contract::AssetKind::from_path(&path).is_some() =>
                    {
                        let bytes = match fs::read(&path) {
                            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                            other => other?,
                        };
                        files.assets.insert(path, bytes);
                    }
                    _ => {}
                }
            }
        }
        Ok(files)
    }
}

pub fn run(options: &[OsString]) -> io::Result<()> {
    let options = parse(options)?;
    let mut accepted = Manifests::read(&options.manifest)?;
    let mut project = accepted.project(&options)?;
    preview::watch_interrupts()?;
    eprintln!("Watching {} (Ctrl+C to stop)", project.root().display());
    if options.live {
        return live::run(&project, &accepted);
    }
    if options.restart {
        eprintln!("--restart replaces the preview process; unsaved state will be lost.");
    }
    let mut preview = Preview::default();
    let mut icon = icon::Watch::default();
    let mut previous = project.snapshot(&mut icon)?;
    let mut last_script = previous.script.clone();
    let mut script_build_end = None;
    let mut dirty = true;
    let mut failed = false;
    loop {
        if preview::interrupted() || preview.finished()? {
            return Ok(());
        }
        let current = match project.snapshot(&mut icon) {
            Ok(snapshot) => snapshot,
            Err(error) => {
                if !failed {
                    eprintln!("Dev watch failed: {error}; keeping preview and retrying.");
                }
                failed = true;
                thread::sleep(Duration::from_millis(300));
                continue;
            }
        };
        failed = false;
        if current != previous {
            previous = current;
            dirty = true;
        } else if dirty {
            dirty = false;
            // Adopt every derived path together after a quiet save. Poll
            // again before building so the new script and icon are stable.
            if accepted != previous.manifests {
                match previous.manifests.project(&options) {
                    Ok(next) => {
                        project = next;
                        accepted = previous.manifests.clone();
                        dirty = true;
                    }
                    Err(error) => eprintln!("Invalid manifest: {error}; waiting for changes."),
                }
                continue;
            }
            match &previous.script {
                script if script.stale_against(&last_script, script_build_end) => {
                    eprintln!(
                        "Build script changed without a newer timestamp; keeping preview. Save the script with a new timestamp or clean and rebuild manually."
                    );
                    continue;
                }
                Script::Unwatched => eprintln!(
                    "Build script not watched (expected a package-local regular file); restart manually after changes."
                ),
                Script::Error(error) => {
                    eprintln!("Cannot read build script: {error}; waiting for changes.");
                    continue;
                }
                _ => {}
            }
            if let Some(Err(error)) = &previous.icon {
                eprintln!("Invalid application icon: {error}; waiting for changes.");
                continue;
            }
            // Cargo uses timestamps; also invalidate the helper for in-place
            // replacements with an unchanged timestamp and length.
            let mut stamp = DefaultHasher::new();
            previous.assets.hash(&mut stamp);
            previous.manifests.config.hash(&mut stamp);
            previous.script.hash(&mut stamp);
            #[cfg(windows)]
            previous.icon.hash(&mut stamp);
            let result = project.build(Build::Dev(stamp.finish()));
            // Cargo may already have compiled the script even on a failed link.
            if matches!(previous.script, Script::File { .. }) {
                last_script = previous.script.clone();
                script_build_end = Some(SystemTime::now());
            }
            let built = match result {
                Ok(built) => built,
                Err(error) => {
                    eprintln!("Build failed: {error}; keeping preview and waiting for changes.");
                    continue;
                }
            };
            if let Some(path) = built
                && options.restart
            {
                if preview::interrupted() || preview.finished()? {
                    return Ok(());
                }
                // A build is stale if it raced any observed input, including
                // a package rename even when the selected bin did not change.
                if !project.snapshot(&mut icon).is_ok_and(|now| now == previous) {
                    dirty = true;
                    continue;
                }
                match Preview::start(&path, &project, None) {
                    Ok(next) => {
                        preview.stop()?;
                        preview = next;
                    }
                    Err(error) => eprintln!(
                        "Cannot start {}: {error}; keeping previous preview",
                        path.display()
                    ),
                }
            }
        }
        thread::sleep(Duration::from_millis(300));
    }
}
