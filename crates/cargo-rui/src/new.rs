//! Generate an independent Cargo root, without editing an enclosing workspace.
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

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
    let root = match source {
        Some(path) => PathBuf::from(path).canonicalize()?,
        None => env::current_dir()?
            .ancestors()
            .find(|p| {
                p.join("crates/rui/Cargo.toml").is_file()
                    && p.join("examples/starter/Cargo.toml").is_file()
            })
            .ok_or_else(|| {
                invalid("run from the Rui source workspace or supply --rui-path <Rui source>")
            })?
            .to_owned(),
    };
    let parent = dest.parent().unwrap_or(Path::new(""));
    let parent = env::current_dir()?.join(parent).canonicalize()?;
    let dest = parent.join(name);
    check_workspaces(&parent, &dest)?;
    for entry in fs::read_dir(root.join("crates"))? {
        let dir = entry?.path();
        if dir.join("Cargo.toml").is_file()
            && read_manifest(&dir)?["package"]["name"].as_str() == Some(name)
        {
            return Err(invalid("application name conflicts with a Rui package"));
        }
    }
    let starter = root.join("examples/starter");
    let mut manifest = read_manifest(&starter)?;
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
    // Dependency profiles are ignored by Cargo. Copy just the distribution
    // settings, not the framework workspace's development preferences.
    let workspace: toml::Table = fs::read_to_string(root.join("Cargo.toml"))?
        .parse()
        .map_err(io::Error::other)?;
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
        let path = root.join("crates").join(package);
        let dependency = read_manifest(&path)?;
        if dependency["package"]
            .get("name")
            .and_then(toml::Value::as_str)
            != Some(package)
        {
            return Err(invalid("Rui source package mismatch"));
        }
        if dependency["package"]
            .get("version")
            .and_then(toml::Value::as_str)
            != Some(env!("CARGO_PKG_VERSION"))
        {
            return Err(invalid(&format!(
                "Rui version mismatch: expected {package} {} to match cargo-rui",
                env!("CARGO_PKG_VERSION")
            )));
        }
        let path_field = manifest
            .get_mut(section)
            .and_then(|deps| deps.get_mut(package))
            .and_then(|entry| entry.get_mut("path"))
            .ok_or_else(|| invalid("unexpected starter dependencies"))?;
        *path_field = toml::Value::try_from(path).map_err(io::Error::other)?;
    }
    // Load every input before creating the destination. Never reuse or delete
    // an existing directory (including an empty directory or symlink).
    let files = [
        ("Cargo.toml", manifest.to_string().into_bytes()),
        (rui_contract::manifest::CONFIG_FILE, config.into_bytes()),
        ("Cargo.lock", fs::read(root.join("Cargo.lock"))?),
        (
            "rust-toolchain.toml",
            fs::read(root.join("rust-toolchain.toml"))?,
        ),
        ("build.rs", fs::read(starter.join("build.rs"))?),
        ("src/main.rs", fs::read(starter.join("src/main.rs"))?),
        ("src/App.rui", fs::read(starter.join("src/App.rui"))?),
        (".gitignore", b"/target/\n".to_vec()),
    ];
    fs::create_dir(&dest)
        .map_err(|e| io::Error::new(e.kind(), format!("cannot create {}: {e}", dest.display())))?;
    fs::create_dir(dest.join("src"))?;
    for (file, bytes) in files {
        fs::File::create_new(dest.join(file))?.write_all(&bytes)?;
    }
    println!("Created {name}. Enter the project directory, edit src/App.rui, then run:");
    println!("cargo +1.100.0 run");
    println!("For a size-optimized executable: cargo +1.100.0 build --release");
    Ok(())
}

// A new [workspace] root cannot also be a member of its parent. Be
// conservative: do not try to infer exceptions from Cargo's exclude rules.
fn check_workspaces(parent: &Path, dest: &Path) -> io::Result<()> {
    let options = glob::MatchOptions {
        require_literal_separator: true,
        ..glob::MatchOptions::new()
    };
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
        for member in members
            .as_array()
            .ok_or_else(|| invalid("invalid workspace members"))?
        {
            let pattern = member
                .as_str()
                .ok_or_else(|| invalid("invalid workspace member"))?;
            let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
            if glob::Pattern::new(pattern)
                .map_err(io::Error::other)?
                .matches_path_with(relative, options)
            {
                return Err(invalid(&format!(
                    "destination matches workspace.members in {}; choose a directory outside member patterns",
                    path.display()
                )));
            }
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
