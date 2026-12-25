//! Exercise the documented public interfaces outside the Rui workspace.
use crate::{Workspace, run};
use anyhow::{Context, Result, ensure};
use std::{
    env,
    ffi::{OsStr, OsString},
    fs,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::Builder;
use walkdir::WalkDir;

pub fn verify(repo: &Workspace<'_>, fresh: bool) -> Result<()> {
    let path = plugin_path(repo)?;
    let source = Client {
        root: repo.root,
        repo,
        path: &path,
    };
    verify_new(&source, fresh)?;
    for name in ["consumer", "notes", "tint", "workbench", "monitor"] {
        let dir = Builder::new()
            .prefix(&format!("rui independent {name} "))
            .tempdir()?;
        let app = Client {
            root: dir.path(),
            ..source
        };
        if !fresh {
            fs::copy(repo.root.join("Cargo.lock"), app.root.join("Cargo.lock"))?;
        }
        match name {
            "consumer" => consumer(repo.root, &app)?,
            _ => verify_example(repo.root, &app, name)?,
        }
    }
    Ok(())
}

// Let Cargo handle inherited features, target-specific dependencies and dev
// dependencies in the temporary workspace. Only path bases need relocating.
fn workspace_dependencies(root: &Path, member: &toml::Table) -> Result<toml::Table> {
    let manifest: toml::Table = fs::read_to_string(root.join("Cargo.toml"))?.parse()?;
    let shared = manifest
        .get("workspace")
        .and_then(|w| w.get("dependencies"))
        .context("missing workspace.dependencies")?;
    let mut deps = toml::Table::new();
    let targets = member
        .get("target")
        .and_then(toml::Value::as_table)
        .into_iter()
        .flat_map(|t| t.values())
        .filter_map(toml::Value::as_table);
    for table in std::iter::once(member).chain(targets) {
        for section in ["dependencies", "build-dependencies", "dev-dependencies"] {
            let Some(entries) = table.get(section).and_then(toml::Value::as_table) else {
                continue;
            };
            for (name, spec) in entries {
                ensure!(
                    spec.get("workspace").and_then(toml::Value::as_bool) == Some(true),
                    "example dependency {name} must inherit from workspace.dependencies"
                );
                let mut dep = shared
                    .get(name)
                    .with_context(|| format!("missing workspace dependency {name}"))?
                    .clone();
                if let Some(path) = dep.get_mut("path") {
                    let rel = path.as_str().context("expected dependency path")?;
                    *path = toml::Value::try_from(root.join(rel))?;
                }
                deps.insert(name.clone(), dep);
            }
        }
    }
    Ok(deps)
}

#[test]
fn standalone_workspace_keeps_only_inherited_dependencies() -> Result<()> {
    let root = tempfile::tempdir()?;
    fs::write(
        root.path().join("Cargo.toml"),
        r#"
        [workspace.dependencies]
        app = { path = "crates/app", version = "=1.0.0" }
        helper = "2"
        backend = "3"
        unused = "4"
    "#,
    )?;
    let member = r#"
        [dependencies]
        app.workspace = true
        [build-dependencies]
        helper.workspace = true
        [target.'cfg(windows)'.dev-dependencies]
        backend = { workspace = true, features = ["test-support"] }
    "#
    .parse()?;
    let deps = workspace_dependencies(root.path(), &member)?;
    assert_eq!(deps.len(), 3);
    assert_eq!(
        deps["app"]["path"].as_str().map(Path::new),
        Some(root.path().join("crates/app").as_path())
    );
    assert_eq!(deps["app"]["version"].as_str(), Some("=1.0.0"));
    assert_eq!(deps["helper"].as_str(), Some("2"));
    assert_eq!(deps["backend"].as_str(), Some("3"));
    Ok(())
}

pub(crate) fn test_dependencies(root: &Path) -> Result<toml::Table> {
    let manifest: toml::Table = fs::read_to_string(root.join("Cargo.toml"))?.parse()?;
    let shared = &manifest["workspace"]["dependencies"];
    let mut gpui: toml::Table = "features = ['test-support']".parse()?;
    gpui.insert("version".into(), shared["gpui"].clone());
    let mut deps = toml::Table::new();
    deps.insert("gpui".into(), gpui.into());
    deps.insert("serde_json".into(), shared["serde_json"].clone());
    Ok(deps)
}

fn readme_manifest(root: &Path, text: &str) -> Result<toml::Table> {
    let mut manifest: toml::Table = format!("[workspace]\n{text}").parse()?;
    for section in ["dependencies", "build-dependencies"] {
        let deps = manifest
            .get_mut(section)
            .and_then(toml::Value::as_table_mut)
            .context("missing dependencies")?;
        for (_, spec) in deps {
            if let Some(path) = spec.get_mut("path") {
                let rel = path
                    .as_str()
                    .and_then(|s| s.strip_prefix("../rui/"))
                    .context("unexpected path dependency")?;
                *path = toml::Value::try_from(root.join(rel))?;
            }
        }
    }
    Ok(manifest)
}

fn verify_local_manifest(root: &Path, generated: &toml::Table) -> Result<()> {
    ensure!(
        generated
            .get("workspace")
            .is_some_and(toml::Value::is_table),
        "expected independent root"
    );
    let crates = root.canonicalize()?.join("crates");
    for (section, name) in [
        ("dependencies", "rui"),
        ("dependencies", "rui-kit"),
        ("build-dependencies", "rui-build"),
    ] {
        let path = generated
            .get(section)
            .and_then(|deps| deps.get(name))
            .and_then(|dep| dep.get("path"))
            .and_then(toml::Value::as_str)
            .with_context(|| format!("expected {section}.{name}.path from local-source CLI"))?;
        ensure!(
            Path::new(path) == crates.join(name),
            "incorrect {section}.{name}.path: {path}"
        );
    }
    let workspace: toml::Table = fs::read_to_string(root.join("Cargo.toml"))?.parse()?;
    let release = workspace
        .get("profile")
        .and_then(|profile| profile.get("release"))
        .and_then(toml::Value::as_table)
        .context("missing workspace profile.release")?;
    let profile = generated
        .get("profile")
        .and_then(toml::Value::as_table)
        .context("missing starter profile")?;
    ensure!(
        profile.get("release").and_then(toml::Value::as_table) == Some(release)
            && !profile.contains_key("dev"),
        "expected the workspace release profile only"
    );
    Ok(())
}

#[test]
fn git_starter_reports_the_missing_local_dependency_instead_of_panicking() -> Result<()> {
    let generated: toml::Table = "[workspace]\n[dependencies.rui]\ngit='other'".parse()?;
    let err = verify_local_manifest(Path::new("."), &generated).unwrap_err();
    assert!(err.to_string().contains("dependencies.rui.path"));
    Ok(())
}

fn verify_new(repo: &Client<'_>, fresh: bool) -> Result<()> {
    let dir = Builder::new().prefix("rui 独立项目 ").tempdir()?;
    let parent = Client {
        root: dir.path(),
        ..*repo
    };
    let outer = parent.root.join("Cargo.toml");
    let original = "[workspace]\nmembers = ['./apps/*/', 'plugins/**/demo']\nresolver = '3'\n";
    fs::write(&outer, original)?;
    fs::create_dir(parent.root.join("apps"))?;
    fs::create_dir_all(parent.root.join("plugins/group"))?;
    let new = |name: &str| {
        let mut cmd = parent.plugin(&["rui", "new", name, "--rui-path"]);
        cmd.arg(repo.root);
        cmd
    };
    let reject = |name: &str, message: &str| -> Result<()> {
        let output = new(name).output()?;
        ensure!(
            !output.status.success()
                && String::from_utf8_lossy(&output.stderr).contains(message)
                && !parent.root.join(name).try_exists()?,
            "unexpected result generating {name}: {output:?}"
        );
        Ok(())
    };
    reject("apps/app", "workspace.members")?;
    reject("plugins/group/demo", "workspace.members")?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("apps", parent.root.join("alias"))?;
        reject("alias/nested", "workspace.members")?;
    }
    reject("rui-kit", "conflicts with a Rui package")?;
    reject("rui-style", "conflicts with a Rui package")?;
    reject("bad.name", "application name")?;
    let empty = parent.root.join("empty");
    let file = parent.root.join("file");
    fs::create_dir(&empty)?;
    fs::write(&file, "untouched")?;
    ensure!(!new("empty").output()?.status.success());
    ensure!(!new("file").output()?.status.success());
    #[cfg(unix)]
    {
        let link = parent.root.join("linked");
        std::os::unix::fs::symlink("empty", &link)?;
        ensure!(!new("linked").output()?.status.success() && link.is_symlink());
    }
    ensure!(fs::read_dir(&empty)?.next().is_none() && fs::read_to_string(file)? == "untouched");
    println!("[PASS] 保留已有空目录、文件和链接目标");
    run(&mut new("explicit-app"))?;
    println!("[PASS] 显式源码路径、成员通配符与框架包名保护");
    let assets = Client {
        root: &parent.root.join("explicit-app"),
        ..*repo
    };
    if fresh {
        fs::remove_file(assets.root.join("Cargo.lock"))?;
    }
    verify_assets(&assets, &empty)?;
    let dest = parent.root.join("my-app");
    let mut discover = repo.plugin(&["rui", "new"]);
    run(discover
        .current_dir(repo.root.join("examples/starter"))
        .arg(&dest))?;
    let generated: toml::Table = fs::read_to_string(dest.join("Cargo.toml"))?.parse()?;
    verify_local_manifest(repo.root, &generated)?;
    println!("[PASS] 从源码子目录自动发现依赖并创建独立工作区");
    let app = Client {
        root: &dest,
        ..*repo
    };
    let template = dest.join("src/App.rui");
    let lock = dest.join("Cargo.lock");
    ensure!(
        fs::read(&lock)? == fs::read(repo.root.join("Cargo.lock"))?,
        "starter lock baseline mismatch"
    );
    if fresh {
        fs::remove_file(lock)?;
    }
    app.check("新建独立项目", &[])?;
    // Model the version stamp of a different build helper without downloading
    // another release or modifying the framework under test.
    let script = dest.join("build.rs");
    let original_script = fs::read(&script)?;
    fs::write(
        &script,
        r#"fn main() {
        rui_build::build().unwrap();
        println!("cargo:rustc-env=RUI_BUILD_VERSION=0.0.0");
    }"#,
    )?;
    app.check(
        "拒绝构建器与运行时版本错配",
        &["error[E0080]", "Rui version mismatch"],
    )?;
    fs::write(&script, original_script)?;
    app.check("恢复同版本构建脚本", &[])?;
    app.link("新项目入口链接")?;
    #[cfg(target_os = "macos")]
    verify_bundle(&app, fresh)?;
    check_starter_and_library(&app, generated)?;
    let edited = "use rui_kit::Panel;\nfn App() -> View { return (<Panel><text>Independent</text></Panel>); }";
    fs::write(&template, edited)?;
    let output = new("my-app").output()?;
    ensure!(
        !output.status.success()
            && fs::read_to_string(&template)? == edited
            && fs::read_to_string(outer)? == original,
        "new must not overwrite edits or modify an enclosing workspace"
    );
    app.link("重复创建保护与修改模板后重新链接")
}

fn verify_assets(app: &Client<'_>, empty: &Path) -> Result<()> {
    let src = app.root.join("src");
    let assets = src.join("assets");
    fs::write(
        src.join("main.rs"),
        r#"use rui::native::gpui::AssetSource;
rui::components!();
fn main() {
    let assets = rui::assets!().unwrap();
    let mut args = std::env::args().skip(1);
    let keys = assets.list("").unwrap();
    if let Some(key) = args.next() {
        assert_eq!(keys.len(), 1);
        assert_eq!(assets.load(&key).unwrap().unwrap().as_ref(), args.next().unwrap().as_bytes());
    } else {
        assert!(keys.is_empty());
    }
}"#,
    )?;
    // Do not touch Rust or templates between these builds. Only run our headless probe.
    let build = || -> Result<PathBuf> {
        let output = app
            .client(&[
                "build",
                "--quiet",
                "--message-format=json-render-diagnostics",
            ])
            .stderr(std::process::Stdio::inherit())
            .output()?;
        ensure!(
            output.status.success(),
            "building asset probe: {}",
            output.status
        );
        executable(
            &output.stdout,
            &app.root.join("Cargo.toml").canonicalize()?,
            "explicit-app",
        )
    };
    let first = "icons/测试 图.svg";
    let renamed = "icons/新 图.SvG";
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle cx="4" cy="4" r="2"/></svg>"#;
    let replacement = svg.replace("r=\"2\"", "r=\"3\"");
    run(Command::new(build()?).current_dir(empty))?;
    fs::create_dir_all(assets.join("icons"))?;
    fs::write(assets.join(first), svg)?;
    run(Command::new(build()?).current_dir(empty).args([first, svg]))?;
    fs::write(assets.join(first), &replacement)?;
    run(Command::new(build()?)
        .current_dir(empty)
        .args([first, &replacement]))?;
    fs::rename(assets.join(first), assets.join(renamed))?;
    let exe = build()?;
    fs::remove_dir_all(&assets)?;
    run(Command::new(exe)
        .current_dir(empty)
        .args([renamed, &replacement]))?;
    run(Command::new(build()?).current_dir(empty))?;
    println!("[PASS] 中文及空格路径，SVG 首次新增、替换、改名、移除与脱离资源目录运行");
    fs::write(
        src.join("App.rui"),
        r#"use rui_kit::Icon;
fn App() -> View {
    return (<Icon path={rui::asset!("icons/测试 图.svg")}/>);
}"#,
    )?;
    app.check(
        "缺失静态资源键定位到模板",
        &["App.rui:3:25 ", "missing Rui asset: icons/测试 图.svg"],
    )?;
    fs::create_dir_all(assets.join("icons"))?;
    fs::write(assets.join(first), svg)?;
    app.check("补回 SVG 后静态引用通过", &[])?;
    let lookup = r#"use rui_kit::{Icon as Glyph, SearchField};
#[derive(Default)] struct State { query: String }
impl State { fn edit(&mut self, next: String) { self.query = next; } }
fn App() -> View {
    return (<div>
        <Glyph name="rui:search"/>
        <SearchField label="搜索" value={state.query.clone()} onInput={State::edit}/>
    </div>);
}"#;
    fs::write(
        src.join("App.rui"),
        lookup.replace("rui:search", "rui:searhc"),
    )?;
    app.check(
        "仓外项目拒绝拼错的内置图标",
        &["unknown Rui Kit icon: rui:searhc"],
    )?;
    fs::write(src.join("App.rui"), lookup)?;
    app.check("仓外项目恢复别名图标、受控搜索和回调绑定", &[])?;

    // Build three independent indexes. No access to generated tables, no
    // framework checkout changes and no need for an app to import GPUI.
    let file = app.root.join("Cargo.toml");
    let mut manifest: toml::Table = fs::read_to_string(&file)?.parse()?;
    let mut library = manifest.clone();
    for name in ["mail", "chat"] {
        let root = app.root.join("..").join(name);
        library["package"]["name"] = name.into();
        fs::create_dir_all(root.join("src/assets").join(name))?;
        fs::write(root.join("Cargo.toml"), library.to_string())?;
        fs::copy(app.root.join("build.rs"), root.join("build.rs"))?;
        fs::write(root.join("src/assets").join(name).join("edit.svg"), svg)?;
        fs::write(
            root.join("src/lib.rs"),
            format!(
                r#"
pub fn key() -> String {{ rui::asset!("{name}/edit.svg") }}
pub fn assets() -> std::io::Result<rui::Assets> {{ rui::assets!() }}
"#
            ),
        )?;
        manifest["dependencies"].as_table_mut().unwrap().insert(
            name.into(),
            toml::Value::Table(format!("path = '../{name}'").parse()?),
        );
    }
    fs::write(file, manifest.to_string())?;
    fs::write(
        src.join("main.rs"),
        r#"
use rui::native::gpui::AssetSource;
fn main() -> std::io::Result<()> {
    let assets = rui::assets!()?.merge(mail::assets()?)?.merge(chat::assets()?)?;
    for key in [rui::asset!("icons/测试 图.svg"), mail::key(), chat::key()] {
        assert!(assets.load(&key).unwrap().unwrap().starts_with(b"<svg"));
    }
    assert!(assets.merge(chat::assets()?).is_err());
    Ok(())
}"#,
    )?;
    let exe = build()?;
    for package in [".", "../mail", "../chat"] {
        let root = app.root.join(package).join("src");
        fs::rename(root.join("assets"), root.join("detached"))?;
    }
    run(Command::new(exe).current_dir(empty))?;
    println!("[PASS] 宿主与两套独立库 SVG 合并、冲突拒绝及脱离资源目录运行");
    Ok(())
}

#[cfg(target_os = "macos")]
fn verify_bundle(app: &Client<'_>, fresh: bool) -> Result<()> {
    run(&mut app.plugin(&[
        "rui",
        "bundle",
        "--manifest-path",
        "Cargo.toml",
        "--out-dir",
        "local builds",
    ]))?;
    let bundle = app.root.join("local builds/my-app.app");
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--strict"])
        .arg(&bundle))?;
    let executable = bundle.join("Contents/MacOS/my-app").metadata()?.len();
    let mut total = 0u64;
    for entry in WalkDir::new(&bundle) {
        let entry = entry?;
        if entry.file_type().is_file() {
            total += entry.metadata()?.len();
        }
    }
    println!("Starter: 可执行文件 {executable} 字节，签名后应用包共 {total} 字节");
    ensure!(
        executable > 0 && total > executable,
        "incomplete Starter bundle"
    );
    // Budget only the reference consumer and locked build, never a user's app.
    let custom = env::vars_os().any(|(name, value)| {
        let name = name.to_string_lossy();
        !value.is_empty()
            && (name.starts_with("CARGO_PROFILE_RELEASE_")
                || name.ends_with("RUSTFLAGS")
                || name == "CARGO_BUILD_TARGET")
    });
    if cfg!(target_arch = "aarch64") && !fresh && !custom {
        ensure!(
            total <= 7_000_000,
            "Starter exceeds the 7 MB macOS arm64 budget"
        );
        println!("[PASS] macOS arm64 Starter 未压缩应用包 ≤ 7 MB");
    }
    Ok(())
}

/// Augment the disposable scaffold only after linking it unmodified. Both
/// packages use exactly the same canonical framework paths from `new`.
fn check_starter_and_library(app: &Client<'_>, mut generated: toml::Table) -> Result<()> {
    use std::io::Write;
    let fixtures = app.repo.root.join("xtask/fixtures");
    let controls = app.root.join("../controls");
    fs::create_dir_all(controls.join("src"))?;
    let mut library = generated.clone();
    library["package"]["name"] = "inbox-controls".into();
    fs::write(controls.join("Cargo.toml"), library.to_string())?;
    fs::copy(app.root.join("build.rs"), controls.join("build.rs"))?;
    fs::write(
        controls.join("src/lib.rs"),
        "#![deny(unused_imports)]\nrui::components!();\n",
    )?;
    for name in ["ArchiveAction.rui", "InboxFrame.rui"] {
        fs::copy(fixtures.join(name), controls.join("src").join(name))?;
    }
    let dependencies = test_dependencies(app.repo.root)?;
    generated["dependencies"].as_table_mut().unwrap().insert(
        "inbox-controls".into(),
        toml::Value::Table("path = '../controls'".parse()?),
    );
    generated.insert("dev-dependencies".into(), dependencies.clone().into());
    fs::write(app.root.join("Cargo.toml"), generated.to_string())?;
    for name in [
        "Inbox.rui",
        "WindowDesk.rui",
        "Palette.rui",
        "acceptance.rs",
    ] {
        fs::copy(fixtures.join(name), app.root.join("src").join(name))?;
    }
    writeln!(
        fs::OpenOptions::new()
            .append(true)
            .open(app.root.join("src/main.rs"))?,
        "\n#[cfg(test)] mod acceptance;"
    )?;
    run(&mut app.client(&["test", "--quiet"]))?;
    println!("[PASS] 脚手架清单、Palette 连续切换与仓库外组件库：交互、回调、明暗主题");
    let palette = app.root.join("src/Palette.rui");
    let source = fs::read_to_string(&palette)?;
    let title = "let title = THEMES[state.selected];";
    fs::write(&palette, source.replace(title, "let title: u32 = false;"))?;
    app.check(
        "Palette 渲染局部变量类型错误定位到初始化值",
        &[
            "error[E0308]",
            "Palette.rui:15:22 ",
            "expected `u32`, found `bool`",
        ],
    )?;
    fs::write(&palette, source.replace(title, &format!("{{ {title} }}")))?;
    app.check(
        "Palette 块内变量越界定位到模板引用",
        &[
            "error[E0425]",
            "Palette.rui:20:20 ",
            "cannot find value `title`",
        ],
    )?;
    fs::write(palette, source)?;
    // A separate executable consumes the live compiler protocol via the
    // public CLI. Its synthetic GPUI window exits after the first repaint.
    let preview = app.root.join("../live-app");
    fs::create_dir_all(preview.join("src"))?;
    let preview = preview.canonicalize()?;
    library["package"]["name"] = "live-app".into();
    library["dependencies"]
        .as_table_mut()
        .unwrap()
        .insert("gpui".into(), dependencies["gpui"].clone());
    // The runtime and build helper must agree even if dev assertions are off.
    fs::write(
        preview.join("Cargo.toml"),
        format!("{library}\n[profile.dev.package.rui]\ndebug-assertions = false\n"),
    )?;
    for path in ["build.rs", "Cargo.lock"] {
        fs::copy(app.root.join(path), preview.join(path))?;
    }
    fs::copy(fixtures.join("preview.rs"), preview.join("src/main.rs"))?;
    let template = preview.join("src/Live.rui");
    fs::copy(fixtures.join("Live.rui"), &template)?;
    run(app
        .plugin(&["rui", "dev", "--live", "--manifest-path"])
        .arg(preview.join("Cargo.toml"))
        .env("RUI_TEST_TEMPLATE", template))?;
    println!("[PASS] 热更新文字与颜色，窗口内计数保持不变");
    Ok(())
}

fn verify_example(root: &Path, app: &Client<'_>, name: &str) -> Result<()> {
    let example = root.join("examples").join(name);
    let text = fs::read_to_string(example.join("Cargo.toml"))?;
    let mut manifest: toml::Table = text.parse()?;
    let mut workspace = toml::Table::new();
    workspace.insert(
        "dependencies".into(),
        workspace_dependencies(root, &manifest)?.into(),
    );
    manifest.insert("workspace".into(), workspace.into());
    fs::write(app.root.join("Cargo.toml"), manifest.to_string())?;
    fs::copy(example.join("build.rs"), app.root.join("build.rs"))?;
    if example.join("Rui.toml").try_exists()? {
        fs::copy(example.join("Rui.toml"), app.root.join("Rui.toml"))?;
    }
    let mut roots = vec![example.join("src")];
    let resources = example.join("resources");
    if resources.try_exists()? {
        roots.push(resources);
    }
    for entry in roots
        .into_iter()
        .flat_map(|dir| WalkDir::new(dir).follow_root_links(false))
    {
        let entry = entry?;
        let dest = app.root.join(entry.path().strip_prefix(&example)?);
        if entry.file_type().is_dir() {
            fs::create_dir(dest)?;
        } else {
            ensure!(
                entry.file_type().is_file(),
                "unexpected client file: {entry:?}"
            );
            fs::copy(entry.path(), dest)?;
        }
    }
    run(&mut app.client(&["build", "--quiet"]))?;
    run(&mut app.client(&["test", "--locked", "--quiet"]))?;
    println!("[PASS] 独立 {name} 客户端与 rui-kit 构建及交互测试");
    Ok(())
}

// Cargo inserts a target triple in the output path for explicit targets,
// even for the host. Never fall back to an old target/debug binary.
fn executable(messages: &[u8], manifest: &Path, name: &str) -> Result<PathBuf> {
    let mut executable = None;
    for line in messages.split(|&b| b == b'\n').filter(|s| !s.is_empty()) {
        let msg: serde_json::Value = serde_json::from_slice(line)?;
        if msg["reason"] == "compiler-artifact"
            && msg["target"]["name"] == name
            && msg["target"]["kind"][0] == "bin"
            && msg["manifest_path"].as_str().map(Path::new) == Some(manifest)
            && let Some(path) = msg["executable"].as_str()
        {
            ensure!(executable.is_none(), "ambiguous {name} artifacts");
            executable = Some(PathBuf::from(path));
        }
    }
    executable.with_context(|| {
        format!(
            "Cargo did not report a {name} executable for {}",
            manifest.display()
        )
    })
}

#[test]
fn require_one_cargo_reported_plugin_even_with_a_custom_target() {
    let artifact = r#"{"reason":"compiler-artifact","manifest_path":"cli/Cargo.toml","target":{"name":"cargo-rui","kind":["bin"]},"executable":"local target/host/debug/cargo-rui"}"#;
    let other = artifact.replace("\"bin\"", "\"example\"");
    let wrong = artifact.replace("cli/Cargo.toml", "other/Cargo.toml");
    let parse = |s: &str| executable(s.as_bytes(), Path::new("cli/Cargo.toml"), "cargo-rui");
    assert_eq!(
        parse(&format!("{other}\n{wrong}\n{artifact}\n")).unwrap(),
        Path::new("local target/host/debug/cargo-rui")
    );
    assert!(parse(&other).is_err());
    assert!(parse(&wrong).is_err());
    assert!(parse(&format!("{artifact}\n{artifact}")).is_err());
}

pub(crate) fn build_binary(
    repo: &Workspace<'_>,
    dir: &str,
    name: &str,
    release: bool,
) -> Result<PathBuf> {
    let mut cmd = repo.cargo(&[
        "build",
        "--locked",
        "-p",
        name,
        "--bin",
        name,
        "--message-format=json-render-diagnostics",
    ]);
    if name == "cargo-rui" {
        cmd.args(["--features", "local-source"]);
    }
    if release {
        cmd.arg("--release");
    }
    let output = cmd.stderr(std::process::Stdio::inherit()).output()?;
    ensure!(
        output.status.success(),
        "building {name}: {}",
        output.status
    );
    let manifest = repo.root.join(dir).join("Cargo.toml").canonicalize()?;
    let exe = executable(&output.stdout, &manifest, name)?;
    ensure!(
        exe.is_absolute() && exe.symlink_metadata()?.is_file(),
        "missing regular executable: {}",
        exe.display()
    );
    Ok(exe)
}

// A concurrent default-feature build can replace target/debug/cargo-rui
// between two checks. Keep the checkout CLI separate from that artifact.
// Extracted release candidates already own an isolated build directory.
fn plugin_target(repo: &Workspace<'_>) -> PathBuf {
    if repo.isolated {
        repo.target.to_owned()
    } else {
        repo.target.join("xtask-local-cli")
    }
}

#[test]
fn local_cli_uses_a_separate_target_unless_already_isolated() {
    let mut repo = Workspace {
        root: Path::new("checkout"),
        target: Path::new("custom target"),
        isolated: false,
    };
    let target = plugin_target(&repo);
    assert_eq!(target, repo.target.join("xtask-local-cli"));
    repo.isolated = true;
    assert_eq!(plugin_target(&repo), repo.target);
}

fn plugin_path(repo: &Workspace<'_>) -> Result<OsString> {
    let plugin = Workspace {
        root: repo.root,
        target: &plugin_target(repo),
        isolated: true,
    };
    let exe = build_binary(&plugin, "crates/cargo-rui", "cargo-rui", false)?;
    let bin = exe.parent().context("missing plugin directory")?;
    println!("[PASS] 使用本次构建的插件 {}", exe.display());
    // Cargo prepends CARGO_HOME/bin unless it already appears on PATH.
    let home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|p| p.join(".cargo")))
        .context("missing Cargo home")?;
    Ok(env::join_paths(
        [bin.to_owned(), home.join("bin")]
            .into_iter()
            .chain(env::split_paths(&env::var_os("PATH").unwrap_or_default())),
    )?)
}

struct Client<'a> {
    root: &'a Path,
    repo: &'a Workspace<'a>,
    path: &'a OsStr,
}

impl Client<'_> {
    fn client(&self, args: &[&str]) -> Command {
        let mut cmd = self.repo.cargo(args);
        cmd.current_dir(self.root)
            .env("CARGO_PROFILE_DEV_DEBUG", "0");
        cmd
    }

    fn plugin(&self, args: &[&str]) -> Command {
        let mut cmd = self.client(args);
        cmd.env("PATH", self.path).env("CARGO_TERM_COLOR", "never");
        cmd
    }

    fn check(&self, case: &str, expected: &[&str]) -> Result<()> {
        let output = self.plugin(&["rui", "check", "--quiet"]).output()?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        let code = if expected.is_empty() { 0 } else { 101 };
        ensure!(
            output.status.code() == Some(code) && expected.iter().all(|s| stderr.contains(s)),
            "[FAIL] {case}: expected exit {code} and {expected:?}, got {}\n{}{stderr}",
            output.status,
            String::from_utf8_lossy(&output.stdout)
        );
        println!("[PASS] {case}");
        Ok(())
    }

    fn link(&self, case: &str) -> Result<()> {
        run(&mut self.client(&["build", "--locked", "--quiet"]))?;
        println!("[PASS] {case}");
        Ok(())
    }
}

// Keep the root at column one so diagnostics also exercise unindented JSX.
fn form_source(items: &str, template: &str) -> String {
    format!("{items}fn Form() -> View {{\n    return (\n{template}\n    );\n}}")
}

fn consumer(root: &Path, app: &Client<'_>) -> Result<()> {
    let readme = fs::read_to_string(root.join("README.md"))
        .with_context(|| format!("reading {}/README.md", root.display()))?;
    let mut blocks = readme
        .split("```")
        .skip(1)
        .step_by(2)
        .filter_map(|s| s.split_once('\n'));
    let mut example = |lang: &str| {
        blocks
            .find(|(key, text)| *key == lang && (lang != "toml" || text.contains("[dependencies]")))
            .map(|(_, text)| text)
            .with_context(|| format!("missing README {lang} example"))
    };
    let package = "[package]\nname='rui-standalone-check'\nversion='0.1.0'\nedition='2024'";
    let mut deps = readme_manifest(root, &format!("{package}\n{}", example("toml")?))?;
    let manifest = app.root.join("Cargo.toml");
    fs::write(&manifest, deps.to_string())?;
    let src = app.root.join("src");
    let widgets = src.join("widgets");
    fs::create_dir_all(&widgets)?;
    fs::write(app.root.join("build.rs"), example("rust")?)?;
    fs::write(src.join("Counter.rui"), example("jsx")?)?;
    let main = example("rust")?;
    fs::write(src.join("main.rs"), main)?;
    app.check("首页接入示例编译", &[])?;
    app.link("首页入口链接")?;

    // Exercise the public macro and action types without starting a platform
    // service or prompting for permission on the machine running the tests.
    fs::write(
        src.join("main.rs"),
        r#"
const ID: rui::AppIdentity = rui::app_identity!();
fn main() {
    print!("{}:{}", ID.identifier, ID.name);
    let _app = rui::Application::new().notifications(ID).on_notification(|tag, action, app| {
        if tag == "sync" && action == Some("open") { app.show(); }
    });
    let _: rui::Task<()> = rui::Notification::new("sync", "同步完成").action("打开", "open")
        .show(|_, result| result.unwrap());
    let _: rui::Task<Option<rui::ShortcutHandle>> = rui::GlobalShortcut::new("ctrl-alt-k", "open")
        .description("打开窗口").register(|state, result| *state = result.ok());
    let _: rui::Task<()> = rui::Tray::status(|_, status| { let _: rui::TrayStatus = status; });
    let _: fn(rui::AppIdentity) -> std::io::Result<rui::LoginStatus> = rui::AppIdentity::login_status;
    let _: fn(rui::AppIdentity, bool) -> std::io::Result<rui::LoginStatus> = rui::AppIdentity::set_launch_at_login;
}
"#,
    )?;
    app.check(
        "使用通知身份宏时必须配置应用标识符",
        &["app.identifier in Rui.toml"],
    )?;
    let config = app.root.join("Rui.toml");
    for name in ["桌面示例", "更名后"] {
        fs::write(
            &config,
            format!("[app]\nidentifier='org.example.app'\nname='{name}'\n"),
        )?;
        let output = app.client(&["run", "--locked", "--quiet"]).output()?;
        ensure!(
            output.status.success()
                && output.stdout == format!("org.example.app:{name}").as_bytes(),
            "wrong application identity: {output:?}"
        );
    }
    fs::remove_file(&config)?;
    app.check(
        "删除 Rui.toml 后不得沿用旧身份",
        &["app.identifier in Rui.toml"],
    )?;
    println!("[PASS] 独立应用通知接口、中文身份和 Rui.toml 增改删除");
    fs::write(src.join("main.rs"), main)?;

    fs::write(
        widgets.join("Card.rui"),
        r#"pub struct Props { pub value: u32 }
fn Card() -> View {
    return (<text class={String::from("flex")}>{props.value}</text>);
}"#,
    )?;
    let form = widgets.join("Form.rui");
    let header = "use super::Card;\n";
    fs::write(&form, form_source(header, "<Card value={42}/>"))?;
    app.check("增量发现嵌套组件", &[])?;
    diagnostics(app, &form, header)?;
    fs::remove_file(&form)?;
    app.check("删除错误组件后恢复构建", &[])?;

    let mut add_dep = |section: &str, name: &str| -> Result<()> {
        let path = root.join("tests").join(name);
        let table = deps[section]
            .as_table_mut()
            .context("expected dependency table")?;
        let mut dep = toml::Table::new();
        dep.insert("path".into(), toml::Value::try_from(path)?);
        table.insert(name.into(), dep.into());
        fs::write(&manifest, deps.to_string())?;
        Ok(())
    };
    add_dep("dependencies", "widget-lib")?;
    let header = "use widget_lib::StepButton;\n#[derive(Default)] struct State(i32);\nimpl State { fn change(&mut self, v: i32) { self.0 = v; } }\n";
    let template = "<StepButton step={2} onStep={State::change}>Add</StepButton>";
    fs::write(&form, form_source(header, template))?;
    app.check("不注册原生标签直接使用第三方模板", &[])?;
    let alias = header.replace(
        "use widget_lib::StepButton;",
        "use widget_lib::StepButton as Add;",
    );
    fs::write(
        &form,
        form_source(&alias, "<Add onStep={State::change}>Add</Add>"),
    )?;
    app.check("重命名外部组件并省略默认属性", &[])?;
    fs::write(&form, form_source(&alias, "<Add>Add</Add>"))?;
    app.check("有默认属性仍要求回调", &["on_step", "error[E0061]"])?;
    fs::write(
        &form,
        form_source(&alias, "<Add unknown={2} onStep={State::change}>Add</Add>"),
    )?;
    app.check(
        "拒绝未声明的组件属性",
        &["error[E0599]", "unknown", "Form.rui:6:6 "],
    )?;

    fs::write(
        &form,
        form_source(
            &alias,
            r#"<Add onStep={State::change}>Add
    <fill name="unknown">Extra</fill>
</Add>"#,
        ),
    )?;
    app.check(
        "未声明的命名插槽定位到填充位置",
        &["error[E0599]", "unknown", "Form.rui:7:16 "],
    )?;

    add_dep("build-dependencies", "widget-contract")?;
    fs::write(
        app.root.join("build.rs"),
        r#"fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut compiler = rui_build::Compiler::default();
    compiler.register_all(widget_contract::controls!(rui_build::control_specs, "::widget_lib"))?;
    compiler.utility("step-frame", "::widget_lib::frame")?;
    rui_build::build_with(&compiler)?;
    Ok(())
}"#,
    )?;
    let native = header.replace("use widget_lib::StepButton;", "");
    let tag = r#"<stepper class={String::from("step-frame")} step={3} onStep={State::change}/>"#;
    fs::write(&form, form_source(&native, tag))?;
    app.check("第三方原生控件与工具类", &[])?;
    fs::write(&form, form_source(&native, "<stepper step={3}/>"))?;
    app.check(
        "原生控件必填事件诊断",
        &["Form.rui:6:2: missing required `on_step` on <stepper>"],
    )?;
    fs::write(
        &form,
        form_source(&native, &tag.replace("step={3}", "step={false}")),
    )?;
    app.check(
        "原生控件属性类型诊断",
        &[
            "error[E0308]",
            "Form.rui:6:",
            "expected `i32`, found `bool`",
        ],
    )?;
    fs::write(
        form,
        form_source(header, &format!("<div>{template}{tag}</div>")),
    )?;
    app.check("模板与原生组件混合使用", &[])?;
    ensure!(
        main.matches("Counter::render").count() == 1,
        "expected one README entry point"
    );
    fs::write(
        src.join("main.rs"),
        main.replace("Counter::render", "widgets::Form::render"),
    )?;
    app.link("第三方模板与原生组件入口链接")
}

fn diagnostics(app: &Client<'_>, form: &Path, header: &str) -> Result<()> {
    let check = |case, source: &str, expected: &[&str]| {
        fs::write(form, source)?;
        app.check(case, expected)
    };
    check(
        "中文前缀后两个同值错误的字符列",
        &form_source(
            header,
            "<div>中文<Card value={false}/><Card value={false}/></div>",
        ),
        &[
            "error[E0308]",
            "expected `u32`, found `bool`",
            "Form.rui:4:21 ",
            "Form.rui:4:42 ",
        ],
    )?;
    check(
        "CRLF、文档注释和格式化导入的映射",
        &form_source(
            "/// Example\npub struct Props {}\nuse super::{Card};\n",
            "<Card value={false}/>",
        )
        .replace('\n', "\r\n"),
        &["error[E0308]", "Form.rui:6:14 "],
    )?;
    check(
        "缺少必填属性诊断",
        &form_source(header, "<Card/>"),
        &["error[E0063]", "Form.rui:4:2 "],
    )?;
    check(
        "循环内同名嵌套组件的两个属性表达式分别定位",
        &form_source(
            header,
            "<div>{#each 0..2 as i (i)}<div><Card value={i == 0}/><Card value={true}/></div>{/each}</div>",
        ),
        &["error[E0308]", "Form.rui:4:45 ", "Form.rui:4:67 "],
    )?;
    let maybe = form.with_file_name("Maybe.rui");
    fs::write(
        &maybe,
        "pub struct Props { pub caption: Option<String> } fn Maybe() -> View { return (<div/>); }",
    )?;
    check(
        "Option 无默认标记时仍为必填",
        &form_source("use super::Maybe;\n", "<Maybe/>"),
        &["error[E0063]", "Form.rui:4:2 ", "missing `caption`"],
    )?;
    fs::remove_file(maybe)?;
    check(
        "输入回调的载荷类型定位到处理器",
        &form_source(
            "#[derive(Default)] struct State;\nimpl State { fn edit(&mut self, _: u32) {} }\n",
            "<input value={String::new()} onInput={State::edit}/>",
        ),
        &[
            "error[E0308]",
            "Form.rui:5:39 ",
            "expected `Callback<String>`, found `Callback<u32>`",
        ],
    )?;
    check(
        "捕获参数类型不匹配定位到绑定方法",
        &form_source(
            "#[derive(Default)] struct State;\nimpl State { fn choose(&mut self, _: u32) {} }\n",
            "<button onClick={State::choose(false)}/>",
        ),
        &["error[E0277]", "Form.rui:5:18 ", "State::choose"],
    )?;
    check(
        "所有权和状态默认值同时报错的定位",
        "fn Form() -> View { return (<text/>); }\nstruct State { name: String }\nimpl State {\n    fn bad(&self) -> String { self.name }\n}",
        &[
            "error[E0507]",
            "Form.rui:4:31 ",
            "error[E0277]",
            "Form.rui:2:8 ",
        ],
    )?;
    check(
        "初始化函数签名诊断",
        "struct State;\nfn Form() -> View { return (<text/>); }\n#[rui::init]\nfn bad(_: Props) -> State { State }",
        &["Form.rui:4:1: #[rui::init] expects a synchronous fn(&Props) -> State"],
    )?;
    check(
        "缺少事件方法诊断",
        &form_source(
            "#[derive(Default)] struct State;\n",
            "<button onClick={State::missing}/>",
        ),
        &["error[E0599]", "Form.rui:4:25 "],
    )?;
    check(
        "内联样式类型诊断",
        &form_source("", "<div style={{ width: false }}/>"),
        &["error[E0277]", "Form.rui:3:22 "],
    )?;
    check(
        "内联颜色不能传像素小数",
        &form_source("", "<div style={{ border_color: 1.5 }}/>"),
        &["error[E0308]", "Form.rui:3:29 ", "expected `u32`"],
    )?;
    let broken = app.root.join("src/Broken.rui");
    fs::write(
        &broken,
        "fn Broken() -> View { return (\n<div></text>\n); }",
    )?;
    check(
        "跨文件标签闭合与未知工具类诊断",
        &form_source("", "<div>\n  <text class=\"fex\"/>\n</div>"),
        &[
            "Broken.rui:2:8: expected </div>",
            "Form.rui:4:15: unsupported class: fex",
        ],
    )?;
    fs::remove_file(broken)?;
    Ok(())
}
