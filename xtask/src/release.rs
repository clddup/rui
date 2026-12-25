//! Validate a clean snapshot, then publish exactly its bytes to a local archive.
use crate::{Workspace, standalone};
use anyhow::{Context, Result, ensure};
use flate2::{Compression, write::GzEncoder};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::{Builder, NamedTempFile};
use walkdir::WalkDir;

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod sdk;

type Sources = BTreeMap<PathBuf, Vec<u8>>;

pub enum Output {
    Source,
    Fresh,
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    Sdk,
}

// A shared Cargo cache can reuse a binary whose env!("CARGO_MANIFEST_DIR")
// refers to another checkout, even after that temporary checkout is gone.
struct Candidate {
    root: PathBuf,
    target: PathBuf,
}

impl Candidate {
    fn new(dir: &tempfile::TempDir) -> Result<Self> {
        let dir = dir.path().canonicalize()?;
        Ok(Self {
            root: dir.join("rui"),
            target: dir.join("target"),
        })
    }

    fn workspace(&self) -> Workspace<'_> {
        Workspace {
            root: &self.root,
            target: &self.target,
            isolated: true,
        }
    }
}

pub fn package(repo: &Workspace<'_>, output: Output) -> Result<()> {
    let files = sources(repo.root)?;
    let tmp = Builder::new().prefix("rui release ").tempdir()?;
    let snapshot = Candidate::new(&tmp)?;
    let extracted = snapshot.workspace();
    let root = extracted.root;
    let bytes = Archive::source().encode(&files)?;
    Archive::source().extract(&bytes, &files, root)?;
    println!("[PASS] 源码包实际解压内容与工作树逐项一致");
    check_links(root, &files)?;
    let manifest: toml::Table = fs::read_to_string(root.join("Cargo.toml"))?.parse()?;
    let version = manifest["workspace"]["package"]["version"]
        .as_str()
        .context("missing rui version")?;
    ensure!(
        version.split('.').count() == 3 && version.split('.').all(|n| n.parse::<u32>().is_ok()),
        "expected numeric release version"
    );
    check_versions(&files, version)?;
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    if matches!(output, Output::Sdk) {
        sdk::preflight(repo, version)?;
    }
    verify(&extracted)?;
    println!("[PASS] 解压源码：工作区与独立消费者锁定基线");
    if !matches!(output, Output::Source) {
        println!("+ 解压源码：在新的独立项目中重新解析依赖");
        standalone::verify(&extracted, true)?;
        println!("[PASS] 解压源码：独立消费者无预置锁文件验收");
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    if matches!(output, Output::Sdk) {
        // Exercise the optimized renderer and integration tests, not just unit
        // tests. GPUI's debug-only instrumentation is absent in this profile.
        extracted.run(&[
            "test",
            "--release",
            "--locked",
            "-p",
            "rui",
            "-p",
            "rui-kit",
            "-p",
            "rui-consumer-tests",
            "-p",
            "rui-notes",
            "-p",
            "rui-tint",
            "-p",
            "rui-workbench",
            "-p",
            "rui-monitor",
        ])?;
        println!("[PASS] 解压源码：Release 运行时、组件库、消费者及客户端交互");
        return sdk::package(repo, &extracted, version, &files, &bytes);
    }
    let output = repo.target.join(format!("rui-{version}-source.tar.gz"));
    let mut candidate = NamedTempFile::new_in(repo.target)?;
    candidate.write_all(&bytes)?;
    candidate.as_file().sync_all()?;
    ensure!(
        sources(repo.root)? == files && sources(root)? == files,
        "source files changed during verification; rerun cargo xtask release"
    );
    publish(candidate, &output, &bytes)?;
    println!(
        "[PASS] {} ({} files) SHA256 {}",
        output.display(),
        files.len(),
        checksum(&bytes)?
    );
    Ok(())
}

fn checksum(bytes: &[u8]) -> Result<String> {
    use std::fmt::Write as _;
    let mut digest = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(digest, "{byte:02x}")?;
    }
    Ok(digest)
}

// Rechecking an identical release is idempotent. A version must never
// silently start referring to different bytes, even with concurrent builds.
fn publish(candidate: NamedTempFile, output: &Path, expected: &[u8]) -> Result<()> {
    if let Err(err) = candidate.persist_noclobber(output) {
        if err.error.kind() != std::io::ErrorKind::AlreadyExists {
            return Err(err.error.into());
        }
        let meta = output.symlink_metadata()?;
        ensure!(
            meta.is_file() && meta.len() == expected.len() as u64 && fs::read(output)? == expected,
            "refusing to replace {}; use a new release version",
            output.display()
        );
    }
    Ok(())
}

// Never join a path supplied by tar to the filesystem: select the trusted path
// from our snapshot, and write only after checking its exact content.
struct Archive<'a> {
    prefix: &'a str,
    executables: &'a [&'a str],
}

impl Archive<'_> {
    fn source() -> Self {
        Self {
            prefix: "rui",
            executables: &[],
        }
    }

    fn mode(&self, rel: &Path) -> u32 {
        if self.executables.iter().any(|p| rel == Path::new(p)) {
            0o755
        } else {
            0o644
        }
    }

    fn encode(&self, files: &Sources) -> Result<Vec<u8>> {
        let mut tar = tar::Builder::new(GzEncoder::new(Vec::new(), Compression::default()));
        for (rel, bytes) in files {
            let mut header = tar::Header::new_ustar();
            header.set_mode(self.mode(rel));
            header.set_size(bytes.len() as u64);
            header.set_uid(0);
            header.set_gid(0);
            header.set_mtime(0);
            header.set_entry_type(tar::EntryType::Regular);
            tar.append_data(
                &mut header,
                Path::new(self.prefix).join(rel),
                bytes.as_slice(),
            )?;
        }
        Ok(tar.into_inner()?.finish()?)
    }

    fn extract(&self, bytes: &[u8], expected: &Sources, root: &Path) -> Result<()> {
        fs::create_dir(root)?;
        let mut pending: BTreeMap<_, _> = expected
            .iter()
            .map(|(rel, data)| (Path::new(self.prefix).join(rel), (rel, data)))
            .collect();
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
        for entry in tar.entries()? {
            let mut entry = entry?;
            ensure!(
                entry.header().entry_type().is_file(),
                "unexpected non-file archive entry"
            );
            let name = entry.path()?.into_owned();
            let (rel, original) = pending
                .remove(&name)
                .with_context(|| format!("extra or duplicate entry {name:?}"))?;
            ensure!(
                entry.size() == original.len() as u64,
                "wrong size for {name:?}"
            );
            let mut content = Vec::new();
            entry.read_to_end(&mut content)?;
            ensure!(&content == original, "changed bytes for {name:?}");
            let dest = root.join(rel);
            fs::create_dir_all(dest.parent().unwrap())?;
            let mode = self.mode(rel);
            ensure!(
                entry.header().mode()? == mode,
                "incorrect mode for {name:?}"
            );
            let mut file = fs::File::create_new(dest)?;
            file.write_all(&content)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                file.set_permissions(fs::Permissions::from_mode(mode))?;
            }
        }
        ensure!(pending.is_empty(), "archive missing {:?}", pending.keys());
        Ok(())
    }
}

fn sources(root: &Path) -> Result<Sources> {
    let mut files = Sources::new();
    let mut add = |rel: &Path| -> Result<()> {
        let path = root.join(rel);
        ensure!(
            path.symlink_metadata()
                .with_context(|| format!("checking {}", path.display()))?
                .is_file(),
            "expected regular file: {}",
            path.display()
        );
        files.insert(
            rel.to_owned(),
            fs::read(&path).with_context(|| format!("reading {}", path.display()))?,
        );
        Ok(())
    };
    ensure!(
        root.join(".cargo").symlink_metadata()?.is_dir(),
        "expected regular .cargo directory"
    );
    for parent in [
        ".github",
        ".github/scripts",
        "editors",
        "editors/vscode",
        "editors/vscode/syntaxes",
    ] {
        ensure!(
            root.join(parent).symlink_metadata()?.is_dir(),
            "invalid directory {parent}"
        );
    }
    for name in [
        "Cargo.toml",
        "Cargo.lock",
        "rust-toolchain.toml",
        ".tool-versions",
        "crates/rui-kit/LICENSE-Lucide",
        "tests/core/src/assets/bands.png",
        "tests/core/src/assets/square.svg",
        "examples/starter/Rui.toml",
        "examples/notes/Rui.toml",
        "examples/tint/Rui.toml",
        "examples/workbench/Rui.toml",
        "examples/monitor/Rui.toml",
        "examples/workbench/resources/app-icon.png",
        "examples/workbench/resources/tray.png",
        "editors/vscode/README.md",
        "editors/vscode/package.json",
        "editors/vscode/package-lock.json",
        ".github/scripts/kit_audit.py",
        ".github/scripts/test_kit_audit.py",
        ".github/scripts/consumer.py",
        ".github/scripts/release.py",
        ".github/scripts/embedded.py",
        "xtask/fixtures/sdk-check.cjs",
        "xtask/fixtures/SDK.md",
        "editors/vscode/extension.js",
        "editors/vscode/language-configuration.json",
        "editors/vscode/syntaxes/rui.tmLanguage.json",
        "README.md",
        "RELEASE.md",
        ".cargo/config.toml",
    ] {
        add(Path::new(name))?;
    }
    for dir in ["crates", "examples", "tests", "docs", "xtask"] {
        // Only top-level Markdown is framework documentation. A local
        // application's design notes must not leak into the source SDK.
        let tree = WalkDir::new(root.join(dir));
        let tree = if dir == "docs" {
            tree.max_depth(1)
        } else {
            tree
        };
        let entries = tree
            .follow_root_links(false)
            .into_iter()
            .filter_entry(|entry| {
                let name = entry.file_name().to_string_lossy();
                !name.starts_with('.') && name != "target"
            });
        for entry in entries {
            let entry = entry?;
            ensure!(
                !entry.path_is_symlink(),
                "unexpected symlink: {}",
                entry.path().display()
            );
            if entry.file_type().is_dir() {
                continue;
            }
            let rel = entry.path().strip_prefix(root)?;
            let ext = rel.extension().and_then(|s| s.to_str());
            let keep = if dir == "docs" {
                ext == Some("md")
            } else {
                entry.file_name() == "Cargo.toml" || matches!(ext, Some("rs" | "rui"))
            };
            if keep {
                add(rel)?;
            }
        }
    }
    Ok(files)
}

// Check the actual payload, not applications, examples or the host xtask.
fn check_versions(files: &Sources, version: &str) -> Result<()> {
    for (path, bytes) in files {
        if path.starts_with("crates")
            && path.ends_with("Cargo.toml")
            && path.components().count() == 3
        {
            let manifest: toml::Table = std::str::from_utf8(bytes)?.parse()?;
            ensure!(
                manifest
                    .get("package")
                    .and_then(|p| p.get("version"))
                    .and_then(|v| v.get("workspace"))
                    .and_then(toml::Value::as_bool)
                    == Some(true),
                "{}: expected Rui version {version}",
                path.display()
            );
        }
    }
    Ok(())
}

fn check_links(root: &Path, files: &Sources) -> Result<()> {
    for (rel, text) in files {
        if rel.extension().is_none_or(|ext| ext != "md") {
            continue;
        }
        for rest in std::str::from_utf8(text)?.split("](").skip(1) {
            let (link, _) = rest.split_once(')').context("unterminated Markdown link")?;
            if link.contains("://") {
                continue;
            }
            let file = link.split('#').next().unwrap();
            let target = root.join(rel.parent().unwrap()).join(file);
            ensure!(
                target.canonicalize().is_ok_and(|p| p.starts_with(root)),
                "{}: bad local link {link}",
                rel.display()
            );
        }
    }
    Ok(())
}

fn verify(repo: &Workspace<'_>) -> Result<()> {
    repo.run(&["fmt", "--all", "--", "--check"])?;
    for package in ["rui-build", "widget-contract", "cargo-rui", "xtask"] {
        let output = repo
            .cargo(&[
                "tree",
                "--locked",
                "-p",
                package,
                "-e",
                "normal,build",
                "--prefix",
                "none",
                "--color",
                "never",
            ])
            .output()?;
        ensure!(
            output.status.success(),
            "cargo tree {package}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let tree = String::from_utf8(output.stdout)?;
        ensure!(
            !tree
                .lines()
                .any(|line| line.split(['-', '_', ' ']).next() == Some("gpui")),
            "{package} unexpectedly depends on GPUI"
        );
        println!("[PASS] {package} 不依赖 GPUI");
    }
    repo.run(&["test", "--workspace", "--locked"])?;
    repo.run(&[
        "test",
        "--locked",
        "-p",
        "rui-consumer-tests",
        "--features",
        "binding-probe",
        "--test",
        "bindings",
    ])?;
    repo.run(&[
        "clippy",
        "--workspace",
        "--all-targets",
        "--locked",
        "--features",
        "rui-consumer-tests/binding-probe,rui-consumer-tests/profile-updates",
        "--",
        "-D",
        "warnings",
    ])?;
    repo.run(&[
        "run",
        "--locked",
        "-p",
        "cargo-rui",
        "--",
        "check",
        "--workspace",
        "--locked",
        "--all-targets",
    ])?;
    repo.run(&[
        "build",
        "--release",
        "--locked",
        "-p",
        "rui-tint",
        "-p",
        "cargo-rui",
        "-p",
        "rui-notes",
        "-p",
        "rui-workbench",
        "-p",
        "rui-monitor",
        "-p",
        "rui-starter",
    ])?;
    standalone::verify(repo, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn candidate_cannot_reuse_or_replace_the_checkout_build() -> Result<()> {
        let checkout = tempfile::tempdir()?;
        let shared = checkout.path().join("target");
        let fixture = |root: &Path| -> Result<()> {
            fs::create_dir_all(root.join("src"))?;
            fs::write(root.join("build.rs"), "fn main() {}")?;
            fs::write(
                root.join("Cargo.toml"),
                "[workspace]\n[package]\nname='cache-probe'\nversion='0.1.0'\nedition='2024'\n",
            )?;
            fs::write(
                root.join("src/main.rs"),
                r#"use std::{env, path::Path};
                fn main() {
                    let built = Path::new(env!("CARGO_MANIFEST_DIR")).canonicalize().unwrap();
                    assert_eq!(built, env::current_dir().unwrap().canonicalize().unwrap());
                    let dir = env::var_os("PROBE_TARGET").unwrap();
                    let target = Path::new(&dir).canonicalize().unwrap();
                    let out = Path::new(env!("OUT_DIR")).canonicalize().unwrap();
                    assert!(out.starts_with(&target));
                    assert!(env::current_exe().unwrap().canonicalize().unwrap().starts_with(target));
                }"#,
            )?;
            Ok(())
        };
        let run = |root: &Path, snapshot: Option<&Workspace<'_>>| -> Result<()> {
            let mut cmd = crate::cargo();
            cmd.env("CARGO_TARGET_DIR", &shared)
                .env("CARGO_BUILD_BUILD_DIR", &shared);
            if let Some(snapshot) = snapshot {
                cmd = snapshot.build_command(cmd);
            }
            cmd.env(
                "PROBE_TARGET",
                snapshot.map_or(shared.as_path(), |s| s.target),
            );
            crate::run(cmd.current_dir(root).args(["run", "--offline", "--quiet"]))
        };
        fixture(checkout.path())?;
        {
            let tmp = Builder::new().prefix("rui release ").tempdir()?;
            let candidate = Candidate::new(&tmp)?;
            let workspace = candidate.workspace();
            fixture(workspace.root)?;
            run(checkout.path(), None)?;
            run(workspace.root, Some(&workspace))?;
        }
        // No writes here: a fresh timestamp could hide stale cached paths.
        run(checkout.path(), None)
    }

    #[test]
    fn distributed_sources_include_templates_and_release_instructions() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let files = sources(root)?;
        let tmp = tempfile::tempdir()?;
        let dest = tmp.path().canonicalize()?.join("source");
        let archive = Archive::source();
        archive.extract(&archive.encode(&files)?, &files, &dest)?;
        check_links(&dest, &files)?;
        fs::create_dir_all(dest.join("docs/draft"))?;
        fs::write(dest.join("docs/draft/hidden.md"), "private draft")?;
        assert_eq!(sources(&dest)?, files);
        let manifest: toml::Table = fs::read_to_string(dest.join("Cargo.toml"))?.parse()?;
        let version = manifest["workspace"]["package"]["version"]
            .as_str()
            .unwrap();
        check_versions(&files, version)?;
        for file in [
            "RELEASE.md",
            "rust-toolchain.toml",
            "examples/starter/Cargo.toml",
            "examples/starter/src/App.rui",
            "examples/starter/src/main.rs",
            "examples/starter/build.rs",
            "examples/monitor/Rui.toml",
            "examples/monitor/src/Monitor.rui",
            "examples/monitor/src/ProcessGrid.rui",
            ".github/scripts/kit_audit.py",
            ".github/scripts/test_kit_audit.py",
            ".github/scripts/consumer.py",
            ".github/scripts/release.py",
            ".github/scripts/embedded.py",
            "crates/rui/src/primitives.rs",
            "crates/rui/src/primitives/modal/focus.rs",
        ] {
            ensure!(dest.join(file).is_file(), "missing {file}");
        }
        // Walk the checkout independently of the archive's allowlist. Include
        // private fragments as well as all top-level template entry points.
        let mut templates = Vec::new();
        for entry in WalkDir::new(root.join("crates/rui-kit/src")) {
            let entry = entry?;
            if entry.path().extension().is_some_and(|e| e == "rui") {
                templates.push(entry.path().strip_prefix(root)?.to_owned());
            }
        }
        ensure!(templates.len() >= 36, "missing Kit templates in checkout");
        templates.extend(
            [
                "tests/consumer/src/VirtualParts.rui",
                "tests/widget-lib/src/ChoiceList.rui",
                "tests/consumer/src/TagFilter.rui",
                "tests/consumer/src/TagRow.rui",
            ]
            .map(PathBuf::from),
        );
        for file in templates {
            let source = fs::read_to_string(dest.join(&file))?;
            ensure!(
                !["gpui::", "gpui_base::", "rui::native", "rui::__private"]
                    .iter()
                    .any(|token| source.contains(token)),
                "native API leaked into {}",
                file.display()
            );
        }
        Ok(())
    }

    #[test]
    fn only_framework_packages_must_match_the_release_version() -> Result<()> {
        let mut files = Sources::from([
            (
                "crates/rui/Cargo.toml".into(),
                b"[package]\nversion.workspace=true".to_vec(),
            ),
            (
                "examples/starter/Cargo.toml".into(),
                b"[package]\nversion='0.1.0'".to_vec(),
            ),
        ]);
        check_versions(&files, "0.4.0")?;
        files.insert(
            "crates/cargo-rui/Cargo.toml".into(),
            b"[package]\nversion='0.3.2'".to_vec(),
        );
        assert!(
            check_versions(&files, "0.4.0")
                .unwrap_err()
                .to_string()
                .contains("cargo-rui")
        );
        Ok(())
    }

    #[test]
    fn publishing_is_idempotent_and_refuses_version_collisions() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let dest = tmp.path().join("release.tar.gz");
        let save = |bytes: &[u8]| -> Result<()> {
            let mut file = NamedTempFile::new_in(tmp.path())?;
            file.write_all(bytes)?;
            publish(file, &dest, bytes)
        };
        save(b"first")?;
        save(b"first")?;
        assert!(save(b"other").is_err());
        assert_eq!(fs::read(&dest)?, b"first");
        #[cfg(unix)]
        {
            let original = tmp.path().join("original");
            fs::rename(&dest, &original)?;
            std::os::unix::fs::symlink(&original, &dest)?;
            assert!(save(b"first").is_err());
            assert!(dest.is_symlink());
        }
        Ok(())
    }

    #[test]
    fn archive_is_reproducible_and_contains_only_snapshot_bytes() -> Result<()> {
        let files = Sources::from([
            (".cargo/config.toml".into(), b"[alias]".to_vec()),
            ("src/Text.rui".into(), "你好".as_bytes().to_vec()),
        ]);
        let bytes = Archive::source().encode(&files)?;
        assert_eq!(bytes, Archive::source().encode(&files)?);
        let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(bytes.as_slice()));
        let mut unpacked = Sources::new();
        for entry in tar.entries()? {
            let mut entry = entry?;
            assert!(entry.header().entry_type().is_file());
            assert_eq!(entry.header().mtime()?, 0);
            let mut content = Vec::new();
            entry.read_to_end(&mut content)?;
            unpacked.insert(entry.path()?.strip_prefix("rui")?.to_owned(), content);
        }
        assert_eq!(files, unpacked);
        Ok(())
    }

    #[test]
    fn extraction_rejects_drift_missing_and_extra_files() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let files = Sources::from([("src/A.rui".into(), b"a".to_vec())]);
        let bytes = Archive::source().encode(&files)?;
        Archive::source().extract(&bytes, &files, &tmp.path().join("ok"))?;
        assert!(
            Archive::source()
                .extract(&bytes, &Sources::new(), &tmp.path().join("extra"))
                .is_err()
        );
        assert!(
            Archive::source()
                .extract(
                    &Archive::source().encode(&Sources::new())?,
                    &files,
                    &tmp.path().join("missing")
                )
                .is_err()
        );
        let other = Sources::from([("src/A.rui".into(), b"b".to_vec())]);
        assert!(
            Archive::source()
                .extract(&bytes, &other, &tmp.path().join("changed"))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn links_must_resolve_inside_snapshot() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().canonicalize()?;
        fs::create_dir(root.join("docs"))?;
        let check = |text: &str| {
            check_links(
                &root,
                &Sources::from([("README.md".into(), text.as_bytes().to_vec())]),
            )
        };
        check("[docs](docs/#test)")?;
        assert!(check("[missing](missing)").is_err());
        assert!(check("[outside](../)").is_err());
        Ok(())
    }
}
