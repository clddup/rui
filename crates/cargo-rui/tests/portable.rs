#![cfg(any(windows, target_os = "linux"))]

use std::{fs, process::Command};

#[test]
fn package_selected_native_binary_and_run_after_relocation() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("portable app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("Cargo.toml"),
        r#"[workspace]
[package]
name = "portable-check"
version = "1.2.3-rc.1"
edition = "2024"
[[bin]]
name = "desk"
path = "desk.rs"
"#,
    )
    .unwrap();
    fs::write(
        app.join("Rui.toml"),
        "[app]\nidentifier = 'org.example.portable'\n",
    )
    .unwrap();
    fs::write(
        app.join("desk.rs"),
        r#"fn main(){println!("portable-ok");}"#,
    )
    .unwrap();
    let bundle = |extra: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_cargo-rui"))
            .args(["bundle", "--bin", "desk", "--out-dir", "out"])
            .args(extra)
            .env("CARGO_NET_OFFLINE", "true")
            .env("CARGO_TARGET_DIR", app.join("target"))
            .env("CARGO_BUILD_BUILD_DIR", app.join("target"))
            .current_dir(&app)
            .output()
            .unwrap()
    };
    let path = app.join("out/desk.tar.gz");
    assert!(!bundle(&["--name", "override"]).status.success());
    assert!(!path.exists());
    let result = bundle(&[]);
    assert!(result.status.success(), "{result:?}");
    let bytes = fs::read(&path).unwrap();
    assert!(!bundle(&[]).status.success());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(bytes.as_slice()));
    let dest = tmp.path().join("relocated");
    tar.unpack(&dest).unwrap();
    assert_eq!(fs::read_dir(&dest).unwrap().count(), 2);
    let exe = format!("desk{}", std::env::consts::EXE_SUFFIX);
    let meta: serde_json::Value =
        serde_json::from_slice(&fs::read(dest.join("rui-app.json")).unwrap()).unwrap();
    assert_eq!(meta["identifier"], "org.example.portable");
    assert_eq!(meta["name"], "portable-check");
    assert_eq!(meta["version"], "1.2.3-rc.1");
    assert_eq!(meta["rui_cli_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(meta["arch"], std::env::consts::ARCH);
    assert_eq!(meta["os"], std::env::consts::OS);
    assert_eq!(meta["executable"], exe);
    fs::rename(&app, tmp.path().join("unavailable")).unwrap();
    let run = Command::new(dest.join(exe))
        .current_dir(tmp.path())
        .output()
        .unwrap();
    assert!(run.status.success());
    assert_eq!(run.stdout, b"portable-ok\n");
}
