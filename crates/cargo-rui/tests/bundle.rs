#![cfg(target_os = "macos")]
use std::{fs, os::unix::fs::symlink, path::Path, process::Command};

fn bundle(root: &Path, id: &str, bin: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_cargo-rui"));
    cmd.current_dir(root)
        .args([
            "rui",
            "bundle",
            "--manifest-path",
            "Cargo.toml",
            "--identifier",
            id,
            "--bin",
            bin,
        ])
        .env("CARGO_TARGET_DIR", root.join("custom output"))
        .env("RUI_LIVE_PACKAGE", root)
        .env("CARGO_NET_OFFLINE", "true");
    cmd
}

#[test]
fn packages_only_the_selected_release_and_never_overwrites() {
    let temp = tempfile::Builder::new()
        .prefix("rui bundle ")
        .tempdir()
        .unwrap();
    let root = temp.path();
    fs::write(
        root.join("Cargo.toml"),
        r#"
[workspace]
members = ["other"]
default-members = [".", "other"]
[workspace.package]
version = "1.2.3-rc.1"
[package]
name = "client"
version.workspace = true
edition = "2024"
[[bin]]
name = "desk"
path = "main.rs"
"#,
    )
    .unwrap();
    fs::create_dir(root.join("other")).unwrap();
    fs::write(
        root.join("other/Cargo.toml"),
        "[package]\nname='other'\nversion='0.1.0'\n[[bin]]\nname='desk'\npath='main.rs'",
    )
    .unwrap();
    fs::write(
        root.join("other/main.rs"),
        "compile_error!(\"wrong package\");",
    )
    .unwrap();
    fs::write(
        root.join("build.rs"),
        r#"fn main() {
        assert_eq!(std::env::var("PROFILE").unwrap(), "release");
        assert!(std::env::var_os("RUI_LIVE_PACKAGE").is_none());
        std::fs::create_dir_all("race/desk.app").unwrap();
    }"#,
    )
    .unwrap();
    fs::write(root.join("main.rs"), "fn main() { print!(\"selected\"); }").unwrap();
    let run = || bundle(root, "org.example.desk", "desk");
    for (id, bin) in [("a..b", "desk"), ("a/b.c", "desk"), ("org.app", "../desk")] {
        assert!(!bundle(root, id, bin).output().unwrap().status.success());
    }
    let race = run().args(["--out-dir", "race"]).output().unwrap();
    assert!(!race.status.success());
    assert_eq!(fs::read_dir(root.join("race")).unwrap().count(), 1);
    assert_eq!(fs::read_dir(root.join("race/desk.app")).unwrap().count(), 0);
    let result = run().output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let app = root.join("custom output/bundle/desk.app");
    let executable = app.join("Contents/MacOS/desk");
    let output = Command::new(&executable).output().unwrap();
    assert!(output.status.success());
    assert_eq!(output.stdout, b"selected");
    let version = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleVersion", "raw"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&version.stdout).trim(), "1.2.3");
    assert!(!run().output().unwrap().status.success());
    let link = root.join("desk.app");
    symlink("missing", &link).unwrap();
    assert!(
        !run()
            .args(["--out-dir", "."])
            .output()
            .unwrap()
            .status
            .success()
    );
    assert!(link.is_symlink());
    assert!(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(app)
            .status()
            .unwrap()
            .success()
    );
}
