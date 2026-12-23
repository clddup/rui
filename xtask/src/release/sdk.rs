//! Local Apple Silicon distribution, built exclusively from the validated snapshot.
use super::checksum;
use super::{Archive, Sources, sources};
use crate::{Workspace, run, standalone};
use anyhow::{Context, Result, ensure};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use std::{
    env, fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::Builder;
use walkdir::WalkDir;

mod development;

const PROGRAMS: &[&str] = &[
    "bin/cargo-rui",
    "bin/rui-notes",
    "Applications/rui-starter.app/Contents/MacOS/rui-starter",
    "Applications/rui-workbench.app/Contents/MacOS/rui-workbench",
];

fn destination(repo: &Workspace<'_>, version: &str) -> Result<PathBuf> {
    let dist = repo.root.join("dist");
    match fs::create_dir(&dist) {
        Ok(()) => (),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => ensure!(
            dist.symlink_metadata()?.is_dir(),
            "dist must be a regular directory"
        ),
        Err(e) => return Err(e.into()),
    }
    let dist = dist.canonicalize()?;
    let cache = repo.target.canonicalize()?;
    ensure!(
        !dist.starts_with(&cache) && !cache.starts_with(&dist),
        "dist and Cargo's target directory must be separate"
    );
    let output = dist.join(format!("rui-{version}-macos-arm64"));
    match output.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(output),
        Err(e) => Err(e.into()),
        Ok(_) => anyhow::bail!("refusing to replace {}", output.display()),
    }
}

pub(super) fn preflight(repo: &Workspace<'_>, version: &str) -> Result<()> {
    destination(repo, version)?;
    run(Command::new("node").args([
        "-e",
        "if (+process.versions.node.split('.')[0] < 22) throw Error('Node.js 22+ required')",
    ]))?;
    run(Command::new("npm").arg("--version"))
}

pub(super) fn package(
    repo: &Workspace<'_>,
    source: &Workspace<'_>,
    version: &str,
    snapshot: &Sources,
    source_bytes: &[u8],
) -> Result<()> {
    let temp = Builder::new().prefix("Rui SDK validation ").tempdir()?;
    let work = temp.path().canonicalize()?;
    let stage = work.join("assembly");
    fs::create_dir(&stage)?;
    assemble(source, snapshot, &stage)?;
    // Do not walk build output or an npm-modified copy to collect the source tree.
    let mut files = regular_files(&stage)?;
    for (path, data) in snapshot {
        ensure!(
            files
                .insert(Path::new("rui").join(path), data.clone())
                .is_none(),
            "unexpected SDK source collision"
        );
    }
    let name = format!("rui-{version}");
    let layout = Archive {
        prefix: &name,
        executables: PROGRAMS,
    };
    let bytes = layout.encode(&files)?;
    let relocated = work.join(&name);
    layout.extract(&bytes, &files, &relocated)?;
    let clients = work.join("独立 应用");
    fs::create_dir(&clients)?;
    verify(source, &relocated, &clients.join("sdk-client"))?;

    let dest = destination(repo, version)?;
    let pending = Builder::new()
        .prefix(".rui-")
        .tempdir_in(dest.parent().unwrap())?;
    let mut sums = String::new();
    for (suffix, data) in [("source", source_bytes), ("macos-arm64", bytes.as_slice())] {
        let file = format!("{name}-{suffix}.tar.gz");
        fs::write(pending.path().join(&file), data)?;
        sums.push_str(&format!("{}  {file}\n", checksum(data)?));
    }
    fs::write(pending.path().join("SHA256SUMS"), &sums)?;
    layout.extract(&bytes, &files, &pending.path().join(&name))?;
    ensure!(
        sources(repo.root)? == *snapshot && sources(source.root)? == *snapshot,
        "sources changed during SDK verification"
    );
    development::check_interrupt()?;
    commit(pending.path(), &dest)?;
    println!("[PASS] {}\n{sums}", dest.display());
    Ok(())
}

fn commit(pending: &Path, dest: &Path) -> Result<()> {
    renameat_with(CWD, pending, CWD, dest, RenameFlags::NOREPLACE)
        .with_context(|| format!("publishing {} without replacement", dest.display()))?;
    Ok(())
}

fn regular_files(stage: &Path) -> Result<Sources> {
    let mut files = Sources::new();
    for entry in WalkDir::new(stage).follow_root_links(false) {
        let entry = entry?;
        if entry.file_type().is_dir() {
            continue;
        }
        ensure!(
            entry.file_type().is_file(),
            "unexpected SDK entry {}",
            entry.path().display()
        );
        files.insert(
            entry.path().strip_prefix(stage)?.to_owned(),
            fs::read(entry.path())?,
        );
    }
    Ok(files)
}

fn assemble(source: &Workspace<'_>, snapshot: &Sources, stage: &Path) -> Result<()> {
    let bin = stage.join("bin");
    fs::create_dir(&bin)?;
    for (dir, name) in [
        ("crates/cargo-rui", "cargo-rui"),
        ("examples/notes", "rui-notes"),
    ] {
        fs::copy(
            standalone::build_binary(source, dir, name, true)?,
            bin.join(name),
        )?;
    }
    for name in ["starter", "workbench"] {
        run(Command::new(bin.join("cargo-rui"))
            .current_dir(source.root)
            .env("CARGO_TARGET_DIR", source.target)
            .args([
                "bundle",
                "--manifest-path",
                &format!("examples/{name}/Cargo.toml"),
                "--out-dir",
            ])
            .arg(stage.join("Applications")))?;
    }
    run(source
        .cargo(&[
            "run",
            "--locked",
            "-p",
            "rui-workbench",
            "--example",
            "capture",
            "--",
        ])
        .arg(stage.join("Previews")))?;
    fs::copy(
        source.root.join("xtask/fixtures/SDK.md"),
        stage.join("README.md"),
    )?;
    let editor = stage.join("vscode");
    for (path, data) in snapshot {
        if let Ok(rel) = path.strip_prefix("editors/vscode") {
            let dest = editor.join(rel);
            fs::create_dir_all(dest.parent().unwrap())?;
            fs::write(dest, data)?;
        }
    }
    let mut npm = Command::new("npm");
    npm.current_dir(editor).args([
        "ci",
        "--omit=dev",
        "--no-bin-links",
        "--ignore-scripts",
        "--no-audit",
        "--no-fund",
    ]);
    if env::var("CARGO_NET_OFFLINE").is_ok_and(|v| v == "true" || v == "1") {
        npm.arg("--offline");
    }
    run(&mut npm)
}

fn verify(source: &Workspace<'_>, sdk: &Path, client: &Path) -> Result<()> {
    for rel in PROGRAMS {
        let file = sdk.join(rel);
        run(Command::new("/usr/bin/lipo")
            .arg(&file)
            .args(["-verify_arch", "arm64"]))?;
        let build = Command::new("/usr/bin/vtool")
            .args(["-arch", "arm64", "-show-build"])
            .arg(&file)
            .output()?;
        ensure!(
            build.status.success()
                && String::from_utf8_lossy(&build.stdout)
                    .lines()
                    .any(|l| l.split_whitespace().eq(["platform", "MACOS"])),
            "not a macOS executable: {rel}"
        );
        let signed = file
            .ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .unwrap_or(&file);
        run(Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict", "--verbose"])
            .arg(signed))?;
    }
    let workbench = sdk.join("Applications/rui-workbench.app/Contents");
    let icon = Command::new("/usr/bin/plutil")
        .args(["-extract", "CFBundleIconFile", "raw", "-o", "-"])
        .arg(workbench.join("Info.plist"))
        .output()?;
    ensure!(
        icon.status.success()
            && String::from_utf8(icon.stdout)?.trim() == "AppIcon.icns"
            && fs::read(workbench.join("Resources/AppIcon.icns"))?.starts_with(b"icns"),
        "missing or invalid Workbench application icon"
    );
    for image in [
        "form",
        "help",
        "navigation",
        "teams",
        "calendar",
        "schedule",
        "tree-1x",
        "tree-2x",
        "files",
        "file-actions",
        "file-preview",
        "records",
        "dialog",
        "dialog-2x",
        "records-2x",
    ] {
        let png = fs::read(sdk.join(format!("Previews/{image}.png")))?;
        let scale = if image.ends_with("-2x") { 2u32 } else { 1 };
        ensure!(
            png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
                && png.len() >= 24
                && png[16..20] == (980 * scale).to_be_bytes()
                && png[20..24] == (676 * scale).to_be_bytes(),
            "invalid preview: {image}"
        );
    }
    let cli = sdk.join("bin/cargo-rui");
    run(Command::new(&cli)
        .arg("new")
        .arg(client)
        .arg("--rui-path")
        .arg(sdk.join("rui")))?;
    let config: toml::Table = fs::read_to_string(client.join("Rui.toml"))?.parse()?;
    ensure!(
        config["app"]["identifier"].as_str() == Some("org.example.sdk-client"),
        "invalid generated Rui.toml"
    );
    let manifest: toml::Table = fs::read_to_string(client.join("Cargo.toml"))?.parse()?;
    for (section, name) in [
        ("dependencies", "rui"),
        ("dependencies", "rui-kit"),
        ("build-dependencies", "rui-build"),
    ] {
        ensure!(
            manifest[section][name]["path"].as_str().map(Path::new)
                == Some(sdk.join("rui/crates").join(name).as_path()),
            "{name} not from relocated SDK"
        );
    }
    run(Command::new(&cli)
        .current_dir(client)
        .env("CARGO_TARGET_DIR", source.target)
        .env("CARGO_PROFILE_DEV_DEBUG", "0")
        .args(["check", "--quiet"]))?;
    run(source
        .cargo(&["build", "--locked"])
        .current_dir(client)
        .env("CARGO_PROFILE_DEV_DEBUG", "0"))?;
    development::verify(source, sdk, client, manifest)?;
    println!("[PASS] SDK 搬迁：验签、预览、扩展协议、独立创建、检查与链接");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distribution_never_uses_a_symlink_or_cargo_cache() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let cache = root.join("target");
        fs::create_dir(&cache)?;
        let repo = Workspace {
            root,
            target: &cache,
        };
        std::os::unix::fs::symlink(&cache, root.join("dist"))?;
        assert!(destination(&repo, "1.0.0").is_err());
        fs::remove_file(root.join("dist"))?;
        let nested = Workspace { root, target: root };
        assert!(destination(&nested, "1.0.0").is_err());
        let output = destination(&repo, "1.0.0")?;
        std::os::unix::fs::symlink(root.join("missing"), &output)?;
        assert!(destination(&repo, "1.0.0").is_err());
        assert!(output.is_symlink());
        Ok(())
    }

    #[test]
    fn only_sdk_programs_receive_execute_permissions() -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir()?;
        let layout = Archive {
            prefix: "sdk",
            executables: PROGRAMS,
        };
        let files = Sources::from([
            ("bin/cargo-rui".into(), vec![1]),
            ("vscode/extension.js".into(), vec![2]),
        ]);
        let bytes = layout.encode(&files)?;
        let out = tmp.path().join("unpacked");
        layout.extract(&bytes, &files, &out)?;
        for (file, mode) in [("bin/cargo-rui", 0o755), ("vscode/extension.js", 0o644)] {
            assert_eq!(
                fs::metadata(out.join(file))?.permissions().mode() & 0o777,
                mode
            );
        }
        let wrong = Archive {
            prefix: "sdk",
            executables: &[],
        };
        assert!(
            wrong
                .extract(&bytes, &files, &tmp.path().join("refuse"))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn rejects_links_and_concurrent_destination() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let pending = tmp.path().join("pending");
        let dest = tmp.path().join("published");
        fs::create_dir(&pending)?;
        fs::write(pending.join("data"), "local")?;
        fs::create_dir(&dest)?;
        assert!(commit(&pending, &dest).is_err());
        assert!(dest.read_dir()?.next().is_none());
        std::os::unix::fs::symlink(&dest, pending.join("alias"))?;
        assert!(regular_files(&pending).is_err());
        Ok(())
    }
}
