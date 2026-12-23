use super::{AppIdentity, LoginStatus, registration, unsupported};
use rustix::fs::{Mode, OFlags, open};
use std::{
    env, fs,
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::{Path, PathBuf},
};

pub(super) fn access(app: AppIdentity, enabled: Option<bool>) -> io::Result<LoginStatus> {
    // A sandbox needs the Background portal. Never fall back to writing a
    // desktop file in its private config directory or a mounted host directory.
    if ashpd::is_sandboxed()
        || ["FLATPAK_ID", "SNAP", "SNAP_NAME", "APPIMAGE", "container"]
            .iter()
            .any(|key| env::var_os(key).is_some())
        || env::var_os("GTK_USE_PORTAL").is_some_and(|v| v == "1")
        || Path::new("/.dockerenv").try_exists()?
        || Path::new("/run/.containerenv").try_exists()?
    {
        return Err(unsupported(
            "XDG login registration requires a native, non-sandboxed installation",
        ));
    }
    let home = env::home_dir()
        .filter(|home| home.is_absolute() && home.parent().is_some())
        .ok_or_else(|| unsupported("missing user home directory"))?;
    let exe = env::current_exe()?.canonicalize()?;
    let running = fs::metadata("/proc/self/exe")?;
    let installed = exe.metadata()?;
    if (running.dev(), running.ino()) != (installed.dev(), installed.ino()) {
        return Err(unsupported(
            "installed executable no longer matches this process",
        ));
    }
    let prefix = [
        PathBuf::from("/usr"),
        PathBuf::from("/usr/local"),
        home.join(".local"),
    ]
    .into_iter()
    .find(|root| exe.parent() == Some(&root.join("bin")))
    .ok_or_else(|| unsupported("expected a native installation in a standard bin directory"))?;
    let file = format!("{}.desktop", app.identifier);
    let launcher = prefix.join("share/applications").join(&file);
    let command = command(&exe)?;
    let missing = || unsupported("expected a matching installed .desktop application");
    let data = read_entry(&launcher)?.ok_or_else(missing)?;
    if launcher.canonicalize()? != launcher || !matches_launcher(&data, app.name, &command) {
        return Err(missing());
    }

    // A user file with the same basename would mask a system autostart entry.
    let dirs = env::var_os("XDG_CONFIG_DIRS")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/etc/xdg".into());
    for dir in env::split_paths(&dirs).filter(|dir| dir.is_absolute()) {
        if dir.join("autostart").join(&file).try_exists()? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "system autostart entry already exists",
            ));
        }
    }
    let config = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home.join(".config"));
    if !config.starts_with(&home)
        || config
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Err(unsupported(
            "expected XDG_CONFIG_HOME inside the user home directory",
        ));
    }
    update(&config, app, &command, enabled)
}

// Desktop Exec has two escape layers, plus field codes. Quote the whole
// executable and reject characters needing additional interpretation.
fn command(exe: &Path) -> io::Result<String> {
    let path = exe
        .to_str()
        .filter(|s| {
            exe.is_absolute()
                && !s.contains(['%', '=', '`', '$', '"', '\\'])
                && !s.chars().any(char::is_control)
        })
        .ok_or_else(|| unsupported("unsupported desktop executable path"))?;
    Ok(format!("\"{path}\""))
}

fn matches_launcher(data: &str, name: &str, command: &str) -> bool {
    let mut lines = data
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'));
    if lines.next() != Some("[Desktop Entry]") {
        return false;
    }
    let (mut kind, mut title, mut exec) = (None, None, None);
    let mut main = true;
    for line in lines {
        if line == "[Desktop Entry]" {
            return false;
        }
        if line.starts_with('[') {
            main = false;
        }
        if !main {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        let field = match key.trim() {
            "Type" => &mut kind,
            "Name" => &mut title,
            "Exec" => &mut exec,
            "Hidden" if value.trim() != "false" => return false,
            _ => continue,
        };
        if field.replace(value.trim()).is_some() {
            return false;
        }
    }
    let bare = command.trim_matches('"');
    kind == Some("Application")
        && title == Some(name)
        && (exec == Some(command)
            || (exec == Some(bare)
                && bare
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"/._-".contains(&c))))
}

fn read_entry(path: &Path) -> io::Result<Option<String>> {
    let flags = OFlags::RDONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = match open(path, flags, Mode::empty()) {
        Ok(fd) => fs::File::from(fd),
        Err(rustix::io::Errno::NOENT) => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 || metadata.len() > 64 * 1024 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "expected a regular desktop entry",
        ));
    }
    let mut data = String::new();
    file.take(64 * 1024 + 1).read_to_string(&mut data)?;
    Ok(Some(data))
}

fn update(
    config: &Path,
    app: AppIdentity,
    command: &str,
    enabled: Option<bool>,
) -> io::Result<LoginStatus> {
    let dir = config.join("autostart");
    for path in [config, &dir] {
        if !path.try_exists()? {
            if enabled != Some(true) {
                return Ok(LoginStatus::Disabled);
            }
            let parent = path
                .parent()
                .ok_or_else(|| unsupported("missing XDG parent"))?;
            if parent.canonicalize()? != parent {
                return Err(unsupported("refusing a redirected XDG parent"));
            }
            fs::DirBuilder::new().mode(0o700).create(path)?;
        }
        if path.canonicalize()? != path || path.metadata()?.mode() & 0o022 != 0 {
            return Err(unsupported("refusing a redirected or shared XDG directory"));
        }
    }
    let target = dir.join(format!("{}.desktop", app.identifier));
    let existing = read_entry(&target)?;
    // A release may rename the app. Allow only a single valid old Name;
    // reconstruct and compare every other byte using the current install.
    const HEADER: &str = "[Desktop Entry]\nType=Application\nName=";
    let name = existing
        .as_deref()
        .and_then(|data| data.strip_prefix(HEADER)?.split_once('\n'))
        .map(|(name, _)| name)
        .filter(|name| {
            name.trim() == *name
                && !name.starts_with('.')
                && name.len() <= 251
                && !name.contains('/')
                && rui_contract::valid_asset_key(name)
        })
        .unwrap_or(app.name);
    let entry = format!(
        "{HEADER}{name}\nExec={command}\nX-Rui-Login={}\n",
        app.identifier
    );
    let before = registration(existing.as_deref(), &entry)?;
    match (enabled, before) {
        (Some(true), LoginStatus::Disabled) => {
            let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
            temp.write_all(entry.as_bytes())?;
            temp.persist_noclobber(target).map_err(|err| err.error)?;
            Ok(LoginStatus::Enabled)
        }
        (Some(false), LoginStatus::Enabled) => {
            fs::remove_file(target)?;
            Ok(LoginStatus::Disabled)
        }
        _ => Ok(before),
    }
}

#[cfg(test)]
mod tests {
    use super::super::APP;
    use super::*;

    const COMMAND: &str = "\"/usr/bin/inbox\"";
    const FILE: &str = "autostart/org.example.inbox.desktop";

    #[test]
    fn renamed_app_can_remove_only_its_unchanged_old_registration() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().canonicalize().unwrap().join("config");
        let old = AppIdentity {
            name: "Old Inbox",
            ..APP
        };
        update(&config, old, COMMAND, Some(true)).unwrap();
        let change = |enabled| update(&config, APP, COMMAND, enabled);
        let target = config.join(FILE);
        let original = fs::read_to_string(&target).unwrap();
        assert_eq!(change(None).unwrap(), LoginStatus::Enabled);
        assert_eq!(change(Some(true)).unwrap(), LoginStatus::Enabled);
        assert_eq!(fs::read_to_string(&target).unwrap(), original);
        assert_eq!(change(Some(false)).unwrap(), LoginStatus::Disabled);
        assert!(!target.exists());

        for foreign in [
            original.replace(old.name, "Old\nExec=/other"),
            original.replace(old.name, "Old\nName=New"),
            original.replace(old.name, "Old\rName=New"),
            original.replace(old.name, "../invalid"),
            original.replace(old.name, ""),
            original.replace(COMMAND, "\"/usr/bin/other\""),
            original.replace(APP.identifier, "org.example.other"),
            format!("{original}Hidden=true\n"),
            format!("{original}\n"),
        ] {
            fs::write(&target, &foreign).unwrap();
            assert_eq!(
                change(Some(false)).unwrap_err().kind(),
                io::ErrorKind::AlreadyExists
            );
            assert_eq!(fs::read_to_string(&target).unwrap(), foreign);
        }
    }

    #[test]
    fn installed_launcher_must_identify_exactly_one_current_executable() {
        let entry = "[Desktop Entry]\nName=Inbox 盒\nType=Application\nExec=/usr/bin/inbox";
        let check = |data: &str| matches_launcher(data, "Inbox 盒", "\"/usr/bin/inbox\"");
        assert!(check(entry));
        assert!(!check(&entry.replace("Inbox", "Other")));
        for suffix in [
            "-other",
            " %u",
            "\nExec=/other",
            "\nHidden=true",
            "\n[Desktop Entry]",
        ] {
            assert!(!check(&format!("{entry}{suffix}")));
        }
        assert_eq!(command(Path::new("/a/desk 雪")).unwrap(), "\"/a/desk 雪\"");
        for path in [
            "relative", "/a/%f", "/a/\"", "/a/$x", "/a/`cmd`", "/a/\n", "/a/\\",
        ] {
            assert!(command(Path::new(path)).is_err());
        }
    }

    #[test]
    fn temporary_registration_is_idempotent_and_never_replaces_a_conflict() {
        let root = tempfile::tempdir().unwrap();
        let config = root.path().canonicalize().unwrap().join("config");
        let change = |enabled| update(&config, APP, COMMAND, enabled);
        assert_eq!(change(None).unwrap(), LoginStatus::Disabled);
        assert_eq!(change(Some(false)).unwrap(), LoginStatus::Disabled);
        assert!(!config.exists());
        for enabled in [true, true, false, false] {
            let status = change(Some(enabled)).unwrap();
            assert_eq!(status == LoginStatus::Enabled, enabled);
            assert_eq!(change(None).unwrap(), status);
        }
        let target = config.join(FILE);
        fs::write(&target, "foreign").unwrap();
        for enabled in [None, Some(true), Some(false)] {
            assert_eq!(
                change(enabled).unwrap_err().kind(),
                io::ErrorKind::AlreadyExists
            );
            assert_eq!(fs::read_to_string(&target).unwrap(), "foreign");
        }
        let other = root.path().join("other");
        fs::write(&other, "ours").unwrap();
        fs::remove_file(&target).unwrap();
        std::os::unix::fs::symlink(&other, &target).unwrap();
        assert!(change(Some(false)).is_err());
        assert!(target.is_symlink());
    }
}
