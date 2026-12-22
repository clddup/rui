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
    for name in ["consumer", "notes", "workbench"] {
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

fn manifest(root: &Path, text: &str, prefix: &str) -> Result<toml::Table> {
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
                    .and_then(|s| s.strip_prefix(prefix))
                    .context("unexpected path dependency")?;
                *path = toml::Value::try_from(root.join(rel))?;
            }
        }
    }
    Ok(manifest)
}

fn verify_new(repo: &Client<'_>, fresh: bool) -> Result<()> {
    let dir = Builder::new().prefix("rui outer workspace ").tempdir()?;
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
    ensure!(fs::read_dir(empty)?.next().is_none() && fs::read_to_string(file)? == "untouched");
    println!("[PASS] 保留已有空目录、文件和链接目标");
    run(&mut new("explicit-app"))?;
    println!("[PASS] 显式源码路径、成员通配符与框架包名保护");
    let dest = parent.root.join("my-app");
    let mut discover = repo.plugin(&["rui", "new"]);
    run(discover
        .current_dir(repo.root.join("examples/starter"))
        .arg(&dest))?;
    let generated: toml::Table = fs::read_to_string(dest.join("Cargo.toml"))?.parse()?;
    ensure!(
        generated["workspace"].is_table(),
        "expected independent root"
    );
    for (section, name) in [
        ("dependencies", "rui"),
        ("dependencies", "rui-kit"),
        ("build-dependencies", "rui-build"),
    ] {
        let path = generated[section][name]["path"]
            .as_str()
            .context("missing starter dependency path")?;
        ensure!(
            Path::new(path) == repo.root.canonicalize()?.join("crates").join(name),
            "incorrect dependency: {path}"
        );
    }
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
    app.link("新项目入口链接")?;
    let workspace: toml::Table = fs::read_to_string(repo.root.join("Cargo.toml"))?.parse()?;
    ensure!(
        generated["profile"]["release"] == workspace["profile"]["release"]
            && generated["profile"].get("dev").is_none(),
        "expected the workspace release profile only"
    );
    #[cfg(target_os = "macos")]
    verify_bundle(&app, fresh)?;
    check_starter_and_library(&app, generated)?;
    let edited = "<script>use rui_kit::Panel;</script><Panel><text>Independent</text></Panel>";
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

#[cfg(target_os = "macos")]
fn verify_bundle(app: &Client<'_>, fresh: bool) -> Result<()> {
    run(&mut app.plugin(&[
        "rui",
        "bundle",
        "--manifest-path",
        "Cargo.toml",
        "--identifier",
        "local.rui.starter",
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
    let dependencies: toml::Table = r#"
        [dependencies]
        inbox-controls = { path = "../controls" }
        [dev-dependencies]
        gpui = { version = "=0.3.0", features = ["test-support"] }
        serde_json = "1"
    "#
    .parse()?;
    generated["dependencies"].as_table_mut().unwrap().insert(
        "inbox-controls".into(),
        dependencies["dependencies"]["inbox-controls"].clone(),
    );
    generated.insert(
        "dev-dependencies".into(),
        dependencies["dev-dependencies"].clone(),
    );
    fs::write(app.root.join("Cargo.toml"), generated.to_string())?;
    for name in ["Inbox.rui", "WindowDesk.rui", "acceptance.rs"] {
        fs::copy(fixtures.join(name), app.root.join("src").join(name))?;
    }
    writeln!(
        fs::OpenOptions::new()
            .append(true)
            .open(app.root.join("src/main.rs"))?,
        "\n#[cfg(test)] mod acceptance;"
    )?;
    run(&mut app.client(&["test", "--quiet"]))?;
    println!("[PASS] 脚手架清单与仓库外自建组件库：交互、回调、明暗主题");
    // A separate executable consumes the live compiler protocol via the
    // public CLI. Its synthetic GPUI window exits after the first repaint.
    let preview = app.root.join("../live-app");
    fs::create_dir_all(preview.join("src"))?;
    let preview = preview.canonicalize()?;
    library["package"]["name"] = "live-app".into();
    library["dependencies"].as_table_mut().unwrap().insert(
        "gpui".into(),
        dependencies["dev-dependencies"]["gpui"].clone(),
    );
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
    fs::write(
        app.root.join("Cargo.toml"),
        manifest(root, &text, "../../")?.to_string(),
    )?;
    fs::copy(example.join("build.rs"), app.root.join("build.rs"))?;
    for entry in WalkDir::new(example.join("src")) {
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

fn plugin_path(repo: &Workspace<'_>) -> Result<OsString> {
    let exe = build_binary(repo, "crates/cargo-rui", "cargo-rui", false)?;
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
            .find(|(key, _)| *key == lang)
            .map(|(_, text)| text)
            .with_context(|| format!("missing README {lang} example"))
    };
    let package = "[package]\nname='rui-standalone-check'\nversion='0.1.0'\nedition='2024'";
    let mut deps = manifest(root, &format!("{package}\n{}", example("toml")?), "../rui/")?;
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

    fs::write(
        widgets.join("Card.rui"),
        r#"<script>pub struct Props { pub value: u32 }</script>
<text class={String::from("flex")}>{props.value}</text>"#,
    )?;
    let form = widgets.join("Form.rui");
    let header = "<script>use super::Card;</script>\n";
    fs::write(&form, format!("{header}<Card value={{42}}/>"))?;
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
    let header = "<script>\nuse widget_lib::StepButton;\n#[derive(Default)] struct State(i32);\nimpl State { fn change(&mut self, v: i32) { self.0 = v; } }\n</script>\n";
    let template = "<StepButton step={2} onStep={State::change}>Add</StepButton>";
    fs::write(&form, format!("{header}{template}"))?;
    app.check("不注册原生标签直接使用第三方模板", &[])?;
    let alias = header.replace(
        "use widget_lib::StepButton;",
        "use widget_lib::StepButton as Add;",
    );
    fs::write(
        &form,
        format!("{alias}<Add onStep={{State::change}}>Add</Add>"),
    )?;
    app.check("重命名外部组件并省略默认属性", &[])?;
    fs::write(&form, format!("{alias}<Add>Add</Add>"))?;
    app.check("有默认属性仍要求回调", &["on_step", "error[E0061]"])?;
    fs::write(
        &form,
        format!("{alias}<Add unknown={{2}} onStep={{State::change}}>Add</Add>"),
    )?;
    app.check(
        "拒绝未声明的组件属性",
        &["error[E0599]", "unknown", "Form.rui:6:6 "],
    )?;

    fs::write(
        &form,
        format!(
            r#"{alias}<Add onStep={{State::change}}>Add
    <fill name="unknown">Extra</fill>
</Add>"#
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
    fs::write(&form, format!("{native}{tag}"))?;
    app.check("第三方原生控件与工具类", &[])?;
    fs::write(&form, format!("{native}<stepper step={{3}}/>"))?;
    app.check(
        "原生控件必填事件诊断",
        &["Form.rui:6:2: missing required `on_step` on <stepper>"],
    )?;
    fs::write(
        &form,
        format!("{native}{}", tag.replace("step={3}", "step={false}")),
    )?;
    app.check(
        "原生控件属性类型诊断",
        &[
            "error[E0308]",
            "Form.rui:6:",
            "expected `i32`, found `bool`",
        ],
    )?;
    fs::write(form, format!("{header}<div>{template}{tag}</div>"))?;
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
        &format!("{header}<div>中文<Card value={{false}}/><Card value={{false}}/></div>"),
        &[
            "error[E0308]",
            "expected `u32`, found `bool`",
            "Form.rui:2:21 ",
            "Form.rui:2:42 ",
        ],
    )?;
    check(
        "CRLF、文档注释和格式化导入的映射",
        "<script>\r\n/// Example\r\npub struct Props {}\r\nuse super::{Card};\r\n</script>\r\n<Card value={false}/>",
        &["error[E0308]", "Form.rui:6:14 "],
    )?;
    check(
        "缺少必填属性诊断",
        &format!("{header}<Card/>"),
        &["error[E0063]", "Form.rui:2:2 "],
    )?;
    check(
        "所有权和状态默认值同时报错的定位",
        "<script>\nstruct State { name: String }\nimpl State {\n    fn bad(&self) -> String { self.name }\n}\n</script>\n<text/>",
        &[
            "error[E0507]",
            "Form.rui:4:31 ",
            "error[E0277]",
            "Form.rui:2:8 ",
        ],
    )?;
    check(
        "初始化函数签名诊断",
        "<script>\nstruct State;\n#[rui::init]\nfn bad(_: Props) -> State { State }\n</script>\n<text/>",
        &["error[E0308]", "Form.rui:4:4 "],
    )?;
    check(
        "缺少事件方法诊断",
        "<script>\n#[derive(Default)] struct State;\n</script>\n<button onClick={State::missing}/>",
        &["error[E0599]", "Form.rui:4:25 "],
    )?;
    check(
        "内联样式类型诊断",
        "<div style={{ width: false }}/>",
        &["error[E0277]", "Form.rui:1:22 "],
    )?;
    check(
        "内联颜色不能传像素小数",
        "<div style={{ border_color: 1.5 }}/>\n",
        &["error[E0308]", "Form.rui:1:29", "expected `u32`"],
    )?;
    let broken = app.root.join("src/Broken.rui");
    fs::write(&broken, "<div></text>")?;
    check(
        "跨文件标签闭合与未知工具类诊断",
        "<div>\n  <text class=\"fex\"/>\n</div>",
        &[
            "Broken.rui:1:8: expected </div>",
            "Form.rui:2:15: unsupported class: fex",
        ],
    )?;
    fs::remove_file(broken)?;
    Ok(())
}
