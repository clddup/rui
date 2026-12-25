//! Cargo build helper. This crate does not link the desktop runtime.
mod assets;
mod cache;
mod mapping;
#[cfg(test)]
mod pipeline_tests;
#[cfg(windows)]
mod windows;
pub use rui_compiler::{Compiler, ElementSpec, control_specs};
use rui_sourcemap::SourceMap;

use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

/// Compile `src/**/*.rui` for the calling package. Use from its `build.rs`.
pub fn build() -> io::Result<()> {
    run(None)
}

/// Use an explicit vocabulary and utility aliases for every component in this crate.
pub fn build_with(compiler: &Compiler) -> io::Result<()> {
    run(Some(compiler))
}

fn run(compiler: Option<&Compiler>) -> io::Result<()> {
    println!(
        "cargo:rustc-env=RUI_BUILD_VERSION={}",
        env!("CARGO_PKG_VERSION")
    );
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-env-changed=RUI_DEV_ASSETS");
    println!("cargo:rerun-if-env-changed=RUI_LIVE_PACKAGE");
    println!("cargo:rerun-if-env-changed=RUI_EXPLAIN");
    let mut snapshot = None;
    if env::var("PROFILE").as_deref() == Ok("debug")
        && let Some(package) = env::var_os("RUI_LIVE_PACKAGE")
        && let Some(root) = env::var_os("CARGO_MANIFEST_DIR")
        && Path::new(&root).canonicalize()? == Path::new(&package)
    {
        // A new session must capture the exact inputs, even if Cargo would
        // otherwise consider the previous live build fresh.
        println!("cargo:rerun-if-env-changed=RUI_LIVE_SNAPSHOT");
        snapshot = Some(PathBuf::from(
            env::var_os("RUI_LIVE_SNAPSHOT")
                .ok_or_else(|| io::Error::other("missing RUI_LIVE_SNAPSHOT"))?,
        ));
    }
    let out = env::var_os("OUT_DIR")
        .ok_or_else(|| io::Error::other("rui-build requires Cargo's OUT_DIR"))?;
    let out = PathBuf::from(out);
    let app = application_config()?;
    let mut report = env::var_os("RUI_EXPLAIN")
        .filter(|v| !v.is_empty() && v != "0")
        .map(|_| Report::default());
    build_tree_with_report(
        compiler,
        Path::new("src"),
        &out.join("rui"),
        snapshot.as_deref(),
        report.as_mut(),
    )?;
    if let Some(report) = report {
        for line in report.lines() {
            println!("cargo:warning=Rui plan: {line}");
        }
    }
    let package = env::var("CARGO_PKG_NAME").map_err(io::Error::other)?;
    println!(
        "cargo:rustc-env=RUI_APP_NAME={}",
        app.name.as_deref().unwrap_or(&package)
    );
    println!(
        "cargo:rustc-env=RUI_APP_IDENTIFIER={}",
        app.identifier.as_deref().unwrap_or_default()
    );
    #[cfg(windows)]
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        windows::embed(&out, &app)?;
    }
    Ok(())
}

fn application_config() -> io::Result<rui_contract::manifest::AppConfig> {
    use rui_contract::manifest::{AppConfig, CONFIG_FILE, read_config};
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-env-changed=RUI_BUNDLE_METADATA");
    let root = Path::new(".");
    let config = read_config(root)?;
    let cargo = rui_contract::manifest::read_cargo(root)?;
    // A missing watched file always invalidates Cargo's fingerprint. Track first
    // creation for applications, but don't invalidate every dependent UI library.
    if config.is_some()
        || cargo.contains_key("bin")
        || root.join("src/main.rs").is_file()
        || root.join("src/bin").is_dir()
    {
        println!("cargo:rerun-if-changed={CONFIG_FILE}");
    }
    let mut overrides = AppConfig::default();
    if let Ok(metadata) = env::var("RUI_BUNDLE_METADATA") {
        let (package, name, identifier, icon): (PathBuf, String, Option<String>, Option<String>) =
            serde_json::from_str(&metadata)?;
        if root.canonicalize()? == package {
            overrides = AppConfig {
                name: Some(name),
                identifier,
                icon,
            };
        }
    }
    AppConfig::from_manifests(&cargo, config.as_deref(), overrides)
}

#[derive(Default)]
struct Report(Vec<(PathBuf, rui_compiler::Optimization)>);

impl Report {
    fn lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let (mut stateful, mut projected, mut retained, mut automatic, mut leaves) =
            (0, 0, 0, 0, 0);
        let mut routed = 0;
        let mut text_values = 0;
        for (path, decision) in &self.0 {
            let pos = decision.span.start();
            stateful += usize::from(decision.stateful);
            projected += usize::from(decision.projected);
            retained += usize::from(decision.retained);
            automatic += usize::from(decision.automatic_texts != 0);
            routed += usize::from(decision.routed_click);
            leaves += decision.automatic_texts;
            text_values += decision.text_values;
            lines.push(format!(
                "{}:{}:{} stateful={} projection={} retained={} text-leaves={} routed-click={} text-values={} ({}) text-fields={} text-candidates={} owned-values={}",
                path.display(),
                pos.line,
                pos.column + 1,
                decision.stateful,
                decision.projected,
                decision.retained,
                decision.automatic_texts,
                decision.routed_click,
                decision.text_values,
                decision.reason,
                decision.text_fields,
                decision.text_candidates,
                decision.owned_values
            ));
        }
        lines.push(format!("stateful={stateful} stateless={} projection={projected} retained={retained} automatic={automatic} text-leaves={leaves} routed-click={routed} text-values={text_values}", self.0.len()-stateful));
        lines
    }
}

#[cfg(test)]
fn build_tree(
    custom: Option<&Compiler>,
    src: &Path,
    out: &Path,
    snapshot: Option<&Path>,
) -> io::Result<usize> {
    build_tree_with_report(custom, src, out, snapshot, None)
}

fn build_tree_with_report(
    custom: Option<&Compiler>,
    src: &Path,
    out: &Path,
    snapshot: Option<&Path>,
    mut report: Option<&mut Report>,
) -> io::Result<usize> {
    let mut compiled = 0;
    let mut sources = std::collections::BTreeMap::new();
    let mut components = Vec::new();
    let mut modules = discover(src, "", &mut components)?;
    check_outputs(&components)?;
    let mut dynamic_styles = false;
    let mut outputs = Vec::new();
    let mut keys = Vec::new();
    let mut manifest = String::from("&[\n");
    for (index, (key, bytes)) in assets::discover(src)?.into_iter().enumerate() {
        // Never re-open the input after validation. Relative includes resolve
        // from this manifest, not the application or its working directory.
        let (_, ext) = key.rsplit_once('.').expect("collected asset extension");
        let file = format!("{index}.{}", ext.to_ascii_lowercase());
        outputs.push((out.join(&file), bytes));
        manifest.push_str(&format!(
            "    ({key:?}, include_bytes!({file:?}) as &[u8]),\n"
        ));
        keys.push(key);
    }
    manifest.push_str("]\n");
    outputs.push((out.join("assets.generated.rs"), manifest.into_bytes()));
    // Checking a literal must not expand all embedded bytes at every call.
    outputs.push((
        out.join("asset_keys.generated.rs"),
        format!("&{keys:?}\n").into_bytes(),
    ));
    // An explicit vocabulary can change at runtime without a relink. For a
    // single component there are no siblings to reuse on template edits.
    let mut cache = if report.is_none() && custom.is_none() && cache::worthwhile(&components) {
        cache::Cache::open(src, out, snapshot.is_some(), &keys)
    } else {
        None
    };
    let default;
    let compiler = match custom {
        Some(compiler) => compiler,
        None => {
            default = Compiler::default();
            &default
        }
    };
    let mut errors = Vec::new();
    for (path, relative) in components {
        let source = fs::read_to_string(&path).map_err(|error| {
            io::Error::new(error.kind(), format!("{}: {error}", path.display()))
        })?;
        let depth = Path::new(&relative).components().count();
        let key = snapshot.map(|_| format!("src/{}.rui", relative.trim_end_matches(".rs")));
        let generated = out.join(&relative);
        let input = cache.as_ref().map(|c| c.input(&relative, &source));
        if let Some((cache, input)) = cache.as_mut().zip(input.as_ref())
            && let Some(dynamic) = cache.reuse(input, &generated)
        {
            dynamic_styles |= dynamic;
        } else {
            compiled += 1;
            match compile(compiler, &path, &source, depth, key.as_deref()) {
                Ok(component) => {
                    if let Some(report) = report.as_mut() {
                        report.0.push((path, component.decision));
                    }
                    let map = component.map.encode()?;
                    let rust = component.rust.into_bytes();
                    dynamic_styles |= component.dynamic_styles;
                    if let Some((cache, input)) = cache.as_mut().zip(input) {
                        cache.record(input, component.dynamic_styles, &rust, &map);
                    }
                    outputs.push((generated.with_extension("rs.map"), map));
                    outputs.push((generated, rust));
                }
                Err(error) => errors.push(error.to_string()),
            }
        }
        if let Some(key) = key {
            sources.insert(key, source);
        }
    }
    if !errors.is_empty() {
        return Err(io::Error::other(errors.join("\n")));
    }
    if dynamic_styles {
        let table = compiler.utility_table().map_err(io::Error::other)?;
        modules.push_str(&prettyplease::unparse(&table));
    }
    // No generated file is touched until every component and map is ready.
    // Publish the index last: deleted modules are no longer included.
    outputs.push((out.join("components.generated.rs"), modules.into_bytes()));
    for (path, data) in outputs {
        write_changed(&path, &data)?;
    }
    if let Some(path) = snapshot {
        let data = (compiler.live_builtin_classes(), sources);
        fs::write(path, serde_json::to_vec(&data)?)?;
    }
    if let Some(cache) = cache {
        cache.save();
    }
    Ok(compiled)
}

fn write_changed(path: &Path, data: &[u8]) -> io::Result<()> {
    match fs::read(path) {
        Ok(old) if old == data => return Ok(()),
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, data)
}

fn module_name(path: &Path, name: &std::ffi::OsStr) -> io::Result<String> {
    let name = name.to_str().unwrap_or_default();
    if !rui_compiler::syntax::valid_module_name(name) {
        return Err(io::Error::other(format!(
            "{}: invalid Rust module name",
            path.display()
        )));
    }
    Ok(name.to_owned())
}

// Cargo's output volume can be case-insensitive even when src is not.
fn check_outputs(components: &[(PathBuf, String)]) -> io::Result<()> {
    let mut seen = std::collections::HashMap::new();
    for (path, relative) in components {
        if let Some(previous) = seen.insert(relative.to_uppercase(), path) {
            return Err(io::Error::other(format!(
                "conflicting Rui output paths (case-insensitive): {} and {}",
                previous.display(),
                path.display()
            )));
        }
    }
    Ok(())
}

fn discover(
    src: &Path,
    prefix: &str,
    components: &mut Vec<(PathBuf, String)>,
) -> io::Result<String> {
    let mut entries = fs::read_dir(src)?.collect::<io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    let mut modules = String::new();
    let mut names = std::collections::HashMap::new();
    for entry in entries {
        let path = entry.path();
        let kind = entry.file_type()?;
        let (name, body) = if kind.is_dir() {
            let dir = entry.file_name();
            let nested = discover(
                &path,
                &format!("{prefix}{}/", dir.to_string_lossy()),
                components,
            )?;
            if nested.is_empty() {
                continue;
            }
            (module_name(&path, &dir)?, nested)
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext == "rui") {
            let name = module_name(&path, path.file_stem().unwrap())?;
            if !name.starts_with(char::is_uppercase) {
                return Err(io::Error::other(format!(
                    "{}: component names must start with an uppercase letter",
                    path.display()
                )));
            }
            let relative = format!("{prefix}{name}.rs");
            let include = format!("include!({relative:?});");
            components.push((path.clone(), relative));
            (name, include)
        } else {
            continue;
        };
        if let Some(previous) = names.insert(name.clone(), path.clone()) {
            return Err(io::Error::other(format!(
                "duplicate Rui module `{name}`: {} and {}",
                previous.display(),
                path.display()
            )));
        }
        modules.push_str(&format!(
            "#[allow(non_snake_case)] pub mod {name} {{\n{body}\n}}\n"
        ));
    }
    Ok(modules)
}

#[derive(Debug)]
struct Compiled {
    rust: String,
    map: SourceMap,
    dynamic_styles: bool,
    decision: rui_compiler::Optimization,
}

fn compile(
    compiler: &Compiler,
    path: &Path,
    source: &str,
    depth: usize,
    live: Option<&str>,
) -> io::Result<Compiled> {
    let diagnostic = |err: syn::Error| {
        let pos = err.span().start();
        io::Error::other(format!(
            "{}:{}:{}: {err}",
            path.display(),
            pos.line,
            pos.column + 1
        ))
    };
    let mut component = match live {
        Some(key) => compiler.analyze_live(source, key),
        None => compiler.analyze(source),
    }
    .map_err(diagnostic)?;
    let expected = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| io::Error::other("invalid component path"))?;
    rui_compiler::syntax::check_name(&component.name, expected).map_err(diagnostic)?;
    component.source_path = path.display().to_string();
    let (file, decision) = compiler
        .generate_shared_explained(&component, depth)
        .map_err(diagnostic)?;
    let rust = prettyplease::unparse(&file);
    let map = mapping::generate(
        std::path::absolute(path)?,
        source,
        component.root.tag.span(),
        &file,
        &rust,
    );
    Ok(Compiled {
        rust,
        map,
        decision,
        dynamic_styles: component.dynamic_styles,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_slot_calls_map_back_to_their_original_expressions() {
        let source = r#"fn App()->View {return (
            <Card>{tick()}<fill name="side">{tick()}</fill>{tick()}</Card>);}"#;
        for live in [None, Some("src/App.rui")] {
            let Compiled { rust, map, .. } = compile(
                &Compiler::default(),
                Path::new("src/App.rui"),
                source,
                1,
                live,
            )
            .unwrap();
            assert_eq!(
                rust.match_indices("tick")
                    .map(|(at, _)| map.resolve(at..at + 4).unwrap().start)
                    .collect::<Vec<_>>(),
                source
                    .match_indices("tick")
                    .map(|(at, _)| at)
                    .collect::<Vec<_>>()
            );
        }
    }

    #[test]
    fn repeated_values_and_normalized_attributes_point_to_their_own_source_tokens() {
        let source = "fn App() -> View { return (<div>中文<Card onEdit={props.edit} x={false}/><Card x={false}/></div>); }";
        let Compiled { rust, map, .. } =
            compile(&Compiler::default(), Path::new("App.rui"), source, 1, None).unwrap();
        let values: Vec<_> = rust
            .match_indices("false")
            .map(|(start, text)| map.resolve(start..start + text.len()).unwrap().start)
            .collect();
        assert_eq!(
            values,
            source
                .match_indices("false")
                .map(|(at, _)| at)
                .collect::<Vec<_>>()
        );
        let name = rust.find("on_edit").unwrap();
        let range = map.resolve(name..name + 7).unwrap();
        assert_eq!(&source[range], "onEdit");
        let props = rust.find("Card::Props").unwrap();
        assert_eq!(
            map.resolve(props..props + 11).unwrap().start,
            source.find("Card").unwrap()
        );
    }

    #[test]
    fn formatted_import_does_not_erase_later_template_diagnostics() {
        let source = "use crate::{Card};\nfn App() -> View { return (<Card value={false}/>); }";
        let Compiled { rust, map, .. } =
            compile(&Compiler::default(), Path::new("App.rui"), source, 1, None).unwrap();
        let start = rust.find("false").unwrap();
        let original = map.resolve(start..start + 5).unwrap();
        assert_eq!(&source[original], "false");
    }

    #[test]
    fn formatting_a_local_block_does_not_erase_later_source_locations() {
        for state in ["", "#[derive(Default)] struct State;"] {
            let source = format!(
                "{state}\nfn App() -> View {{\n    if ready() {{ log(); }};\n    let n: u32 = false;\n    return (<Card value={{false}}/>);\n}}"
            );
            let Compiled { rust, map, .. } =
                compile(&Compiler::default(), Path::new("App.rui"), &source, 1, None).unwrap();
            let positions: Vec<_> = rust
                .match_indices("false")
                .map(|(start, text)| {
                    map.resolve(start..start + text.len())
                        .map(|range| range.start)
                })
                .collect();
            assert_eq!(
                positions,
                [source.find("false"), source.rfind("false")],
                "{rust}"
            );
        }
    }

    #[test]
    fn registry_paths_do_not_claim_source_offsets_from_another_parse() {
        let source = "fn App() -> View { return (<div><text>Example</text></div>); }";
        let Compiled { rust, map, .. } =
            compile(&Compiler::default(), Path::new("App.rui"), source, 1, None).unwrap();
        let name = rust.find("container").unwrap();
        assert!(map.resolve(name..name + 9).is_none());
        let props = name + "container::".len();
        assert_eq!(
            map.resolve(props..props + 5),
            source.find("div").map(|start| start..start + 3)
        );
    }

    #[test]
    fn both_build_modes_check_the_component_name_at_its_declaration() {
        for live in [None, Some("src/App.rui")] {
            let err = compile(
                &Compiler::default(),
                Path::new("src/App.rui"),
                "\nfn Other() -> View { return (<div/>); }",
                1,
                live,
            )
            .unwrap_err();
            assert!(err.to_string().contains("App.rui:2:4: 组件函数 `Other`"));
        }
    }

    #[test]
    fn diagnostic_refers_to_original_template_after_module_items() {
        let error = compile(
            &Compiler::default(),
            Path::new("src/App.rui"),
            "struct State;\nfn App() -> View {\nreturn (\n<div>\n  <text typo={2}/>\n</div>); }",
            1,
            None,
        )
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "src/App.rui:5:9: unknown attribute `typo` on <text>"
        );
    }
}
