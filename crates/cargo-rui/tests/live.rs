use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn requires_an_explicit_manifest_and_one_preview_mode() {
    for (args, reason) in [
        (&[][..], "--manifest-path"),
        (&["--live", "--restart"][..], "mutually exclusive"),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_cargo-rui"))
            .args(["rui", "dev"])
            .args(args)
            .output()
            .unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains(reason));
    }
}

struct Session {
    root: PathBuf,
    child: Child,
}

impl Session {
    fn until(&mut self, condition: impl Fn(&str) -> bool) {
        let start = Instant::now();
        loop {
            let log = fs::read_to_string(self.root.join("log")).unwrap();
            if condition(&log) {
                return;
            }
            assert!(
                self.child.try_wait().unwrap().is_none()
                    && start.elapsed() < Duration::from_secs(60),
                "live preview failed: {log}"
            );
            thread::sleep(Duration::from_millis(40));
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = fs::write(self.root.join("stop"), "");
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn live_preserves_the_compiled_baseline_and_publishes_only_valid_batches() {
    let dir = tempfile::Builder::new()
        .prefix("rui live ")
        .tempdir()
        .unwrap();
    let root = dir.path().canonicalize().unwrap();
    let helper = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../rui-build")
        .canonicalize()
        .unwrap();
    fs::create_dir_all(root.join("src/ui")).unwrap();
    fs::create_dir_all(root.join("other/src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        format!(
            r#"[package]
name = "sample"
version = "0.1.0"
edition = "2024"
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
        root.join("build.rs"),
        r#"fn main() {
        assert!(!std::path::Path::new("built").exists(), "unexpected rebuild");
        rui_build::build().unwrap();
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
        let generated = std::fs::read_to_string(out.join("rui/App.rs")).unwrap();
        assert!(generated.contains("::rui::__private::live"));
        std::fs::write("built", "").unwrap();
        // Simulate an editor racing compilation, after the helper consumed the input.
        std::fs::write("src/App.rui", "<div>raced</div>").unwrap();
    }"#,
    )
    .unwrap();
    let main = root.join("src/main.rs");
    let program = r#"fn main() {
        let path = std::path::PathBuf::from(std::env::var_os("RUI_LIVE_FILE").unwrap());
        assert!(path.is_absolute());
        assert!(!std::path::Path::new("path").exists(), "unexpected restart");
        std::fs::write("path", path.to_str().unwrap()).unwrap();
        for _ in 0..1200 {
            if std::path::Path::new("stop").exists() { return; }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }"#;
    fs::write(&main, program).unwrap();
    let app = root.join("src/App.rui");
    let panel = root.join("src/ui/Panel.rui");
    let original = r#"<div class="flex">hello</div>"#;
    fs::write(&app, original).unwrap();
    fs::write(&panel, "<text>\"first\"</text>").unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_cargo-rui"))
        .args(["rui", "dev", "--live", "--manifest-path"])
        .arg(root.join("Cargo.toml"))
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_TARGET_DIR", root.join("out"))
        .stderr(Stdio::from(fs::File::create(root.join("log")).unwrap()))
        .spawn()
        .unwrap();
    let mut session = Session {
        root: root.clone(),
        child,
    };
    session.until(|log| log.contains("Live update rejected"));
    let path = PathBuf::from(fs::read_to_string(root.join("path")).unwrap());
    let state = || serde_json::from_slice::<Value>(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        state(),
        json!({"src/App.rui":["flex","hello"],"src/ui/Panel.rui":["first"]})
    );
    let edit = r#"<div class="p-2">你好</div>"#;
    fs::write(&app, edit).unwrap();
    fs::write(&panel, "<text>\"second\"</text>").unwrap();
    session.until(|log| log.contains("Live templates updated"));
    let good = state();
    assert_eq!(
        good,
        json!({"src/App.rui":["p-2","你好"],"src/ui/Panel.rui":["second"]})
    );
    fs::write(&panel, "<text>\"third\"</text>").unwrap();
    for (i, invalid) in [
        edit.replace("p-2", "unknown-utility"),
        "<div>".into(),
        format!("<script>struct State;</script>{edit}"),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(&app, invalid).unwrap();
        session.until(|log| log.matches("Live update rejected").count() >= 2 + i);
        assert_eq!(state(), good);
    }
    fs::remove_file(&panel).unwrap();
    session.until(|log| log.contains("file set changed"));
    fs::write(&main, "compile_error!(\"no rebuild\");").unwrap();
    session.until(|log| log.contains("Rust or manifest changed"));
    fs::write(&app, [0xff]).unwrap();
    session.until(|log| log.contains("Live watch failed"));
    assert_eq!(state(), good);
    fs::write(&main, program).unwrap();
    fs::write(&panel, "<text>\"third\"</text>").unwrap();
    fs::write(&app, original).unwrap();
    session.until(|log| log.matches("Live templates updated").count() == 2);
    assert_eq!(
        state(),
        json!({"src/App.rui":["flex","hello"],"src/ui/Panel.rui":["third"]})
    );
    fs::write(root.join("stop"), "").unwrap();
    assert!(session.child.wait().unwrap().success());
    assert!(!path.exists());
}
