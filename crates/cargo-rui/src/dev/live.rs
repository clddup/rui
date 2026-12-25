//! One debug build, one preview. Never recompile or replace it after launch.
use super::{Manifests, Preview, Project, Script, icon};
use rui_syntax::live::Layout;
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

type Templates = BTreeMap<String, String>;
type Values = BTreeMap<String, Vec<String>>;

#[derive(Clone, Default, PartialEq)]
struct Fixed {
    icon: icon::Fingerprint,
    manifests: Manifests,
    script: Script,
    rust: BTreeMap<PathBuf, Vec<u8>>,
    assets: BTreeMap<PathBuf, Vec<u8>>,
}

impl Fixed {
    fn change(&self, next: &Self) -> Option<&'static str> {
        if self.assets != next.assets {
            Some("Embedded assets changed")
        } else if self.manifests.config != next.manifests.config {
            Some("Rui.toml changed")
        } else if self.manifests.cargo != next.manifests.cargo || self.rust != next.rust {
            Some("Rust or manifest changed")
        } else if !self.script.same_source(&next.script) {
            Some("Build script changed")
        } else if self.icon != next.icon {
            Some("Application icon changed")
        } else {
            None
        }
    }
}

#[derive(Default, PartialEq)]
struct Sources {
    fixed: Fixed,
    templates: Templates,
}

impl Sources {
    fn read(
        project: &Project,
        icon: &mut icon::Watch,
        include_templates: bool,
    ) -> io::Result<Self> {
        let mut files = Self::default();
        // Keep comparing raw manifest bytes, even for temporarily invalid TOML.
        // A live session never switches configuration under its running child.
        let snapshot = project.snapshot(icon)?;
        files.fixed.icon = snapshot.icon;
        files.fixed.manifests = snapshot.manifests;
        files.fixed.script = snapshot.script;
        files.fixed.assets = snapshot.assets;
        for path in snapshot.sources.into_keys() {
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
                files.fixed.rust.insert(path.clone(), fs::read(path)?);
            }
        }
        Ok(files)
    }
}

struct Signature<'a> {
    rust: (&'a str, &'a str),
    layout: Layout,
}

type Signatures<'a> = BTreeMap<String, Signature<'a>>;

struct Baseline<'a> {
    builtins: bool,
    signatures: Signatures<'a>,
    fixed: Fixed,
}

fn parse(files: &Templates, builtins: bool) -> (Signatures<'_>, io::Result<Values>) {
    let mut signatures = BTreeMap::new();
    let mut values = Ok(Values::new());
    for (name, source) in files {
        let diagnostic = |e: syn::Error| {
            let at = e.span().start();
            io::Error::other(format!("{name}:{}:{}: {e}", at.line, at.column + 1))
        };
        let result = rui_compiler::live::inspect_template(source, builtins)
            .map_err(diagnostic)
            .map(|(template, valid)| (template, valid.map_err(diagnostic)));
        proc_macro2::extra::invalidate_current_thread_spans();
        // An invalid sibling must not mask stale Rust, regardless of file order.
        // Keep collecting signatures, but never publish a partial batch.
        let (template, valid) = match result {
            Ok(template) => template,
            Err(err) => {
                if values.is_ok() {
                    values = Err(err);
                }
                continue;
            }
        };
        if let Err(error) = valid
            && values.is_ok()
        {
            values = Err(error);
        }
        // Module items may follow the component. Compare both sides of the
        // return parentheses independently of the length of live text slots.
        let range = template.template_range;
        signatures.insert(
            name.clone(),
            Signature {
                rust: (&source[..range.start], &source[range.end..]),
                layout: template.layout,
            },
        );
        if let Ok(batch) = &mut values {
            batch.insert(name.clone(), template.values);
        }
    }
    (signatures, values)
}

enum Update {
    Published,
    Rebuild(String),
}

impl Baseline<'_> {
    fn update(&self, files: &Sources, output: &Path) -> io::Result<Update> {
        let (signatures, values) = parse(&files.templates, self.builtins);
        // A rejected layout elsewhere in the batch must not mask stale Rust.
        for (name, signature) in &signatures {
            if let Some(compiled) = self.signatures.get(name)
                && compiled.rust != signature.rust
            {
                return Ok(Update::Rebuild(name.clone()));
            }
        }
        if let Some(reason) = self.fixed.change(&files.fixed) {
            return Err(io::Error::other(format!("{reason}; rebuild required")));
        }
        let values = values?;
        if !self.signatures.keys().eq(signatures.keys()) {
            return Err(io::Error::other("template file set changed"));
        }
        for (name, signature) in signatures {
            if self.signatures[&name].layout != signature.layout {
                return Err(io::Error::other(format!(
                    "{name}: changed template structure, expression or unsupported class; only text and built-in classes are live"
                )));
            }
        }
        publish(output, &values)?;
        Ok(Update::Published)
    }
}

fn publish(path: &Path, values: &Values) -> io::Result<()> {
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    serde_json::to_writer(&mut temp, values)?;
    temp.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub(super) fn run(project: &Project, accepted: &Manifests) -> io::Result<()> {
    let session = tempfile::tempdir()?;
    let dir = session.path().canonicalize()?;
    let output = dir.join("live.json");
    let snapshot = tempfile::NamedTempFile::new_in(&dir)?.into_temp_path();
    let mut icon = icon::Watch::default();
    let mut previous = Sources::read(project, &mut icon, false)?;
    // The launch options are immutable. Matching both original files pins
    // package, effective bin, registration script and app before invoking Cargo.
    if &previous.fixed.manifests != accepted {
        return Err(io::Error::other(
            "Cargo.toml or Rui.toml changed during startup; run --live again",
        ));
    }
    match &previous.fixed.script {
        Script::Unwatched => {
            return Err(io::Error::other(
                "Cannot watch build script outside regular package files; restart manually without --live",
            ));
        }
        Script::Error(error) => return Err(io::Error::other(error.clone())),
        _ => {}
    }
    if let Some(Err(error)) = &previous.fixed.icon {
        return Err(io::Error::other(error.clone()));
    }
    let executable = project
        .build(super::Build::Live(&snapshot))?
        .ok_or_else(|| io::Error::other("Build failed; fix errors and start --live again."))?;
    // We cannot know which version rustc saw if fixed inputs changed mid-build.
    if let Some(reason) = previous
        .fixed
        .change(&Sources::read(project, &mut icon, false)?.fixed)
    {
        return Err(io::Error::other(format!(
            "{reason} during build; run --live again to rebuild"
        )));
    }
    // Template edits may also have arrived during the build. The helper's
    // actual inputs are authoritative, not a second read of the source tree.
    let (builtins, templates): (bool, Templates) = serde_json::from_slice(&fs::read(&snapshot)?)
        .map_err(|e| io::Error::other(format!("no valid live snapshot from rui-build: {e}")))?;
    snapshot.close()?;
    previous.templates = templates.clone();
    let (signatures, initial) = parse(&templates, builtins);
    let baseline = Baseline {
        builtins,
        signatures,
        fixed: previous.fixed.clone(),
    };
    publish(&output, &initial?)?;
    if super::preview::interrupted() {
        return Ok(());
    }
    let mut preview = Preview::start(&executable, project, Some(&output))?;
    eprintln!("Live preview started; edit text and built-in classes without restarting.");
    let mut dirty = false;
    let mut failed = false;
    while !super::preview::interrupted() && !preview.finished()? {
        thread::sleep(Duration::from_millis(300));
        match Sources::read(project, &mut icon, true) {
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
                    Ok(Update::Published) => eprintln!("Live templates updated."),
                    Ok(Update::Rebuild(name)) => {
                        preview.stop()?;
                        return Err(io::Error::other(format!(
                            "{name}: component Rust changed. Preview stopped; run --live again to rebuild."
                        )));
                    }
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

#[cfg(test)]
mod polling;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_text_beside_a_static_icon_never_switches_uncompiled_assets() {
        let source = r#"use rui_kit::Icon;
fn Panel()->View {return (<div><Icon name="rui:search"/><text>Find</text></div>);}"#;
        let mut files = Sources::default();
        let originals = Templates::from([("Panel.rui".into(), source.into())]);
        let (signatures, _) = parse(&originals, true);
        let baseline = Baseline {
            builtins: true,
            signatures,
            fixed: Fixed::default(),
        };
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("live.json");
        let edit = source.replace("Find", "搜索");
        files.templates.insert("Panel.rui".into(), edit.clone());
        assert!(matches!(
            baseline.update(&files, &output),
            Ok(Update::Published)
        ));
        let previous = fs::read_to_string(&output).unwrap();
        assert!(previous.contains("搜索"));
        files
            .templates
            .insert("Panel.rui".into(), edit.replace("rui:search", "rui:x"));
        assert!(baseline.update(&files, &output).is_err());
        assert_eq!(fs::read_to_string(&output).unwrap(), previous);
    }

    #[test]
    fn semantic_errors_keep_signatures_but_never_publish_values() {
        let source = "struct State; fn Panel()->View {return (<div>ok</div>);}";
        let originals = Templates::from([("Panel.rui".into(), source.into())]);
        let (signatures, _) = parse(&originals, true);
        let baseline = Baseline {
            builtins: true,
            signatures,
            fixed: Fixed::default(),
        };
        let tmp = tempfile::tempdir().unwrap();
        let output = tmp.path().join("live.json");
        let mut files = Sources::default();
        let edited = source.replace("ok", "<slot/><slot/>");
        files.templates.insert("Panel.rui".into(), edited.clone());
        let Err(err) = baseline.update(&files, &output) else {
            panic!("invalid slots published")
        };
        assert!(err.to_string().contains("already consumed"));
        files.templates.insert(
            "Panel.rui".into(),
            format!("#[cfg_attr(unix,rui::init)] fn hook(){{}} {edited}"),
        );
        assert!(matches!(
            baseline.update(&files, &output),
            Ok(Update::Rebuild(_))
        ));
        assert!(!output.exists());
    }

    #[test]
    fn an_invalid_sibling_cannot_mask_modified_render_logic() {
        let source = "fn Panel() -> View { let n = 1; return (<text>{n}</text>); }";
        let originals = Templates::from([("Panel.rui".into(), source.into())]);
        let (signatures, _) = parse(&originals, true);
        let baseline = Baseline {
            builtins: true,
            signatures,
            fixed: Fixed::default(),
        };
        let tmp = tempfile::tempdir().unwrap();
        let output = tmp.path().join("live.json");
        for name in ["App.rui", "Sidebar.rui"] {
            let mut files = Sources::default();
            files.templates.insert(name.into(), "fn Invalid(".into());
            files
                .templates
                .insert("Panel.rui".into(), source.replace("n = 1", "n = 2"));
            assert!(
                matches!(baseline.update(&files, &output), Ok(Update::Rebuild(path)) if path == "Panel.rui")
            );
            assert!(!output.exists());
        }
    }
}
