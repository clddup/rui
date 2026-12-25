//! Local host builds only. Keep Cargo artifact selection identical across hosts.
#[cfg(any(test, windows, target_os = "linux"))]
mod portable;
use crate::project::{Build, Project};
use rui_contract::manifest::AppConfig;
#[cfg(target_os = "macos")]
use rustix::fs::{CWD, RenameFlags, renameat_with};
use serde_json::Value;
#[cfg(target_os = "macos")]
use serde_json::json;
use std::{
    env,
    ffi::OsString,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

struct App<'a> {
    bin: &'a str,
    name: &'a str,
    identifier: &'a str,
    #[cfg(target_os = "macos")]
    icon: Option<Vec<u8>>,
}

pub fn run(options: &[OsString]) -> io::Result<()> {
    let (mut manifest, mut bin, mut out) = (None, None, None);
    let mut overrides = AppConfig::default();
    let mut args = options.iter();
    while let Some(flag) = args.next() {
        let value = args
            .next()
            .filter(|s| !s.to_string_lossy().starts_with("--"))
            .ok_or_else(|| io::Error::other(format!("missing value for {flag:?}")))?;
        let text = || {
            value
                .to_str()
                .map(str::to_owned)
                .ok_or_else(|| io::Error::other("expected UTF-8 option value"))
        };
        match flag.to_str() {
            Some("--manifest-path") if manifest.is_none() => manifest = Some(PathBuf::from(value)),
            Some("--bin") if bin.is_none() => bin = Some(text()?),
            Some("--identifier") if overrides.identifier.is_none() => {
                overrides.identifier = Some(text()?)
            }
            Some("--name") if overrides.name.is_none() => overrides.name = Some(text()?),
            Some("--icon") if overrides.icon.is_none() => overrides.icon = Some(text()?),
            Some("--out-dir") if out.is_none() => out = Some(PathBuf::from(value)),
            _ => {
                return Err(io::Error::other(format!(
                    "unexpected or duplicate option {flag:?}"
                )));
            }
        }
    }
    if !cfg!(target_os = "macos")
        && (overrides.name.is_some() || overrides.identifier.is_some() || overrides.icon.is_some())
    {
        return Err(io::Error::other(
            "bundle overrides are macOS-only; configure Rui.toml",
        ));
    }
    let project = Project::new(
        manifest.unwrap_or_else(|| "Cargo.toml".into()),
        bin,
        overrides,
    )?;
    let bin = project.bin.as_str();
    if !bin.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !bin
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
    {
        return Err(io::Error::other("invalid application binary name"));
    }
    let identifier = project.app.identifier.as_deref().ok_or_else(|| {
        io::Error::other(if cfg!(target_os = "macos") {
            "set app.identifier in Rui.toml or pass --identifier org.example.app"
        } else {
            "set app.identifier in Rui.toml"
        })
    })?;
    #[cfg(target_os = "macos")]
    let icon = project
        .app
        .icon
        .as_deref()
        .map(|path| crate::icon::read(project.root(), path))
        .transpose()?;
    let app = App {
        bin,
        name: project
            .app
            .name
            .as_deref()
            .unwrap_or(if cfg!(target_os = "macos") {
                bin
            } else {
                &project.package
            }),
        identifier,
        #[cfg(target_os = "macos")]
        icon,
    };
    build(&project, &app, out)
}

fn build(project: &Project, app: &App<'_>, out: Option<PathBuf>) -> io::Result<()> {
    let metadata = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .env_remove("RUI_DEV_ICON")
        .env_remove("RUI_DEV_PREVIEW")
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
            packages.iter().find(|p| {
                p["manifest_path"]
                    .as_str()
                    .and_then(|p| Path::new(p).canonicalize().ok())
                    .as_ref()
                    == Some(&project.manifest)
            })
        })
        .ok_or_else(|| io::Error::other("selected package missing from Cargo metadata"))?;
    let id = package["id"]
        .as_str()
        .ok_or_else(|| io::Error::other("missing package ID"))?;
    let version = package["version"]
        .as_str()
        .ok_or_else(|| io::Error::other("missing package version"))?;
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
    #[cfg(target_os = "macos")]
    let dest = out.join(format!("{}.app", app.name));
    #[cfg(not(target_os = "macos"))]
    let dest = out.join(format!("{}.tar.gz", app.bin));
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
    #[cfg(target_os = "macos")]
    publish(&executable, app, version, &dest)?;
    #[cfg(any(windows, target_os = "linux"))]
    portable::publish(
        &executable,
        app.bin,
        app.name,
        app.identifier,
        version,
        &dest,
        std::env::consts::OS,
    )?;
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    return Err(io::Error::other("unsupported bundle platform"));
    Ok(())
}

#[cfg(target_os = "macos")]
fn publish(executable: &Path, app: &App<'_>, version: &str, dest: &Path) -> io::Result<()> {
    let temp = tempfile::tempdir_in(dest.parent().unwrap())?;
    let bundle = temp.path().join(dest.file_name().unwrap());
    let contents = bundle.join("Contents");
    let macos = contents.join("MacOS");
    fs::create_dir_all(&macos)?;
    let binary = macos.join(app.bin);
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
    // Preserve pre-release and build metadata without putting semver
    // qualifiers in Apple's numeric version fields.
    let numeric = version.split(['-', '+']).next().unwrap();
    let mut info = json!({
        "CFBundlePackageType": "APPL", "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleIdentifier": app.identifier, "CFBundleExecutable": app.bin,
        "CFBundleName": app.name, "CFBundleDisplayName": app.name,
        "CFBundleVersion": numeric, "CFBundleShortVersionString": numeric,
        "RuiPackageVersion": version, "RuiCLIVersion": env!("CARGO_PKG_VERSION"),
        "NSHighResolutionCapable": true
    });
    if let Some(png) = &app.icon {
        let resources = contents.join("Resources");
        fs::create_dir(&resources)?;
        write_icns(temp.path(), png, &resources.join("AppIcon.icns"))?;
        info["CFBundleIconFile"] = "AppIcon.icns".into();
    }
    let json_path = temp.path().join("info.json");
    fs::write(&json_path, serde_json::to_vec(&info)?)?;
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

#[cfg(target_os = "macos")]
fn write_icns(temp: &Path, png: &[u8], dest: &Path) -> io::Result<()> {
    let source = temp.join("source.png");
    fs::write(&source, png)?;
    let set = temp.join("AppIcon.iconset");
    fs::create_dir(&set)?;
    for size in [16, 32, 128, 256, 512] {
        for (scale, suffix) in [(1, ""), (2, "@2x")] {
            // Several 2x and 1x slots share the same pixel dimensions.
            let pixels = (size * scale).to_string();
            let resized = temp.join(format!("{pixels}.png"));
            if !resized.try_exists()? {
                check(
                    Command::new("/usr/bin/sips")
                        .args(["-z", &pixels, &pixels])
                        .arg(&source)
                        .arg("--out")
                        .arg(&resized),
                )?;
            }
            fs::copy(
                &resized,
                set.join(format!("icon_{size}x{size}{suffix}.png")),
            )?;
        }
    }
    check(
        Command::new("/usr/bin/iconutil")
            .args(["-c", "icns", "-o"])
            .arg(dest)
            .arg(set),
    )
}

#[cfg(target_os = "macos")]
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
