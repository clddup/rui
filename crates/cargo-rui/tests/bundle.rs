#![cfg(target_os = "macos")]
mod support;
use std::{fs, os::unix::fs::symlink, path::Path, process::Command};

fn info(app: &Path) -> serde_json::Value {
    let output = Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(app.join("Contents/Info.plist"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    serde_json::from_slice(&output.stdout).unwrap()
}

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
        .env("CARGO_BUILD_BUILD_DIR", root.join("custom output"))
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
version = "1.2.3-rc.1+build.7"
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
    let info = info(&app);
    assert_eq!(info["CFBundleVersion"], "1.2.3");
    assert_eq!(info["CFBundleShortVersionString"], "1.2.3");
    assert_eq!(info["RuiPackageVersion"], "1.2.3-rc.1+build.7");
    assert_eq!(info["RuiCLIVersion"], env!("CARGO_PKG_VERSION"));
    assert_eq!(info["CFBundleName"], "desk");
    assert!(info.get("CFBundleIconFile").is_none());
    assert!(!app.join("Contents/Resources").exists());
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

#[test]
fn rui_config_and_overrides_publish_signed_app_with_all_icon_slots() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let manifest = root.join("Cargo.toml");
    fs::write(
        &manifest,
        r#"[package]
name = "desk_app"
version = "1.0.0"
edition = "2024"
[workspace]
"#,
    )
    .unwrap();
    let config = root.join("Rui.toml");
    fs::write(
        &config,
        r#"[app]
name = "应用 示例"
identifier = "org.example.desk"
[bundle]
icon = "resources/桌面 图标.png"
"#,
    )
    .unwrap();
    fs::create_dir(root.join("src")).unwrap();
    fs::create_dir(root.join("resources")).unwrap();
    fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
    fs::write(
        root.join("build.rs"),
        r#"fn main() {
        assert!(std::env::var_os("RUI_DEV_ICON").is_none());
        assert!(std::env::var_os("RUI_DEV_PREVIEW").is_none());
    }"#,
    )
    .unwrap();
    let run = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cargo-rui"));
        cmd.current_dir(root)
            .args(["rui", "bundle"])
            .env("CARGO_TARGET_DIR", root.join("out"))
            .env("CARGO_BUILD_BUILD_DIR", root.join("out"))
            .env("CARGO_NET_OFFLINE", "true")
            .env("RUI_DEV_PREVIEW", "1")
            .env("RUI_DEV_ICON", "inherited.png");
        cmd
    };
    let png = root.join("resources/桌面 图标.png");
    let out = root.join("out/bundle");
    support::png(&png, 1024);
    let bytes = fs::read(&png).unwrap();
    fs::write(&png, &bytes[..bytes.len() - 12]).unwrap(); // missing IEND
    let failed = run().output().unwrap();
    assert!(!failed.status.success());
    assert!(
        String::from_utf8_lossy(&failed.stderr).contains("invalid PNG"),
        "{failed:?}"
    );
    assert!(!out.exists());
    fs::write(&png, bytes).unwrap();
    for invalid in [
        &["--icon", "../bad.png"][..],
        &["--name", "../escape"],
        &["--name", "one", "--name", "two"],
        &["--icon", "bad.svg"],
    ] {
        assert!(
            !run().args(invalid).output().unwrap().status.success(),
            "{invalid:?}"
        );
    }
    let result = run().output().unwrap();
    assert!(result.status.success(), "{result:?}");
    let app = out.join("应用 示例.app");
    let plist = info(&app);
    assert_eq!(plist["CFBundleName"], "应用 示例");
    assert_eq!(plist["CFBundleDisplayName"], "应用 示例");
    assert_eq!(plist["CFBundleIdentifier"], "org.example.desk");
    assert_eq!(plist["CFBundleExecutable"], "desk_app");
    assert!(app.join("Contents/MacOS/desk_app").is_file());
    let resources = app.join("Contents/Resources");
    assert_eq!(fs::read_dir(&resources).unwrap().count(), 1);
    let icns = resources.join(plist["CFBundleIconFile"].as_str().unwrap());
    let set = root.join("unpacked.iconset");
    let result = Command::new("/usr/bin/iconutil")
        .args(["-c", "iconset", "-o"])
        .arg(&set)
        .arg(&icns)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    for size in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            let slot = set.join(format!("icon_{size}x{size}{suffix}.png"));
            let data = fs::read(&slot).unwrap_or_else(|err| panic!("{slot:?}: {err}"));
            let (w, h) = png::Decoder::new(std::io::Cursor::new(data))
                .read_info()
                .unwrap()
                .info()
                .size();
            assert_eq!((w, h), (size * scale, size * scale));
        }
    }
    assert!(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(&app)
            .status()
            .unwrap()
            .success()
    );
    assert!(!run().output().unwrap().status.success());

    // Validate only the effective strings. Each explicit option can replace
    // an invalid value, even when invoked outside the package.
    let invalid = fs::read_to_string(&config)
        .unwrap()
        .replace("应用 示例", "../bad")
        .replace("org.example.desk", "bad")
        .replace("resources/桌面 图标.png", "../bad.svg");
    fs::write(&config, invalid).unwrap();
    assert!(!run().output().unwrap().status.success());
    fs::remove_file(png).unwrap();
    support::png(&root.join("override.png"), 16);
    let result = run()
        .current_dir(root.join("src"))
        .arg("--manifest-path")
        .arg(&manifest)
        .args([
            "--icon",
            "override.png",
            "--name",
            "覆盖",
            "--identifier",
            "org.example.other",
        ])
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    let overridden = info(&out.join("覆盖.app"));
    assert_eq!(overridden["CFBundleIdentifier"], "org.example.other");
    assert_eq!(overridden["CFBundleDisplayName"], "覆盖");
    assert_eq!(overridden["CFBundleExecutable"], "desk_app");
    assert_eq!(fs::read_dir(out).unwrap().count(), 2);
}
