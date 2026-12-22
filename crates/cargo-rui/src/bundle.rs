//! Local macOS application bundles. No certificate, installer or notarization.
use crate::project::{Build, Project};
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde_json::{Value, json};
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

fn name(value: &str, underscore: bool) -> bool {
    value.starts_with(|c: char| c.is_ascii_alphanumeric())
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || (underscore && c == b'_'))
}

pub fn run(options: &[OsString]) -> io::Result<()> {
    let (mut manifest, mut bin, mut identifier, mut out) = (None, None, None, None);
    let mut args = options.iter();
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .filter(|s| !s.to_string_lossy().starts_with("--"))
            .ok_or_else(|| io::Error::other(format!("missing value for {flag:?}")))?;
        let text = || {
            value
                .to_str()
                .ok_or_else(|| io::Error::other("expected UTF-8 name"))
        };
        match flag.to_str() {
            Some("--manifest-path") if manifest.is_none() => manifest = Some(PathBuf::from(value)),
            Some("--bin") if bin.is_none() => bin = Some(text()?.to_owned()),
            Some("--identifier") if identifier.is_none() => identifier = Some(text()?),
            Some("--out-dir") if out.is_none() => out = Some(PathBuf::from(value)),
            _ => {
                return Err(io::Error::other(format!(
                    "unexpected or duplicate option {flag:?}"
                )));
            }
        }
    }
    let identifier = identifier
        .filter(|s| s.len() <= 255 && s.contains('.') && s.split('.').all(|part| name(part, false)))
        .ok_or_else(|| io::Error::other("expected --identifier org.example.app"))?;
    let project = Project::new(manifest, bin)?;
    if !name(&project.bin, true) {
        return Err(io::Error::other("invalid application binary name"));
    }
    build(&project, identifier, out)
}

fn build(project: &Project, identifier: &str, out: Option<PathBuf>) -> io::Result<()> {
    let metadata = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args([
            "metadata",
            "--no-deps",
            "--format-version=1",
            "--manifest-path",
        ])
        .arg(&project.manifest)
        .output()?;
    if !metadata.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&metadata.stderr).into_owned(),
        ));
    }
    let metadata: Value = serde_json::from_slice(&metadata.stdout)?;
    let package = metadata["packages"]
        .as_array()
        .and_then(|packages| {
            packages
                .iter()
                .find(|p| p["manifest_path"].as_str().map(Path::new) == Some(&project.manifest))
        })
        .ok_or_else(|| io::Error::other("selected package missing from Cargo metadata"))?;
    let id = package["id"]
        .as_str()
        .ok_or_else(|| io::Error::other("missing package ID"))?;
    let version = package["version"]
        .as_str()
        .ok_or_else(|| io::Error::other("missing package version"))?
        .split(['-', '+'])
        .next()
        .unwrap();
    let out = match out {
        Some(dir) => dir,
        None => Path::new(
            metadata["target_directory"]
                .as_str()
                .ok_or_else(|| io::Error::other("missing target directory"))?,
        )
        .join("bundle"),
    };
    fs::create_dir_all(&out)?;
    let out = out.canonicalize()?;
    let dest = out.join(format!("{}.app", project.bin));
    match dest.symlink_metadata() {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("refusing to overwrite {}", dest.display()),
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
    let executable = project
        .build(Build::Release(id))?
        .ok_or_else(|| io::Error::other("release build failed"))?;
    publish(&executable, &project.bin, identifier, version, &dest)
}

fn publish(
    executable: &Path,
    bin: &str,
    identifier: &str,
    version: &str,
    dest: &Path,
) -> io::Result<()> {
    let temp = tempfile::tempdir_in(dest.parent().unwrap())?;
    let bundle = temp.path().join(dest.file_name().unwrap());
    let contents = bundle.join("Contents");
    let macos = contents.join("MacOS");
    fs::create_dir_all(&macos)?;
    let binary = macos.join(bin);
    fs::copy(executable, &binary)?;
    // A workspace may set build.target, including a different Apple platform.
    // Ad-hoc signing alone does not prove that this Mac can run the binary.
    let arch = if cfg!(target_arch = "aarch64") {
        "arm64"
    } else {
        "x86_64"
    };
    let platform = Command::new("/usr/bin/vtool")
        .args(["-arch", arch, "-show-build"])
        .arg(&binary)
        .output()?;
    if !platform.status.success()
        || !String::from_utf8_lossy(&platform.stdout)
            .lines()
            .any(|line| matches!(line.trim(), "platform MACOS" | "cmd LC_VERSION_MIN_MACOSX"))
    {
        return Err(io::Error::other(format!(
            "expected a macOS {arch} executable"
        )));
    }
    let json_path = temp.path().join("info.json");
    fs::write(
        &json_path,
        serde_json::to_vec(&json!({
            "CFBundlePackageType": "APPL", "CFBundleInfoDictionaryVersion": "6.0",
            "CFBundleIdentifier": identifier, "CFBundleExecutable": bin,
            "CFBundleName": bin, "CFBundleVersion": version,
            "CFBundleShortVersionString": version, "NSHighResolutionCapable": true
        }))?,
    )?;
    check(
        Command::new("/usr/bin/plutil")
            .args(["-convert", "xml1", "-o"])
            .arg(contents.join("Info.plist"))
            .arg(json_path),
    )?;
    check(
        Command::new("/usr/bin/codesign")
            .args(["--force", "--sign", "-", "--timestamp=none"])
            .arg(&bundle),
    )?;
    check(
        Command::new("/usr/bin/codesign")
            .args(["--verify", "--strict"])
            .arg(&bundle),
    )?;
    let bytes = binary.metadata()?.len();
    // Do not replace even an empty directory created while Cargo was running.
    renameat_with(CWD, bundle, CWD, dest, RenameFlags::NOREPLACE)?;
    println!(
        "{} (executable: {bytes} bytes, ad-hoc signed, local use only)",
        dest.display()
    );
    Ok(())
}

fn check(cmd: &mut Command) -> io::Result<()> {
    let result = cmd.output()?;
    if !result.status.success() {
        return Err(io::Error::other(format!(
            "{cmd:?}: {}",
            String::from_utf8_lossy(&result.stderr)
        )));
    }
    Ok(())
}
