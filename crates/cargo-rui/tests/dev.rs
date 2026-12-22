use std::{
    fs,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[test]
fn dev_keeps_the_running_preview_until_the_next_successful_build() {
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
    let source = root.join("src/main.rs");
    fs::write(
        &source,
        r#"fn main() {
        for i in 0..600 {
            std::fs::write("heartbeat", i.to_string()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }"#,
    )
    .unwrap();
    let log = root.join("dev.log");
    let mut child = Command::new(env!("CARGO_BIN_EXE_cargo-rui"))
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
        .env("CARGO_NET_OFFLINE", "true")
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
    fs::write(&source, "compile_error!(\"stop\");").unwrap();
    until(&mut || fs::read_to_string(&log).unwrap().contains("Build failed"));
    let last = beat();
    until(&mut || beat() > last + 1);
    fs::write(
        &source,
        r#"fn main() { std::fs::write("done", "new").unwrap(); }"#,
    )
    .unwrap();
    until(&mut || root.join("done").exists());
    assert!(child.wait().unwrap().success());
    let stopped = beat();
    thread::sleep(Duration::from_millis(120));
    assert_eq!(stopped, beat());
}
