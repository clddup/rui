//! Drive one disposable application with the relocated SDK, without a desktop session.
use super::{Workspace, regular_files, run};
use anyhow::{Context, Result, ensure};
use rustix::process::{
    Pid, Signal, kill_process, kill_process_group, test_kill_process, test_kill_process_group,
};
use std::{
    fs,
    os::unix::process::CommandExt,
    path::Path,
    process::{Child, Command},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const APP: &str = "use crate::Card;\nfn App() -> View {\n    return (\n<div>中文<Card value={1}/></div>\n    );\n}\n";
const CARD: &str = r#"pub struct Props { pub value: u32 }
fn Card() -> View {
    let label = format!("Revision {}", props.value);
    return (
        <button label={label}/>
    );
}
"#;

static CANCELLED: AtomicBool = AtomicBool::new(false);

pub(super) fn check_interrupt() -> Result<()> {
    ensure!(
        !CANCELLED.load(Ordering::Relaxed),
        "SDK verification interrupted"
    );
    Ok(())
}

pub(super) fn verify(
    source: &Workspace<'_>,
    sdk: &Path,
    client: &Path,
    mut manifest: toml::Table,
) -> Result<()> {
    let fixtures = source.root.join("xtask/fixtures");
    let src = client.join("src");
    let app = src.join("App.rui");
    fs::write(src.join("Card.rui"), CARD)?;
    fs::write(&app, APP.replace("{1}", "{false}"))?;
    run(Command::new("node")
        .arg(fixtures.join("sdk-check.cjs"))
        .arg(sdk)
        .arg(client))?;
    let cli = || {
        let mut cmd = Command::new(sdk.join("bin/cargo-rui"));
        cmd.current_dir(client)
            .env("CARGO_TARGET_DIR", source.target)
            .env("CARGO_PROFILE_DEV_DEBUG", "0")
            .env("CARGO_TERM_COLOR", "never");
        cmd
    };
    let failed = cli().args(["check", "--quiet"]).output()?;
    let errors = String::from_utf8_lossy(&failed.stderr);
    ensure!(
        failed.status.code() == Some(101)
            && errors.contains("error[E0308]")
            && errors.contains("App.rui:4:21 ")
            && errors.contains("expected `u32`, found `bool`"),
        "unexpected Card diagnostic: {errors}"
    );
    fs::write(&app, APP)?;
    run(cli().args(["check", "--quiet"]))?;
    println!("[PASS] 中文路径：未保存编辑、跨文件属性补全与定义、类型错误定位及修复");

    // Only the disposable preview drivers need access to the GPUI test platform.
    let gpui: toml::Table = "version = '=0.3.0'\nfeatures = ['test-support']".parse()?;
    manifest["dependencies"]
        .as_table_mut()
        .unwrap()
        .insert("gpui".into(), gpui.into());
    fs::write(client.join("Cargo.toml"), manifest.to_string())?;
    let main = src.join("main.rs");
    let live = src.join("Live.rui");
    fs::copy(fixtures.join("preview.rs"), &main)?;
    fs::copy(fixtures.join("Live.rui"), &live)?;
    let dev = |mode: &str| {
        let mut cmd = cli();
        cmd.args(["dev", mode, "--manifest-path", "Cargo.toml"]);
        cmd
    };
    // The private preview group will not receive the terminal's interrupt.
    ctrlc::set_handler(|| CANCELLED.store(true, Ordering::Relaxed))?;
    let mut watcher = Watcher::start(dev("--live").env("RUI_TEST_TEMPLATE", &live))?;
    watcher.finish(Duration::from_secs(300))?;
    ensure!(fs::read_to_string(live)?.contains("刷新后的标题"));
    println!("[PASS] 同一项目 live 文本和样式重绘、保留计数");
    fs::copy(fixtures.join("restart.rs"), main)?;
    restart(client, dev("--restart"))
}

// Separate process group for failure cleanup. The normal interrupt must reach
// only the watcher, so the test can prove that it reaps its own preview.
struct Watcher {
    child: Child,
    group: Option<Pid>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // The leader may already have exited, leaving an orphaned preview.
        if let Some(group) = self.group {
            let _ = kill_process_group(group, Signal::KILL);
            let _ = self.child.wait();
        }
    }
}

impl Watcher {
    fn start(cmd: &mut Command) -> Result<Self> {
        check_interrupt()?;
        let child = cmd.process_group(0).spawn()?;
        Ok(Self {
            group: Some(Pid::from_child(&child)),
            child,
        })
    }

    fn finish(&mut self, timeout: Duration) -> Result<()> {
        let start = Instant::now();
        loop {
            check_interrupt()?;
            if let Some(status) = self.child.try_wait()? {
                ensure!(status.success(), "dev exited: {status}");
                ensure!(
                    test_kill_process_group(self.group.unwrap()) == Err(rustix::io::Errno::SRCH),
                    "dev left a running descendant"
                );
                self.group = None;
                return Ok(());
            }
            ensure!(start.elapsed() < timeout, "dev failed to exit");
            thread::sleep(Duration::from_millis(50));
        }
    }
}

#[test]
fn failed_watcher_reaps_preview_even_after_group_leader_exits() -> Result<()> {
    let mut watcher =
        Watcher::start(Command::new("/bin/sh").args(["-c", "/bin/sleep 10 & exit 1"]))?;
    let group = watcher.group.unwrap();
    ensure!(watcher.finish(Duration::from_secs(3)).is_err());
    ensure!(watcher.child.try_wait()?.is_some());
    test_kill_process_group(group)?;
    drop(watcher);
    let start = Instant::now();
    while test_kill_process_group(group) != Err(rustix::io::Errno::SRCH) {
        ensure!(start.elapsed() < Duration::from_secs(3), "left an orphan");
        thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

fn restart(client: &Path, mut cmd: Command) -> Result<()> {
    let beats = client.join("beats");
    let log = client.join("restart.log");
    let mut watcher = Watcher::start(
        cmd.stdout(fs::File::create(&beats)?)
            .stderr(fs::File::create(&log)?),
    )?;
    let mut until = |condition: &dyn Fn(&str, &str) -> bool| -> Result<String> {
        let start = Instant::now();
        loop {
            check_interrupt()?;
            let output = fs::read_to_string(&beats)?;
            let errors = fs::read_to_string(&log)?;
            ensure!(
                watcher.child.try_wait()?.is_none() && start.elapsed() < Duration::from_secs(90),
                "restart failed: {errors}\n{:?}",
                output.lines().last()
            );
            if condition(&output, &errors) {
                return Ok(output);
            }
            thread::sleep(Duration::from_millis(50));
        }
    };
    let first = until(&|s, _| s.starts_with("1 ") && s.ends_with('\n'))?;
    let (pid, out) = first.lines().next().unwrap()[2..]
        .split_once(' ')
        .context("preview heartbeat")?;
    let old = Pid::from_raw(pid.parse()?).context("missing first PID")?;
    let generated = Path::new(out).join("rui");
    let before = regular_files(&generated)?;
    let app = Path::new("App.rs");
    ensure!(before.contains_key(app) && before.contains_key(Path::new("App.rs.map")));

    // A syntax error in the second component must block publishing even the
    // valid changes in the first one. Compare within this build's own OUT_DIR.
    let card = client.join("src/Card.rui");
    fs::write(&card, CARD.replace("/>", ">"))?;
    fs::write(client.join("src/App.rui"), APP.replace("{1}", "{2}"))?;
    let failed =
        until(&|_, log| log.contains("Card.rui:") && log.contains("Build failed; waiting"))?;
    let still_running = until(&|s, _| s.len() > failed.len() && s.ends_with('\n'))?;
    ensure!(
        still_running
            .lines()
            .all(|line| Some(line) == first.lines().next())
    );
    test_kill_process(old)?;
    ensure!(
        regular_files(&generated)? == before,
        "failed template batch replaced generated files"
    );
    fs::write(card, CARD)?;
    let next = until(&|s, _| {
        s.ends_with('\n')
            && s.lines().last().is_some_and(|line| line.starts_with("2 "))
            && test_kill_process(old) == Err(rustix::io::Errno::SRCH)
    })?;
    let pid = next
        .lines()
        .last()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .context("replacement PID")?;
    let new = Pid::from_raw(pid.parse()?).context("missing second PID")?;
    ensure!(old != new && fs::read(generated.join(app))? != before[app]);
    test_kill_process(new)?;
    kill_process(Pid::from_child(&watcher.child), Signal::INT)?;
    watcher.finish(Duration::from_secs(10))?;
    ensure!(
        test_kill_process(new) == Err(rustix::io::Errno::SRCH),
        "preview survived SIGINT"
    );
    println!(
        "[PASS] 模板失败保留生成物与旧预览，修复后切换渲染版本，Ctrl+C 回收两个 PID：{old} → {new}"
    );
    Ok(())
}
