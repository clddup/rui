use super::*;
use rui_sourcemap::Document;
use std::time::{Duration, SystemTime};

#[test]
fn failed_batch_reports_multiple_sources_without_partial_publication() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src");
    let out = dir.path().join("out/rui");
    let build = || build_tree(None, &src, &out, None);
    fs::create_dir_all(src.join("widgets"))?;
    fs::write(
        src.join("App.rui"),
        "fn App() -> View { return (\n<text>old</text>\n); }",
    )?;
    build()?;
    let snapshot = || {
        ["App.rs", "App.rs.map", "components.generated.rs"].map(|f| fs::read(out.join(f)).unwrap())
    };
    let before = snapshot();
    fs::write(
        src.join("App.rui"),
        "fn App() -> View { return (\n<text>new</text>\n); }",
    )?;
    fs::write(
        src.join("widgets/Panel.rui"),
        "fn Panel() -> View { return (\n<div typo={2}/>\n); }",
    )?;
    fs::write(
        src.join("Card.rui"),
        "fn Card() -> View { return (\n<text></div>\n); }",
    )?;
    let message = build().unwrap_err().to_string();
    let first = message.find("Card.rui:2:9: expected </text>").unwrap();
    let second = message.find("Panel.rui:2:6: unknown attribute").unwrap();
    assert!(first < second);
    assert_eq!(before, snapshot());
    assert!(!out.join("Card.rs").exists());
    fs::write(
        src.join("widgets/Panel.rui"),
        "fn Panel() -> View { return (\n<div/>\n); }",
    )?;
    fs::write(
        src.join("Card.rui"),
        "fn Card() -> View { return (\n<text/>\n); }",
    )?;
    build()?;
    assert_ne!(before, snapshot());
    assert!(fs::read_to_string(out.join("App.rs"))?.contains("new"));
    assert!(fs::read_to_string(out.join("components.generated.rs"))?.contains("widgets/Panel.rs"));
    fs::remove_file(src.join("widgets/Panel.rui"))?;
    build()?;
    assert!(!fs::read_to_string(out.join("components.generated.rs"))?.contains("widgets"));
    Ok(())
}

#[test]
fn unchanged_files_keep_their_mtime_and_whitespace_refreshes_only_the_map() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src");
    let out = dir.path().join("out/rui");
    let build = || build_tree(None, &src, &out, None);
    fs::create_dir_all(&src)?;
    fs::write(
        src.join("App.rui"),
        "fn App() -> View { return (\n<Card value={false}/>\n); }",
    )?;
    fs::write(
        src.join("Other.rui"),
        "fn Other() -> View { return (\n<div/>\n); }",
    )?;
    build()?;
    let paths = [
        "App.rs.map",
        "App.rs",
        "Other.rs",
        "Other.rs.map",
        "components.generated.rs",
    ]
    .map(|name| out.join(name));
    // Use an old sentinel so the test does not depend on clock resolution.
    let sentinel = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    for file in &paths {
        fs::File::options()
            .write(true)
            .open(file)?
            .set_modified(sentinel)?;
    }
    let changed = || {
        paths
            .each_ref()
            .map(|path| fs::metadata(path).unwrap().modified().unwrap() != sentinel)
    };
    build()?;
    assert_eq!(changed(), [false; 5]);
    fs::write(
        src.join("App.rui"),
        "\nfn App() -> View { return (\n<Card value={false}/>\n); }",
    )?;
    assert!(Document::load(&paths[1]).is_err());
    build()?;
    assert_eq!(changed(), [true, false, false, false, false]);
    let offset = fs::read_to_string(&paths[1])?.find("false").unwrap();
    let doc = Document::load(&paths[1])?;
    let pos = doc.locate(offset..offset + 5).unwrap();
    assert_eq!((pos.line, pos.column), (3, 14));
    fs::write(&paths[0], "not a map")?;
    assert!(Document::load(&paths[1]).is_err());
    build()?;
    Document::load(&paths[1])?;
    fs::write(
        src.join("App.rui"),
        "fn App() -> View { return (\n<Card value={true}/>\n); }",
    )?;
    build()?;
    assert_eq!(changed(), [true, true, false, false, false]);
    Ok(())
}

#[test]
fn nested_components_share_one_sorted_table_and_update_only_the_index() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src");
    let out = dir.path().join("out");
    fs::create_dir_all(src.join("widgets/nested"))?;
    let source =
        "fn Card() -> View { return (<div class={props.theme} style={{ width: props.w }}/>); }";
    fs::write(src.join("App.rui"), source.replace("fn Card", "fn App"))?;
    fs::write(src.join("widgets/nested/Card.rui"), source)?;
    fs::write(
        src.join("Fixed.rui"),
        "fn Fixed() -> View { return (\n<div/>\n); }",
    )?;
    let mut compiler = Compiler::default();
    compiler.utility("z-pane", "crate::pane").unwrap();
    compiler.class("a-frame", "p-2").unwrap();
    build_tree(Some(&compiler), &src, &out, None)?;
    let read = |name| fs::read_to_string(out.join(name));
    let index = read("components.generated.rs")?;
    assert_eq!(index.matches("static __RUI_UTILITIES").count(), 1);
    assert!(index.find("a-frame").unwrap() < index.find("z-pane").unwrap());
    assert!(!read("Fixed.rs")?.contains("__RUI_UTILITIES"));
    let card = read("widgets/nested/Card.rs")?;
    assert!(card.contains("use super::super::super::__RUI_UTILITIES;"));
    assert!(read("App.rs")?.contains("use super::__RUI_UTILITIES;"));
    assert!(!card.contains("z-pane"));
    let doc = Document::load(&out.join("widgets/nested/Card.rs"))?;
    for (generated, original) in [("inline(", "width"), ("props.w", "props.w")] {
        let at = card.find(generated).unwrap();
        let pos = doc.locate(at..at + 1).unwrap();
        assert_eq!(pos.column, source.find(original).unwrap() + 1);
    }
    compiler.class("another", "flex").unwrap();
    build_tree(Some(&compiler), &src, &out, None)?;
    assert_eq!(card, read("widgets/nested/Card.rs")?);
    assert!(read("components.generated.rs")?.contains("another"));

    fs::remove_file(src.join("widgets/nested/Card.rui"))?;
    fs::write(
        src.join("App.rui"),
        "fn App() -> View { return (\n<div/>\n); }",
    )?;
    build_tree(Some(&compiler), &src, &out, None)?;
    assert!(!read("components.generated.rs")?.contains("__RUI_UTILITIES"));
    Ok(())
}

#[test]
fn cache_cost_gate_and_case_folded_outputs() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("Item.rui");
    let components: Vec<_> = (0..64)
        .map(|i| (path.clone(), format!("Item{i}.rs")))
        .collect();
    fs::write(&path, "x")?;
    assert!(!cache::worthwhile(&components[..63]));
    assert!(cache::worthwhile(&components));
    fs::write(&path, vec![0; 8191])?;
    assert!(!cache::worthwhile(&components[..2]));
    fs::write(&path, vec![0; 8192])?;
    assert!(cache::worthwhile(&components[..2]));
    fs::write(&path, vec![0; 32 * 1024])?;
    assert!(!cache::worthwhile(&components[..1]));
    let conflict = check_outputs(&[
        ("src/widgets/Card.rui".into(), "widgets/Card.rs".into()),
        ("src/Widgets/CARD.rui".into(), "Widgets/CARD.rs".into()),
    ])
    .unwrap_err()
    .to_string();
    assert!(conflict.contains("widgets/Card.rui") && conflict.contains("Widgets/CARD.rui"));
    Ok(())
}

#[test]
fn incremental_reuse_validates_content_outputs_and_dynamic_table() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src");
    let out = dir.path().join("out");
    fs::create_dir(&src)?;
    let app = src.join("App.rui");
    let old = format!(
        "{}fn App() -> View {{ return (<div>old</div>); }}",
        " ".repeat(16 * 1024)
    );
    fs::write(&app, &old)?;
    let dynamic = src.join("Card.rui");
    fs::write(
        &dynamic,
        "fn Card() -> View { return (<div class={props.style}/>); }",
    )?;
    let build = || build_tree(None, &src, &out, None);
    let index = || fs::read_to_string(out.join("components.generated.rs"));
    let manifest = out.join("components.v1.json");
    assert_eq!(build()?, 2);
    assert_eq!(build()?, 0);
    let modified = fs::metadata(&app)?.modified()?;
    fs::write(&app, old.replace("old", "new"))?;
    fs::File::options()
        .write(true)
        .open(&app)?
        .set_modified(modified)?;
    assert_eq!(build()?, 1);
    assert!(fs::read_to_string(out.join("App.rs"))?.contains("new"));
    assert!(index()?.contains("__RUI_UTILITIES"));
    for name in ["App.rs", "App.rs.map"] {
        let path = out.join(name);
        let valid = fs::read(&path)?;
        fs::write(&path, b"broken")?;
        assert_eq!(build()?, 1);
        assert_eq!(fs::read(&path)?, valid);
        fs::remove_file(&path)?;
        assert_eq!(build()?, 1);
    }
    let valid = fs::read_to_string(&manifest)?;
    fs::write(&manifest, valid.replace("true", "false"))?;
    assert_eq!(build()?, 1);
    assert!(index()?.contains("__RUI_UTILITIES"));
    fs::write(&manifest, "{")?;
    assert_eq!(build()?, 2);
    let before = fs::read(&manifest)?;
    fs::write(&app, &old)?;
    fs::write(&dynamic, "broken")?;
    assert!(build().is_err());
    assert_eq!(fs::read(&manifest)?, before);
    assert!(fs::read_to_string(out.join("App.rs"))?.contains("new"));
    fs::write(&dynamic, "fn Card() -> View { return (<div/>); }")?;
    assert_eq!(build()?, 2);
    assert!(!index()?.contains("__RUI_UTILITIES"));
    fs::create_dir(src.join("widgets"))?;
    fs::rename(&dynamic, src.join("widgets/Card.rui"))?;
    assert_eq!(build()?, 1);
    assert!(index()?.contains("widgets/Card.rs"));
    fs::write(
        src.join("Other.rui"),
        "fn Other() -> View { return (<div/>); }",
    )?;
    assert_eq!(build()?, 1);
    fs::remove_file(src.join("widgets/Card.rui"))?;
    assert_eq!(build()?, 0);
    assert!(!index()?.contains("Card"));
    let entries: serde_json::Value = serde_json::from_slice(&fs::read(&manifest)?)?;
    assert_eq!(entries.as_object().unwrap().len(), 2);
    Ok(())
}

#[test]
fn live_hits_still_snapshot_all_sources_and_recheck_assets_and_paths() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src");
    let out = dir.path().join("out");
    fs::create_dir_all(src.join("assets"))?;
    for name in ["App", "Card"] {
        fs::write(
            src.join(format!("{name}.rui")),
            format!(
                "{}fn {name}() -> View {{ return (<div>中文</div>); }}",
                " ".repeat(8192)
            ),
        )?;
    }
    let build = |snapshot| build_tree(None, &src, &out, snapshot);
    assert_eq!(build(None)?, 2);
    let a = dir.path().join("a");
    let b = dir.path().join("b");
    assert_eq!(build(Some(&a))?, 2);
    assert_eq!(build(Some(&b))?, 0);
    assert_eq!(fs::read(&a)?, fs::read(&b)?);
    let data: serde_json::Value = serde_json::from_slice(&fs::read(&b)?)?;
    for name in ["App", "Card"] {
        assert_eq!(
            data[1][format!("src/{name}.rui")],
            fs::read_to_string(src.join(format!("{name}.rui")))?
        );
    }
    assert_eq!(build(None)?, 2);
    let svg = src.join("assets/a.svg");
    let valid = r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><circle cx="2" cy="2" r="1"/></svg>"#;
    fs::write(&svg, valid)?;
    assert_eq!(build(None)?, 2);
    fs::write(&svg, "bad")?;
    assert!(build(None).is_err());
    let updated = valid.replace("4", "6");
    fs::write(&svg, &updated)?;
    assert_eq!(build(None)?, 0);
    assert_eq!(fs::read_to_string(out.join("0.svg"))?, updated);
    let moved = dir.path().join("搬迁");
    fs::rename(&src, &moved)?;
    assert_eq!(build_tree(None, &moved, &out, None)?, 2);
    Document::load(&out.join("Card.rs"))?;
    assert_eq!(
        build_tree(Some(&Compiler::default()), &moved, &out, None)?,
        2
    );
    assert_eq!(
        build_tree(Some(&Compiler::empty()), &moved, &out, None)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Other
    );
    Ok(())
}

/// Measures this build helper, not Cargo, rustc or dependency compilation.
#[test]
#[ignore = "release-only local compiler measurement"]
fn template_build_cost() -> io::Result<()> {
    use std::time::Instant;
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let exe = env::current_exe()?;
    let mut times = Vec::new();
    for _ in 0..21 {
        let start = Instant::now();
        std::hint::black_box(cache::Cache::open(dir, dir, false, &[]).unwrap());
        times.push(start.elapsed().as_secs_f64() * 1e3);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "fingerprint ({} bytes): median {:.2} ms, P95 {:.2} ms",
        fs::metadata(exe)?.len(),
        times[10],
        times[19]
    );
    for (label, count) in [("starter", 0), ("workbench", 0), ("1000", 1000)] {
        let src = dir.join(label).join("src");
        let out = dir.join(label).join("out");
        fs::create_dir_all(&src)?;
        let edit = |n| {
            fs::write(
                src.join("Item0.rui"),
                format!("fn Item0() -> View {{ return (<div>Row {n}</div>); }}"),
            )
        };
        if count == 0 {
            for entry in fs::read_dir(format!("../../examples/{label}/src"))? {
                let entry = entry?;
                if entry.path().extension().is_some_and(|x| x == "rui") {
                    fs::copy(entry.path(), src.join(entry.file_name()))?;
                }
            }
        } else {
            for i in 0..count {
                fs::write(
                    src.join(format!("Item{i}.rui")),
                    format!("fn Item{i}() -> View {{ return (<div>Row {i}</div>); }}"),
                )?;
            }
        }
        let build = || -> io::Result<f64> {
            let start = Instant::now();
            build_tree(None, &src, &out, None)?;
            Ok(start.elapsed().as_secs_f64() * 1e3)
        };
        println!("{label} first output: {:.2} ms", build()?);
        for changed in [false, true] {
            let mut times = Vec::new();
            for n in 1..=21 {
                if changed {
                    if count == 0 {
                        let path = src.join(if label == "starter" {
                            "App.rui"
                        } else {
                            "History.rui"
                        });
                        let source = fs::read_to_string(&path)?;
                        fs::write(path, format!("{source} "))?;
                    } else {
                        edit(n)?;
                    }
                }
                times.push(build()?);
            }
            times.sort_by(f64::total_cmp);
            println!(
                "{label} edited={changed}: median {:.2} ms, P95 {:.2} ms",
                times[10], times[19]
            );
        }
    }
    Ok(())
}

#[test]
fn explain_skips_warm_cache_and_respects_custom_compiler() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src");
    let out = dir.path().join("out");
    fs::create_dir_all(&src)?;
    let source = r#"struct State { n:u32 }
fn App()->View {return (<div>
<text class="w-[100px] h-[24px] shrink-0">{state.n}</text></div>);}"#;
    fs::write(src.join("App.rui"), source)?;
    fs::write(
        src.join("Header.rui"),
        format!(
            "fn Header()->View {{return (<div/>);}}{}",
            " ".repeat(17000)
        ),
    )?;
    assert_eq!(build_tree(None, &src, &out, None)?, 2);
    assert_eq!(build_tree(None, &src, &out, None)?, 0);
    let explain = |compiler: Option<&Compiler>| -> io::Result<String> {
        let mut report = Report::default();
        assert_eq!(
            build_tree_with_report(compiler, &src, &out, None, Some(&mut report))?,
            2
        );
        Ok(report.lines().join("\n"))
    };
    let lines = explain(None)?;
    assert!(
        lines.contains("stateful=1 stateless=1 projection=0 retained=0 automatic=1 text-leaves=1"),
        "{lines}"
    );
    assert!(fs::read_to_string(out.join("App.rs"))?.contains("with_bindings"));
    let mut compiler = Compiler::default();
    compiler.automatic_bindings(false);
    let lines = explain(Some(&compiler))?;
    assert!(
        lines.contains("automatic bindings disabled") && lines.contains("automatic=0"),
        "{lines}"
    );
    assert!(!fs::read_to_string(out.join("App.rs"))?.contains("with_bindings"));
    fs::write(
        src.join("App.rui"),
        source.replace("state.n", "state.external()"),
    )?;
    let lines = explain(None)?;
    assert!(
        lines.contains("App.rui:3:") && lines.contains("unsupported text expression"),
        "{lines}"
    );
    let value_source = "struct State { name: String }
fn App()->View {return (<div><text>{state.name}</text></div>);}";
    fs::write(src.join("App.rui"), value_source)?;
    let lines = explain(None)?;
    assert!(lines.contains("automatic=0 text-leaves=0 routed-click=0 text-values=1"));
    let generated = fs::read_to_string(out.join("App.rs"))?;
    assert!(generated.contains("with_text_values"));
    let doc = Document::load(&out.join("App.rs"))?;
    // Type check and ordinary fallback must both map back to the expression.
    let uses = generated.match_indices("state.name").collect::<Vec<_>>();
    assert_eq!(uses.len(), 2);
    for (start, _) in uses {
        let pos = doc.locate(start + 6..start + 10).unwrap();
        assert_eq!((pos.line, pos.column), (2, 43));
    }
    assert!(!explain(Some(&compiler))?.contains("text-values=1"));
    fs::write(
        src.join("App.rui"),
        r#"pub struct Props { #[rui::text] pub value: String }
        fn App() -> View { return (<div>
            <Card title={&props.value}/>
            <input ownedValue={props.value} onInput={props.on_input}/>
        </div>); }"#,
    )?;
    let lines = explain(None)?;
    assert!(
        lines.contains("text-fields=1 text-candidates=1 owned-values=1"),
        "{lines}"
    );
    Ok(())
}

#[test]
fn rust_2024_gen_directory_fails_before_publication() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src");
    let out = dir.path().join("out");
    let keyword = src.join("gen");
    fs::create_dir_all(&keyword)?;
    fs::write(keyword.join("App.rui"), "fn App()->View {return (<div/>);}")?;
    let message = build_tree(None, &src, &out, None).unwrap_err().to_string();
    assert!(message.contains(&format!("{}: invalid Rust module name", keyword.display())));
    assert!(!out.exists());
    Ok(())
}
