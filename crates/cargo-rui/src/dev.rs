//! Build after a quiet source change. Replacing a process is explicitly opt-in.
mod live;
mod preview;
use crate::project::{Build, Project};
use preview::Preview;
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
        match flag.to_str() {
            Some("--manifest-path") => {
                manifest =
                    Some(PathBuf::from(args.next().ok_or_else(|| {
                        io::Error::other("expected Cargo.toml path")
                    })?))
            }
            Some("--bin") => {
                bin = Some(
                    args.next()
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
    Ok((Project::new(manifest, bin)?, restart, live))
}

#[derive(Default, PartialEq)]
struct Snapshot {
    sources: BTreeMap<PathBuf, (SystemTime, u64)>,
    // Atomic replacements can preserve both length and modification time.
    assets: BTreeMap<PathBuf, Vec<u8>>,
}

impl Project {
    fn snapshot(&self) -> io::Result<Snapshot> {
        let mut files = Snapshot::default();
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
    let (project, restart, live) = parse(options)?;
    preview::watch_interrupts()?;
    eprintln!("Watching {} (Ctrl+C to stop)", project.root().display());
    if live {
        return live::run(&project);
    }
    if restart {
        eprintln!("--restart replaces the preview process; unsaved state will be lost.");
    }
    let mut preview = Preview::default();
    let mut previous = project.snapshot()?;
    let mut dirty = true;
    loop {
        if preview::interrupted() || preview.finished()? {
            return Ok(());
        }
        let current = project.snapshot()?;
        if current != previous {
            previous = current;
            dirty = true;
        } else if dirty {
            dirty = false;
            // Cargo uses timestamps; also invalidate the helper for in-place
            // replacements with an unchanged timestamp and length.
            let mut stamp = DefaultHasher::new();
            previous.assets.hash(&mut stamp);
            if let Some(path) = project.build(Build::Dev(stamp.finish()))?
                && restart
            {
                if preview::interrupted() || preview.finished()? {
                    return Ok(());
                }
                match Preview::start(&path, project.root(), None) {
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
