//! Build after a quiet source change. Replacing a process is explicitly opt-in.
mod icon;
mod live;
mod preview;
use crate::project::{Build, Project};
use preview::Preview;
use rui_contract::manifest::read_config;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::PathBuf,
    thread,
    time::{Duration, SystemTime},
};

fn parse(options: &[OsString]) -> io::Result<(Project, bool, bool)> {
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
    Ok((
        Project::new(manifest, bin, Default::default())?,
        restart,
        live,
    ))
}

#[derive(Default, PartialEq)]
struct Snapshot {
    manifest: Vec<u8>,
    config: ConfigSnapshot,
    icon: icon::Fingerprint,
    sources: BTreeMap<PathBuf, (SystemTime, u64)>,
    // Atomic replacements can preserve both length and modification time.
    assets: BTreeMap<PathBuf, Vec<u8>>,
}

type ConfigSnapshot = Option<Result<Vec<u8>, String>>;

fn parse_snapshot(
    manifest: &[u8],
    config: &ConfigSnapshot,
) -> io::Result<rui_contract::manifest::AppConfig> {
    let config = config
        .as_ref()
        .map(|v| v.as_deref())
        .transpose()
        .map_err(|e| io::Error::other(e.clone()))?;
    Project::parse_manifest(manifest, config, Default::default()).map(|(_, app)| app)
}

impl Project {
    fn config_snapshot(&self) -> ConfigSnapshot {
        read_config(self.root())
            .transpose()
            .map(|v| v.map_err(|e| e.to_string()))
    }

    fn snapshot(&self, icon: &mut icon::Watch) -> io::Result<Snapshot> {
        let mut files = Snapshot {
            config: self.config_snapshot(),
            icon: icon.read(self),
            ..Snapshot::default()
        };
        let assets = self.root().join("src/assets");
        let mut stack = vec![
            self.manifest.clone(),
            self.root().join("build.rs"),
            self.root().join("src"),
        ];
        while let Some(path) = stack.pop() {
            let meta = match path.symlink_metadata() {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                other => other?,
            };
            if meta.is_dir() {
                for item in fs::read_dir(path)? {
                    stack.push(item?.path());
                }
            } else if meta.is_file() {
                match path.extension().and_then(|e| e.to_str()) {
                    Some("rui" | "rs" | "toml") => {
                        if path == self.manifest {
                            files.manifest = match fs::read(&path) {
                                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                                other => other?,
                            };
                        }
                        files.sources.insert(path, (meta.modified()?, meta.len()));
                    }
                    Some(ext) if ext.eq_ignore_ascii_case("svg") && path.starts_with(&assets) => {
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
    let (mut project, restart, live) = parse(options)?;
    preview::watch_interrupts()?;
    eprintln!("Watching {} (Ctrl+C to stop)", project.root().display());
    if live {
        return live::run(&project);
    }
    if restart {
        eprintln!("--restart replaces the preview process; unsaved state will be lost.");
    }
    let mut preview = Preview::default();
    let mut icon = icon::Watch::default();
    let mut previous = project.snapshot(&mut icon)?;
    let mut dirty = true;
    loop {
        if preview::interrupted() || preview.finished()? {
            return Ok(());
        }
        let current = project.snapshot(&mut icon)?;
        if current != previous {
            previous = current;
            dirty = true;
        } else if dirty {
            dirty = false;
            // Only parse after the editor goes quiet. Adopt a new icon path
            // even when it is missing, so creating it can recover the preview.
            match parse_snapshot(&previous.manifest, &previous.config) {
                Ok(app) if app != project.app => {
                    project.app = app;
                    icon = icon::Watch::default();
                    previous.icon = icon.read(&project);
                }
                Ok(_) => {}
                Err(error) => {
                    eprintln!("Invalid manifest: {error}; waiting for changes.");
                    continue;
                }
            }
            if let Some(Err(error)) = &previous.icon {
                eprintln!("Invalid application icon: {error}; waiting for changes.");
                continue;
            }
            // Cargo uses timestamps; also invalidate the helper for in-place
            // replacements with an unchanged timestamp and length.
            let mut stamp = DefaultHasher::new();
            previous.assets.hash(&mut stamp);
            previous.config.hash(&mut stamp);
            #[cfg(windows)]
            previous.icon.hash(&mut stamp);
            if let Some(path) = project.build(Build::Dev(stamp.finish()))?
                && restart
            {
                if preview::interrupted() || preview.finished()? {
                    return Ok(());
                }
                // Do not replace a healthy preview with an unvalidated icon
                // if the file or configuration changed during a long build.
                if icon.read(&project) != previous.icon
                    || project.config_snapshot() != previous.config
                    || fs::read(&project.manifest).as_deref().ok() != Some(&previous.manifest)
                {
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
