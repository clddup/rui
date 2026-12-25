//! Generate an independent Cargo root, without editing an enclosing workspace.
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub(crate) const GIT_URL: &str = "https://github.com/clddup/rui";

fn is_source(dir: &Path) -> bool {
    dir.join("crates/rui/Cargo.toml").is_file() && dir.join("examples/starter/Cargo.toml").is_file()
}

fn discover_source(cwd: &Path, exe: &Path, build_dir: &Path) -> io::Result<PathBuf> {
    // A relocated SDK must use its own sources, even if the original build
    // tree still exists or the caller is inside a different Rui checkout.
    if let Some(bin) = exe.parent().filter(|p| p.ends_with("bin"))
        && let Some(sdk) = bin.parent()
    {
        let bundled = sdk.join("rui");
        if is_source(&bundled) {
            return bundled.canonicalize();
        }
    }
    // Preserve checkout-local development. For cargo install --path, the
    // CLI crate was compiled from <checkout>/crates/cargo-rui.
    cwd.ancestors()
        .find(|dir| is_source(dir))
        .or_else(|| build_dir.parent()?.parent().filter(|dir| is_source(dir)))
        .ok_or_else(|| invalid("Rui source not found; reinstall cargo-rui from the Rui checkout or supply --rui-path <Rui source>"))?
        .canonicalize()
}

pub fn run(args: &[OsString]) -> io::Result<()> {
    let (dest, source) = match args {
        [dest] => (dest, None),
        [dest, option, path] if option == "--rui-path" => (dest, Some(path)),
        _ => {
            return Err(invalid(
                "usage: cargo rui new <directory> [--rui-path <Rui source>]",
            ));
        }
    };
    let dest = Path::new(dest);
    let name = dest
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| invalid("expected an application directory name"))?;
    if !name.starts_with(|c: char| c.is_ascii_alphabetic())
        || !name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        || matches!(name, "deps" | "examples" | "build" | "incremental")
    {
        return Err(invalid(
            "use an application name like my-app: start with an ASCII letter, then letters, digits, '-' or '_'; avoid reserved names",
        ));
    }
    let cwd = env::current_dir()?;
    let root = match source {
        Some(path) => Some(PathBuf::from(path).canonicalize()?),
        None if cfg!(feature = "local-source") => Some(discover_source(
            &cwd,
            &env::current_exe()?,
            Path::new(env!("CARGO_MANIFEST_DIR")),
        )?),
        None => None,
    };
    let parent = dest.parent().unwrap_or(Path::new(""));
    let parent = cwd.join(parent).canonicalize()?;
    let dest = parent.join(name);
    check_workspaces(&parent, &dest)?;
    // Published binaries must work without a checkout or Cargo's Git cache.
    let (workspace, mut manifest): (toml::Table, toml::Table) = match &root {
        Some(dir) => (
            fs::read_to_string(dir.join("Cargo.toml"))?
                .parse()
                .map_err(io::Error::other)?,
            read_manifest(&dir.join("examples/starter"))?,
        ),
        None => (
            include_str!("../../../Cargo.toml")
                .parse()
                .map_err(io::Error::other)?,
            include_str!("../../../examples/starter/Cargo.toml")
                .parse()
                .map_err(io::Error::other)?,
        ),
    };
    let version = env!("CARGO_PKG_VERSION");
    let shared = workspace
        .get("workspace")
        .ok_or_else(|| invalid("missing Rui workspace"))?;
    let packages = shared
        .get("dependencies")
        .and_then(toml::Value::as_table)
        .ok_or_else(|| invalid("missing workspace.dependencies"))?;
    if name == "cargo-rui"
        || packages
            .get(name)
            .and_then(|d| d.get("path"))
            .and_then(toml::Value::as_str)
            .is_some_and(|p| p.starts_with("crates/"))
    {
        return Err(invalid("application name conflicts with a Rui package"));
    }
    manifest["package"]["name"] = name.into();
    let identifier = format!(
        "org.example.{}",
        name.to_ascii_lowercase().replace('_', "-")
    );
    rui_contract::manifest::validate_identifier(&identifier)?;
    let config = format!(
        "[app]\nidentifier = \"{identifier}\"\n\n[bundle]\n# icon = \"resources/app-icon.png\"\n"
    );
    manifest.insert("workspace".into(), toml::Table::new().into());
    let embedded = root.is_none() && cfg!(feature = "embedded-source");
    if embedded {
        manifest["workspace"].as_table_mut().unwrap().insert(
            "exclude".into(),
            toml::Value::Array(vec!["vendor/rui".into()]),
        );
    }
    // Dependency profiles are ignored by Cargo. Copy just the distribution
    // settings, not the framework workspace's development preferences.
    if let Some(release) = workspace.get("profile").and_then(|p| p.get("release")) {
        let mut profile = toml::Table::new();
        profile.insert("release".into(), release.clone());
        manifest.insert("profile".into(), profile.into());
    }
    for (section, package) in [
        ("dependencies", "rui"),
        ("dependencies", "rui-kit"),
        ("build-dependencies", "rui-build"),
    ] {
        let entry = manifest
            .get_mut(section)
            .and_then(|deps| deps.get_mut(package))
            .and_then(toml::Value::as_table_mut)
            .ok_or_else(|| invalid("unexpected starter dependencies"))?;
        let relative = format!("crates/{package}");
        if entry.remove("workspace").and_then(|v| v.as_bool()) != Some(true)
            || packages
                .get(package)
                .and_then(|d| d.get("path"))
                .and_then(toml::Value::as_str)
                != Some(relative.as_str())
        {
            return Err(invalid("unexpected Rui workspace dependency path"));
        }
        // Pin local SDKs too: moving the checkout must not silently select
        // another release, and the editor never inspects an external path.
        entry.insert("version".into(), format!("={version}").into());
        if let Some(dir) = &root {
            let path = dir.join(relative);
            let dependency = read_manifest(&path)?;
            let meta = &dependency["package"];
            let declared = meta.get("version");
            let actual = if declared
                .and_then(|v| v.get("workspace"))
                .and_then(toml::Value::as_bool)
                == Some(true)
            {
                shared.get("package").and_then(|p| p.get("version"))
            } else {
                declared
            };
            if meta["name"].as_str() != Some(package)
                || actual.and_then(toml::Value::as_str) != Some(version)
            {
                return Err(invalid(&format!(
                    "Rui version mismatch: expected {package} {version} to match cargo-rui"
                )));
            }
            entry.insert(
                "path".into(),
                toml::Value::try_from(path).map_err(io::Error::other)?,
            );
        } else if embedded {
            entry.insert("path".into(), format!("vendor/rui/{relative}").into());
        } else {
            entry.insert("git".into(), GIT_URL.into());
            entry.insert("tag".into(), format!("v{version}").into());
        }
    }
    // Load every input before creating the destination. The checkout's lock
    // contains path packages, not the commits of Git dependencies.
    let mut files = vec![
        ("Cargo.toml", manifest.to_string().into_bytes()),
        (rui_contract::manifest::CONFIG_FILE, config.into_bytes()),
        (".gitignore", b"/target/\n".to_vec()),
    ];
    if let Some(dir) = &root {
        files.push(("Cargo.lock", fs::read(dir.join("Cargo.lock"))?));
    }
    for (name, path, embedded) in [
        (
            "rust-toolchain.toml",
            "rust-toolchain.toml",
            include_bytes!("../../../rust-toolchain.toml").as_slice(),
        ),
        (
            "build.rs",
            "examples/starter/build.rs",
            include_bytes!("../../../examples/starter/build.rs").as_slice(),
        ),
        (
            "src/main.rs",
            "examples/starter/src/main.rs",
            include_bytes!("../../../examples/starter/src/main.rs").as_slice(),
        ),
        (
            "src/App.rui",
            "examples/starter/src/App.rui",
            include_bytes!("../../../examples/starter/src/App.rui").as_slice(),
        ),
    ] {
        let bytes = match &root {
            Some(dir) => fs::read(dir.join(path))?,
            None => embedded.to_vec(),
        };
        files.push((name, bytes));
    }
    fs::create_dir(&dest)
        .map_err(|e| io::Error::new(e.kind(), format!("cannot create {}: {e}", dest.display())))?;
    fs::create_dir(dest.join("src"))?;
    #[cfg(feature = "embedded-source")]
    if embedded {
        write_embedded(&dest, workspace)?;
    }
    for (file, bytes) in files {
        fs::File::create_new(dest.join(file))?.write_all(&bytes)?;
    }
    println!("Created {name}. Enter the project directory, edit src/App.rui, then run:");
    println!("cargo run");
    println!("For a size-optimized executable: cargo build --release");
    Ok(())
}

#[cfg(feature = "embedded-source")]
fn write_embedded(dest: &Path, mut workspace: toml::Table) -> io::Result<()> {
    const SOURCES: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/embedded.rs"));
    let vendor = dest.join("vendor/rui");
    fs::create_dir(dest.join("vendor"))?;
    fs::create_dir(&vendor)?;
    workspace["workspace"]["members"] = toml::Value::Array(vec!["crates/*".into()]);
    let deps = workspace["workspace"]["dependencies"]
        .as_table_mut()
        .unwrap();
    deps.retain(|_, dep| {
        dep.get("path")
            .and_then(toml::Value::as_str)
            .is_none_or(|path| path.starts_with("crates/"))
    });
    fs::File::create_new(vendor.join("Cargo.toml"))?.write_all(workspace.to_string().as_bytes())?;
    for (relative, bytes) in SOURCES {
        let path = vendor.join(relative);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::File::create_new(path)?.write_all(bytes)?;
    }
    fs::File::create_new(dest.join("Cargo.lock"))?.write_all(include_bytes!("../../../Cargo.lock"))
}

// A new [workspace] root cannot also be a member of its parent. Be
// conservative: do not try to infer exceptions from Cargo's exclude rules.
fn check_workspaces(parent: &Path, dest: &Path) -> io::Result<()> {
    for dir in parent.ancestors() {
        let path = dir.join("Cargo.toml");
        if !path.try_exists()? {
            continue;
        }
        let manifest: toml::Table = fs::read_to_string(&path)?
            .parse()
            .map_err(io::Error::other)?;
        let Some(members) = manifest.get("workspace").and_then(|w| w.get("members")) else {
            continue;
        };
        let relative = dest.strip_prefix(dir).map_err(io::Error::other)?;
        if crate::project::matches_workspace_patterns(members, relative)? {
            return Err(invalid(&format!(
                "destination matches workspace.members in {}; choose a directory outside member patterns",
                path.display()
            )));
        }
    }
    Ok(())
}

fn read_manifest(dir: &Path) -> io::Result<toml::Table> {
    let path = dir.join("Cargo.toml");
    let text = fs::read_to_string(&path)
        .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    let table: toml::Table = text.parse().map_err(io::Error::other)?;
    if !table
        .get("package")
        .is_some_and(|p| p.get("name").is_some())
    {
        return Err(invalid("invalid source package manifest"));
    }
    Ok(table)
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, reason)
}

#[test]
fn discovery_prefers_relocated_sdk_then_checkout_then_install_source() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let outside = temp.path();
    let exe = outside.join("SDK/bin/cargo-rui");
    let source = outside.join("source");
    let build_dir = source.join("crates/cargo-rui");
    let checkout = outside.join("checkout");
    let sdk = outside.join("SDK/rui");
    let mark = |root: &Path| -> io::Result<()> {
        for dir in ["crates/rui", "examples/starter"] {
            fs::create_dir_all(root.join(dir))?;
            fs::write(root.join(dir).join("Cargo.toml"), "")?;
        }
        Ok(())
    };
    let err = discover_source(outside, &exe, &build_dir).unwrap_err();
    assert!(err.to_string().contains("--rui-path"));
    mark(&source)?;
    assert_eq!(
        discover_source(outside, &exe, &build_dir)?,
        source.canonicalize()?
    );
    mark(&checkout)?;
    let cwd = checkout.join("examples/starter");
    assert_eq!(
        discover_source(&cwd, &exe, &build_dir)?,
        checkout.canonicalize()?
    );
    mark(&sdk)?;
    assert_eq!(
        discover_source(&cwd, &exe, &build_dir)?,
        sdk.canonicalize()?
    );
    Ok(())
}
