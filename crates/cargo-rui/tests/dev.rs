#[cfg(target_os = "macos")]
mod support;
use std::{
    fs,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn dev_keeps_the_running_preview_until_the_next_successful_build() {
    exercise_preview(false);
}

#[test]
fn interrupt_reaps_the_child_and_removes_the_copy() {
    exercise_preview(true);
}

#[test]
fn rename_during_build_follows_package_and_preserves_an_explicit_bin() {
    for explicit in [false, true] {
        let dir = tempfile::Builder::new().prefix("预览 ").tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::create_dir(root.join("src")).unwrap();
        fs::create_dir(root.join("工具")).unwrap();
        let bin = if explicit {
            "[[bin]]\nname='before'\npath='src/main.rs'\n"
        } else {
            ""
        };
        fs::write(
            root.join("Cargo.toml"),
            format!("[package]\nname='before'\nversion='0.1.0'\nedition='2024'\nbuild='工具/build.rs'\n{bin}[workspace]\n"),
        ).unwrap();
        fs::write(
            root.join("工具/build.rs"),
            r#"fn main() {
            if env!("CARGO_PKG_NAME") == "before" {
                let cargo = std::fs::read_to_string("Cargo.toml").unwrap();
                std::fs::write("Cargo.toml", cargo.replacen("'before'", "'after'", 1)).unwrap();
            }
        }"#,
        )
        .unwrap();
        fs::write(root.join("src/main.rs"), r#"fn main() {
            std::fs::write("launched", concat!(env!("CARGO_PKG_NAME"), "/", env!("CARGO_BIN_NAME"))).unwrap();
        }"#).unwrap();
        let log = root.join("log");
        let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-rui"));
        command.args(["rui", "dev", "--restart"]);
        if explicit {
            command.args(["--bin", "before"]);
        }
        let mut child = command
            .current_dir(&root)
            .env("CARGO_TARGET_DIR", root.join("out"))
            .env("CARGO_BUILD_BUILD_DIR", root.join("out"))
            .env("CARGO_NET_OFFLINE", "true")
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(30)
                || fs::read_to_string(&log).unwrap().contains("Build failed")
            {
                let _ = child.kill();
                let _ = child.wait();
                panic!("{}", fs::read_to_string(log).unwrap());
            }
            thread::sleep(Duration::from_millis(40));
        }
        assert!(
            child.wait().unwrap().success(),
            "{}",
            fs::read_to_string(log).unwrap()
        );
        assert_eq!(
            fs::read_to_string(root.join("launched")).unwrap(),
            if explicit {
                "after/before"
            } else {
                "after/after"
            }
        );
    }
}

fn exercise_preview(interrupt: bool) {
    let dir = tempfile::Builder::new()
        .prefix("rui dev ")
        .tempdir()
        .unwrap();
    let root = dir.path().canonicalize().unwrap();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname='preview'\nversion='0.1.0'\nedition='2024'\n[workspace]\n",
    )
    .unwrap();
    // Mirror the two Cargo inputs used by rui-build without compiling the
    // entire build dependency graph in this process-lifecycle test.
    fs::write(root.join("build.rs"), r#"fn main() {
        std::fs::write("registration", "one").unwrap();
        assert!(std::env::var_os("RUI_DEV_ICON").is_none());
        println!("cargo:rerun-if-changed=src");
        println!("cargo:rerun-if-env-changed=RUI_DEV_ASSETS");
        let input = std::fs::read("src/assets/icons/示例 图.SvG").unwrap_or_default();
        std::fs::write(std::path::Path::new(&std::env::var_os("OUT_DIR").unwrap()).join("icon"), input).unwrap();
    }"#).unwrap();
    let script = root.join("build.rs");
    fs::File::options()
        .write(true)
        .open(&script)
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_000_000_000))
        .unwrap();
    let source = root.join("src/main.rs");
    fs::write(
        &source,
        r#"fn main() {
        use std::io::Write;
        assert_eq!(option_env!("RUI_DEV_PREVIEW"), Some("1"));
        std::fs::write("preview-icon", std::env::var("RUI_DEV_ICON").unwrap_or_default()).unwrap();
        std::fs::write("embedded", include_bytes!(concat!(env!("OUT_DIR"), "/icon"))).unwrap();
        std::fs::File::options().create(true).append(true).open("starts").unwrap().write_all(b"+").unwrap();
        for i in 0..600 {
            std::fs::write("heartbeat", i.to_string()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }"#,
    )
    .unwrap();
    let log = root.join("dev.log");
    let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-rui"));
    #[cfg(windows)]
    if interrupt {
        use std::os::windows::process::CommandExt;
        use windows_sys::Win32::System::Console::{AllocConsole, GetConsoleProcessList};
        // A service-hosted runner need not have a console. Attach only this
        // test host and its descendants to a new one in that case.
        let mut pid = 0;
        // SAFETY: pid is a writable one-element buffer; allocation takes no arguments.
        if unsafe { GetConsoleProcessList(&mut pid, 1) } == 0 {
            assert_ne!(unsafe { AllocConsole() }, 0);
        }
        command.creation_flags(0x200); // CREATE_NEW_PROCESS_GROUP
    }
    let mut child = command
        .args([
            "rui",
            "dev",
            "--restart",
            "--bin",
            "preview",
            "--manifest-path",
        ])
        .arg(root.join("Cargo.toml"))
        .env("CARGO_TARGET_DIR", root.join("out"))
        .env("CARGO_BUILD_BUILD_DIR", root.join("out"))
        .env("CARGO_NET_OFFLINE", "true")
        .env("RUI_DEV_ICON", "inherited.png")
        .stderr(Stdio::from(fs::File::create(&log).unwrap()))
        .spawn()
        .unwrap();
    let mut until = |condition: &mut dyn FnMut() -> bool| {
        let start = Instant::now();
        while !condition() {
            if child.try_wait().unwrap().is_some() || start.elapsed() > Duration::from_secs(20) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("preview failed: {}", fs::read_to_string(&log).unwrap());
            }
            thread::sleep(Duration::from_millis(40));
        }
    };
    let beat = || {
        fs::read_to_string(root.join("heartbeat"))
            .ok()
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0)
    };
    until(&mut || beat() > 0);
    let dev_icon = || fs::read_to_string(root.join("preview-icon")).unwrap();
    assert_eq!(dev_icon(), "");
    let copies = || {
        root.join("out/debug")
            .read_dir()
            .unwrap()
            .flatten()
            .filter(|file| {
                file.file_name()
                    .to_string_lossy()
                    .starts_with(".rui-preview-")
            })
            .count()
    };
    assert_eq!(copies(), usize::from(cfg!(windows)));
    if interrupt {
        #[cfg(unix)]
        assert!(
            // Minimal Linux images provide POSIX kill via sh, not /bin/kill.
            Command::new("/bin/sh")
                .args(["-c", r#"kill -INT "$1""#, "rui-test"])
                .arg(child.id().to_string())
                .status()
                .unwrap()
                .success()
        );
        #[cfg(windows)]
        {
            use windows_sys::Win32::System::Console::{CTRL_BREAK_EVENT, GenerateConsoleCtrlEvent};
            // CTRL_C_EVENT cannot be scoped to a group. Ctrl+Break uses the
            // same handler but only reaches the private group created above.
            let group = child.id();
            assert_ne!(group, 0);
            // SAFETY: the group is the still-running test child, never a broadcast.
            assert_ne!(
                unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, group) },
                0
            );
        }
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(5) {
                let _ = child.kill();
                let _ = child.wait();
                panic!("dev ignored interrupt");
            }
            thread::sleep(Duration::from_millis(40));
        }
        assert!(child.wait().unwrap().success());
        assert_eq!(copies(), 0);
        let stopped = beat();
        thread::sleep(Duration::from_millis(160));
        assert_eq!(stopped, beat());
        return;
    }
    let starts = || root.join("starts").metadata().unwrap().len();
    let icon = root.join("src/assets/icons/示例 图.SvG");
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle cx="4" cy="4" r="2"/></svg>"#;
    fs::create_dir_all(icon.parent().unwrap()).unwrap();
    fs::write(&icon, svg).unwrap();
    until(&mut || starts() == 2);
    assert_eq!(fs::read_to_string(root.join("embedded")).unwrap(), svg);
    let replacement = root.join("new.tmp");
    fs::write(&replacement, svg.replace("r=\"2\"", "r=\"3\"")).unwrap();
    fs::File::options()
        .write(true)
        .open(&replacement)
        .unwrap()
        .set_modified(icon.metadata().unwrap().modified().unwrap())
        .unwrap();
    fs::rename(replacement, &icon).unwrap();
    until(&mut || starts() == 3);
    assert_eq!(
        fs::read_to_string(root.join("embedded")).unwrap(),
        svg.replace("r=\"2\"", "r=\"3\"")
    );
    let renamed = icon.with_file_name("renamed.svg");
    fs::rename(icon, &renamed).unwrap();
    until(&mut || starts() == 4);
    fs::remove_file(renamed).unwrap();
    until(&mut || starts() == 5);
    #[cfg(target_os = "macos")]
    {
        let manifest = root.join("Rui.toml");
        let configured = "[app]\nname='中文名'\n[bundle]\nicon='图标 1.png'\n";
        fs::write(&manifest, configured).unwrap();
        until(&mut || {
            fs::read_to_string(&log)
                .unwrap()
                .contains("Invalid application icon")
        });
        assert_eq!(starts(), 5);
        let first = root.join("图标 1.png");
        support::png(&first, 32);
        until(&mut || starts() == 6);
        assert_eq!(dev_icon(), first.to_str().unwrap());
        let next = root.join("图标 2.png");
        support::png(&next, 128);
        fs::rename(&next, &first).unwrap();
        until(&mut || starts() == 7);
        fs::write(&manifest, "[package.").unwrap();
        until(&mut || {
            fs::read_to_string(&log)
                .unwrap()
                .contains("Invalid manifest")
        });
        assert_eq!(starts(), 7);
        fs::rename(&first, &next).unwrap();
        fs::write(&manifest, configured.replace("1.png", "2.png")).unwrap();
        until(&mut || starts() == 8);
        assert_eq!(dev_icon(), next.to_str().unwrap());
        fs::remove_file(&manifest).unwrap();
        until(&mut || starts() == 9);
        assert_eq!(dev_icon(), "");
    }
    let before_registration = starts();
    let changed = fs::read_to_string(&script)
        .unwrap()
        .replace("\"one\"", "\"two\"");
    let original_time = script.metadata().unwrap().modified().unwrap();
    let replacement = root.join("registration.tmp");
    fs::write(&replacement, &changed).unwrap();
    fs::File::options()
        .write(true)
        .open(&replacement)
        .unwrap()
        .set_modified(original_time)
        .unwrap();
    fs::rename(&replacement, &script).unwrap();
    until(&mut || {
        fs::read_to_string(&log)
            .unwrap()
            .contains("without a newer timestamp")
    });
    assert_eq!(starts(), before_registration);
    assert_eq!(
        fs::read_to_string(root.join("registration")).unwrap(),
        "one"
    );
    // Even if newer than the old source, a backdated script predating
    // Cargo's last build may still run the old executable.
    fs::File::options()
        .write(true)
        .open(&script)
        .unwrap()
        .set_modified(original_time + Duration::from_secs(60))
        .unwrap();
    until(&mut || {
        fs::read_to_string(&log)
            .unwrap()
            .matches("without a newer timestamp")
            .count()
            == 2
            || starts() != before_registration
    });
    assert_eq!(
        starts(),
        before_registration,
        "stale build script was launched"
    );
    // Same bytes, newer timestamp: Cargo can now recompile the script.
    fs::write(&script, &changed).unwrap();
    until(&mut || starts() == before_registration + 1);
    assert_eq!(
        fs::read_to_string(root.join("registration")).unwrap(),
        "two"
    );
    let before_failure = starts();
    fs::write(&source, "compile_error!(\"stop\");").unwrap();
    until(&mut || fs::read_to_string(&log).unwrap().contains("Build failed"));
    fs::write(&source, "compile_error!(\"still invalid\");").unwrap();
    until(&mut || {
        fs::read_to_string(&log)
            .unwrap()
            .matches("Build failed")
            .count()
            == 2
    });
    assert_eq!(starts(), before_failure);
    assert_eq!(copies(), usize::from(cfg!(windows)));
    let last = beat();
    until(&mut || beat() > last + 1);
    fs::write(
        &source,
        r#"fn main() { std::fs::write("done", "new").unwrap(); }"#,
    )
    .unwrap();
    until(&mut || root.join("done").exists());
    assert!(child.wait().unwrap().success());
    assert_eq!(copies(), 0);
    let stopped = beat();
    thread::sleep(Duration::from_millis(120));
    assert_eq!(stopped, beat());
}
