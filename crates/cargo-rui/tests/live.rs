#[cfg(target_os = "macos")]
mod support;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn dev_requires_a_package_in_the_current_directory_and_one_preview_mode() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("Cargo.toml"), "[workspace]\n").unwrap();
    let nested = root.join("nested");
    fs::create_dir(&nested).unwrap();
    for (cwd, args, reason) in [
        (nested.as_path(), &[][..], "Cargo.toml not found"),
        (root, &[][..], "virtual workspace"),
        (root, &["--manifest-path"][..], "expected Cargo.toml path"),
        (
            root,
            &["--manifest-path", "--restart"][..],
            "expected Cargo.toml path",
        ),
        (
            root,
            &["--live", "--bin", "--restart"][..],
            "expected binary name",
        ),
        (
            root,
            &["--bin", "--manifest-path", "Cargo.toml"][..],
            "expected binary name",
        ),
        (root, &["--live", "--restart"][..], "mutually exclusive"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_cargo-rui"))
            .current_dir(cwd)
            .args(["rui", "dev"])
            .args(args)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(reason),
            "{out:?}"
        );
    }
}

struct Session {
    dir: tempfile::TempDir,
    child: Child,
}

impl Session {
    fn until(&mut self, condition: impl Fn(&str) -> bool) {
        self.wait_for(Duration::from_secs(60), condition);
    }

    fn wait_for(&mut self, timeout: Duration, condition: impl Fn(&str) -> bool) {
        let start = Instant::now();
        loop {
            let log = fs::read_to_string(self.dir.path().join("log")).unwrap();
            if condition(&log) {
                return;
            }
            if let Some(status) = self.child.try_wait().unwrap() {
                panic!("live preview exited with {status}: {log}");
            }
            assert!(
                start.elapsed() < timeout,
                "live preview timed out after {timeout:?}: {log}"
            );
            thread::sleep(Duration::from_millis(40));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = fs::write(self.dir.path().join("stop"), "");
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const APP: &str = r#"fn App() -> View {
    let value = 1;
    return (<div class="flex">hello{value}</div>);
}"#;

fn panel(text: &str) -> String {
    format!("fn Panel() -> View {{ return (<text>\"{text}\"</text>); }}")
}

fn start() -> Session {
    let dir = tempfile::Builder::new()
        .prefix("rui live ")
        .tempdir()
        .unwrap();
    let root = dir.path().canonicalize().unwrap();
    // Cargo runs integration tests from the package directory. The executable
    // may be reused from a release snapshot whose absolute path no longer exists.
    let helper = Path::new("../rui-build").canonicalize().unwrap();
    fs::create_dir_all(root.join("src/ui")).unwrap();
    fs::create_dir_all(root.join("注册")).unwrap();
    fs::create_dir_all(root.join("other/src")).unwrap();
    #[cfg(target_os = "macos")]
    support::png(&root.join("app.png"), 64);
    let config = if cfg!(target_os = "macos") {
        "[bundle]\nicon='app.png'"
    } else {
        ""
    };
    fs::write(root.join("Rui.toml"), config).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        format!(
            r#"[package]
name = "sample"
version = "0.1.0"
edition = "2024"
build = "注册/脚本.rs"
[build-dependencies]
rui-build = {{ path = {helper:?} }}
[workspace]
members = ["other"]
default-members = [".", "other"]
"#
        ),
    )
    .unwrap();
    fs::write(root.join("other/Cargo.toml"), "[package]\nname='other'\nversion='0.1.0'\nedition='2024'\n[[bin]]\nname='sample'\npath='src/main.rs'\n").unwrap();
    fs::write(
        root.join("other/src/main.rs"),
        "compile_error!(\"must not build workspace defaults\");",
    )
    .unwrap();
    fs::write(
        root.join("注册/脚本.rs"),
        r#"fn main() {
        assert!(std::env::var_os("RUI_DEV_ICON").is_none());
        assert!(!std::path::Path::new("built").exists(), "unexpected rebuild");
        rui_build::build().unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let generated = std::fs::read_to_string(out.join("rui/App.rs")).unwrap();
        assert!(generated.contains("::rui::__private::live"));
        std::fs::write("built", "").unwrap();
        // Simulate an editor racing compilation, after the helper consumed the input.
        let source = std::fs::read_to_string("src/App.rui").unwrap();
        std::fs::write("src/App.rui", source.replace("div", "text").replace("hello", "raced")).unwrap();
    }"#,
    )
    .unwrap();
    let main = root.join("src/main.rs");
    let program = r#"fn main() {
        let path = std::path::PathBuf::from(std::env::var_os("RUI_LIVE_FILE").unwrap());
        assert!(path.is_absolute());
        let icon = cfg!(target_os="macos").then(|| std::env::current_dir().unwrap().join("app.png"));
        assert_eq!(option_env!("RUI_DEV_PREVIEW"), Some("1"));
        assert_eq!(std::env::var_os("RUI_DEV_ICON").map(std::path::PathBuf::from), icon);
        assert!(!std::path::Path::new("path").exists(), "unexpected restart");
        let running = std::fs::File::create("running").unwrap();
        running.lock().unwrap();
        std::fs::write("path.tmp", path.to_str().unwrap()).unwrap();
        std::fs::rename("path.tmp", "path").unwrap();
        for _ in 0..1200 {
            if std::path::Path::new("stop").exists() { return; }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }"#;
    fs::write(&main, program).unwrap();
    fs::write(root.join("src/App.rui"), APP).unwrap();
    fs::write(root.join("src/ui/Panel.rui"), panel("first")).unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_cargo-rui"))
        .current_dir(&root)
        .args(["rui", "dev", "--live"])
        .env("CARGO_NET_OFFLINE", "true")
        .env("RUI_DEV_ICON", "inherited.png")
        .env("CARGO_TARGET_DIR", root.join("out"))
        .env("CARGO_BUILD_BUILD_DIR", root.join("out"))
        .stderr(Stdio::from(fs::File::create(root.join("log")).unwrap()))
        .spawn()
        .unwrap();
    let mut session = Session { dir, child };
    // A cold build can take over a minute on Windows. Start the update
    // deadline only after the preview holds its lock and publishes the path.
    session.wait_for(Duration::from_secs(300), |_| root.join("path").is_file());
    session.until(|log| log.contains("Live update rejected"));
    session
}

#[test]
fn live_preserves_the_compiled_baseline_and_publishes_only_valid_batches() {
    let mut session = start();
    let root = session.dir.path().to_owned();
    let main = root.join("src/main.rs");
    let program = fs::read(&main).unwrap();
    let app = root.join("src/App.rui");
    let nested = root.join("src/ui/Panel.rui");
    let path = PathBuf::from(fs::read_to_string(root.join("path")).unwrap());
    let state = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        state(),
        json!({"src/App.rui":["flex","hello"],"src/ui/Panel.rui":["first"]})
    );
    let edit = APP.replace("flex", "p-2").replace("hello", "你好");
    fs::write(&app, &edit).unwrap();
    fs::write(&nested, panel("second")).unwrap();
    session.until(|log| log.contains("Live templates updated"));
    let good = state();
    assert_eq!(
        good,
        json!({"src/App.rui":["p-2","你好"],"src/ui/Panel.rui":["second"]})
    );
    fs::write(&nested, panel("third")).unwrap();
    for (i, invalid) in [
        edit.replace("p-2", "unknown-utility"),
        edit.replace("</div>", "</text>"),
        edit.replace("{value}", "{value + 1}"),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&app, invalid).unwrap();
        session.until(|log| log.matches("Live update rejected").count() >= 2 + i);
        assert_eq!(state(), good);
    }
    fs::remove_file(&nested).unwrap();
    session.until(|log| log.contains("file set changed"));
    #[cfg(target_os = "macos")]
    {
        let icon = root.join("app.png");
        let original = fs::read(&icon).unwrap();
        // Atomic saves can preserve both length and timestamp. Corrupt the
        // image signature without changing the file size, then restore it.
        let replacement = root.join("new.png");
        let mut changed = original.clone();
        changed[0] ^= 1;
        fs::write(&replacement, changed).unwrap();
        fs::File::options()
            .write(true)
            .open(&replacement)
            .unwrap()
            .set_modified(icon.metadata().unwrap().modified().unwrap())
            .unwrap();
        fs::rename(replacement, &icon).unwrap();
        session.until(|log| log.contains("Application icon changed; rebuild required"));
        assert_eq!(state(), good);
        fs::write(&icon, original).unwrap();
    }
    let config = root.join("Rui.toml");
    let original = fs::read(&config).unwrap();
    fs::write(&config, "[app.").unwrap();
    session.until(|log| log.contains("Rui.toml changed; rebuild required"));
    assert_eq!(state(), good);
    fs::write(config, original).unwrap();
    let manifest = root.join("Cargo.toml");
    let original = fs::read(&manifest).unwrap();
    fs::write(&manifest, "[package.").unwrap();
    session.until(|log| log.contains("Rust or manifest changed; rebuild required"));
    assert_eq!(state(), good);
    fs::write(&manifest, original).unwrap();
    let script = root.join("注册/脚本.rs");
    let original = fs::read(&script).unwrap();
    fs::remove_file(&script).unwrap();
    session.until(|log| log.contains("Build script changed; rebuild required"));
    assert_eq!(state(), good);
    fs::write(&script, "fn main() {}").unwrap();
    session.until(|log| {
        log.matches("Build script changed; rebuild required")
            .count()
            >= 2
    });
    assert_eq!(state(), good);
    fs::write(&script, original).unwrap();
    let icon = root.join("src/assets/icons/icon.SVG");
    fs::create_dir_all(icon.parent().unwrap()).unwrap();
    fs::write(
        &icon,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><path d="M0 0H8V8Z"/></svg>"#,
    )
    .unwrap();
    session.until(|log| log.contains("Embedded assets changed; rebuild required"));
    assert_eq!(state(), good);
    fs::rename(icon, root.join("src/ui/ignored.svg")).unwrap();
    fs::write(root.join("src/assets/ignored.txt"), "ignored").unwrap();
    fs::write(&main, "compile_error!(\"no rebuild\");").unwrap();
    session.until(|log| log.matches("Rust or manifest changed").count() >= 2);
    fs::write(&app, [0xff]).unwrap();
    session.until(|log| log.contains("Live watch failed"));
    assert_eq!(state(), good);
    fs::write(&main, program).unwrap();
    fs::write(&nested, panel("third")).unwrap();
    fs::write(&app, APP).unwrap();
    session.until(|log| log.matches("Live templates updated").count() == 2);
    assert_eq!(
        state(),
        json!({"src/App.rui":["flex","hello"],"src/ui/Panel.rui":["third"]})
    );
    fs::write(root.join("stop"), "").unwrap();
    assert!(session.child.wait().unwrap().success());
    assert!(!path.exists());
}

#[test]
fn changing_a_render_local_stops_the_old_preview_and_requires_a_rebuild() {
    let mut session = start();
    let root = session.dir.path();
    let running = fs::File::open(root.join("running")).unwrap();
    assert!(matches!(
        running.try_lock(),
        Err(fs::TryLockError::WouldBlock)
    ));
    fs::write(
        root.join("src/App.rui"),
        APP.replace("value = 1", "value = 2"),
    )
    .unwrap();
    assert_eq!(session.child.wait().unwrap().code(), Some(1));
    let log = fs::read_to_string(root.join("log")).unwrap();
    assert!(log.contains("src/App.rui: component Rust changed"), "{log}");
    assert!(log.contains("run --live again to rebuild"), "{log}");
    // The child holds this lock throughout its lifetime. Removing the live
    // file or just exiting the watcher would not release it.
    running.try_lock().unwrap();
}
