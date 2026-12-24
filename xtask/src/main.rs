//! Repository maintenance only. No runtime or build dependency on Rui.
use anyhow::{Context, Result, bail, ensure};
use std::{env, path::Path, process::Command};

mod release;
mod standalone;

const USAGE: &str = "Usage: cargo xtask standalone [--fresh] | cargo xtask release [--fresh] | cargo xtask sdk (macOS arm64)";

fn cargo() -> Command {
    Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
}

fn main() -> Result<()> {
    // A cached xtask can be invoked from a different checkout. Never bake in
    // the manifest directory or infer the workspace from the executable path.
    let output = cargo()
        .args(["metadata", "--locked", "--no-deps", "--format-version", "1"])
        .output()?;
    ensure!(
        output.status.success(),
        "cargo metadata: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let repo = Workspace {
        root: Path::new(
            metadata["workspace_root"]
                .as_str()
                .context("missing workspace root")?,
        ),
        target: Path::new(
            metadata["target_directory"]
                .as_str()
                .context("missing target directory")?,
        ),
        isolated: false,
    };
    let args: Vec<_> = env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["standalone"] => standalone::verify(&repo, false),
        ["standalone", "--fresh"] => standalone::verify(&repo, true),
        ["release"] => release::package(&repo, release::Output::Source),
        ["release", "--fresh"] => release::package(&repo, release::Output::Fresh),
        #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
        ["sdk"] => release::package(&repo, release::Output::Sdk),
        #[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
        ["sdk"] => bail!("the local SDK requires macOS on Apple Silicon"),
        ["--help" | "-h"] => {
            println!("{USAGE}");
            Ok(())
        }
        _ => bail!(USAGE),
    }
}

struct Workspace<'a> {
    root: &'a Path,
    target: &'a Path,
    isolated: bool,
}

impl Workspace<'_> {
    fn build_command(&self, mut cmd: Command) -> Command {
        cmd.env("CARGO_TARGET_DIR", self.target);
        if self.isolated {
            // Cargo can put intermediate artifacts outside target-dir.
            cmd.env("CARGO_BUILD_BUILD_DIR", self.target);
        }
        cmd
    }

    fn cargo(&self, args: &[&str]) -> Command {
        let mut cmd = self.build_command(cargo());
        cmd.current_dir(self.root).args(args);
        cmd
    }

    fn run(&self, args: &[&str]) -> Result<()> {
        println!("+ cargo {}", args.join(" "));
        run(&mut self.cargo(args))
    }
}

fn run(cmd: &mut Command) -> Result<()> {
    let status = cmd.status().with_context(|| format!("starting {cmd:?}"))?;
    ensure!(status.success(), "{cmd:?}: {status}");
    Ok(())
}
