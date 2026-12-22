//! One debug build, one preview. Never recompile or replace it after launch.
use super::{Preview, Project};
use rui_syntax::live::Layout;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::Duration,
};

type Templates = BTreeMap<String, String>;
type Values = BTreeMap<String, Vec<String>>;

#[derive(Default, PartialEq)]
struct Sources {
    fixed: BTreeMap<PathBuf, Vec<u8>>,
    templates: Templates,
}

impl Sources {
    fn read(project: &Project, include_templates: bool) -> io::Result<Self> {
        let mut files = Self::default();
        // Compare contents, not mtimes: an atomic editor save may preserve
        // both length and timestamp, including for the Rust inputs.
        for path in project.snapshot()?.into_keys() {
            if path.extension().is_some_and(|ext| ext == "rui") {
                if !include_templates {
                    continue;
                }
                let key = path
                    .strip_prefix(project.root())
                    .unwrap()
                    .to_str()
                    .ok_or_else(|| io::Error::other("non-UTF-8 template path"))?
                    .replace(std::path::MAIN_SEPARATOR, "/");
                files.templates.insert(key, fs::read_to_string(path)?);
            } else {
                files.fixed.insert(path.clone(), fs::read(path)?);
            }
        }
        Ok(files)
    }
}

struct Baseline {
    builtins: bool,
    layouts: BTreeMap<String, Layout>,
    fixed: BTreeMap<PathBuf, Vec<u8>>,
}

fn parse(files: &Templates, builtins: bool) -> io::Result<(BTreeMap<String, Layout>, Values)> {
    let mut layouts = BTreeMap::new();
    let mut values = Values::new();
    for (name, source) in files {
        let result = rui_compiler::live::template(source, builtins).map_err(|e| {
            let at = e.span().start();
            io::Error::other(format!("{name}:{}:{}: {e}", at.line, at.column + 1))
        });
        proc_macro2::extra::invalidate_current_thread_spans();
        let template = result?;
        layouts.insert(name.clone(), template.layout);
        values.insert(name.clone(), template.values);
    }
    Ok((layouts, values))
}

impl Baseline {
    fn update(&self, files: &Sources, output: &Path) -> io::Result<()> {
        if self.fixed != files.fixed {
            return Err(io::Error::other("Rust or manifest changed"));
        }
        if !self.layouts.keys().eq(files.templates.keys()) {
            return Err(io::Error::other("template file set changed"));
        }
        let (layouts, values) = parse(&files.templates, self.builtins)?;
        for (name, layout) in layouts {
            if self.layouts[&name] != layout {
                return Err(io::Error::other(format!(
                    "{name}: changed script, structure or unsupported class; only text and built-in classes are live"
                )));
            }
        }
        publish(output, &values)
    }
}

fn publish(path: &Path, values: &Values) -> io::Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer(&mut temp, values)?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub(super) fn run(project: &Project) -> io::Result<()> {
    let session = tempfile::tempdir()?;
    let dir = session.path().canonicalize()?;
    let output = dir.join("live.json");
    let snapshot = tempfile::NamedTempFile::new_in(&dir)?.into_temp_path();
    let mut previous = Sources::read(project, false)?;
    let executable = project
        .build(super::Build::Live(&snapshot))?
        .ok_or_else(|| io::Error::other("Build failed; fix errors and start --live again."))?;
    // We cannot know which version rustc saw if Rust inputs changed mid-build.
    if previous.fixed != Sources::read(project, false)?.fixed {
        return Err(io::Error::other(
            "Rust or manifest changed during build; run --live again",
        ));
    }
    // Template edits may also have arrived during the build. The helper's
    // actual inputs are authoritative, not a second read of the source tree.
    let (builtins, templates): (bool, Templates) = serde_json::from_slice(&fs::read(&snapshot)?)
        .map_err(|e| io::Error::other(format!("no valid live snapshot from rui-build: {e}")))?;
    snapshot.close()?;
    previous.templates = templates;
    let (layouts, initial) = parse(&previous.templates, builtins)?;
    let baseline = Baseline {
        builtins,
        layouts,
        fixed: previous.fixed.clone(),
    };
    publish(&output, &initial)?;
    let child = Command::new(executable)
        .current_dir(project.root())
        .env("RUI_LIVE_FILE", &output)
        .spawn()?;
    let mut preview = Preview(Some(child));
    eprintln!("Live preview started; edit text and built-in classes without restarting.");
    let mut dirty = false;
    let mut failed = false;
    while !preview.finished()? {
        thread::sleep(Duration::from_millis(300));
        match Sources::read(project, true) {
            Err(error) => {
                if !failed {
                    eprintln!(
                        "Live watch failed: {error}; keeping preview and retrying. If it persists, exit and run --live again."
                    );
                }
                failed = true;
                continue;
            }
            Ok(current) if current != previous => {
                previous = current;
                dirty = true;
            }
            Ok(_) if dirty => {
                match baseline.update(&previous, &output) {
                    Ok(()) => eprintln!("Live templates updated."),
                    Err(error) => eprintln!(
                        "Live update rejected: {error}. Keeping last valid preview; revert or exit and run --live again."
                    ),
                }
                dirty = false;
            }
            Ok(_) => {}
        }
        failed = false;
    }
    Ok(())
}
