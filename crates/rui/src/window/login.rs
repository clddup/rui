//! Explicit, per-user login registration for the installed main executable only.
use super::AppIdentity;
use std::io;

#[cfg(target_os = "linux")]
#[path = "login/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "login/macos.rs"]
mod platform;
#[cfg(windows)]
#[path = "login/windows.rs"]
mod platform;

/// The application's login registration, not a guarantee that the OS will run it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginStatus {
    Disabled,
    Enabled,
    /// Registered, but the user must allow the app in macOS System Settings.
    RequiresApproval,
}

impl AppIdentity {
    /// Inspect the installed app's per-user registration without changing it.
    /// Debug builds, previews, unsupported packages and unverified installations
    /// return an error, not `Disabled`.
    pub fn login_status(self) -> io::Result<LoginStatus> {
        access(self, None)
    }

    /// Explicitly opt the installed app in or out, returning its new status.
    /// Use only in response to a user choice. Does not override OS approval,
    /// replace another app's registration or accept arbitrary launch arguments.
    pub fn set_launch_at_login(self, enabled: bool) -> io::Result<LoginStatus> {
        access(self, Some(enabled))
    }
}

fn access(app: AppIdentity, enabled: Option<bool>) -> io::Result<LoginStatus> {
    validate(
        app,
        cfg!(debug_assertions),
        option_env!("RUI_DEV_PREVIEW").is_some(),
    )?;
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    {
        platform::access(app, enabled)
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = enabled;
        Err(unsupported(
            "launch at login is unavailable on this platform",
        ))
    }
}

fn validate(app: AppIdentity, debug: bool, preview: bool) -> io::Result<()> {
    if !rui_contract::valid_identifier(app.identifier)
        || app.identifier.len() > 128
        || app.name.trim() != app.name
        || app.name.starts_with('.')
        || app.name.len() > 251
        || app.name.contains('/')
        || !rui_contract::valid_asset_key(app.name)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid login application identity",
        ));
    }
    if debug || preview {
        return Err(unsupported(
            "launch at login requires an installed release build",
        ));
    }
    Ok(())
}

fn unsupported(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, reason)
}

#[cfg(any(target_os = "linux", windows, test))]
fn registration(existing: Option<&str>, expected: &str) -> io::Result<LoginStatus> {
    match existing {
        None => Ok(LoginStatus::Disabled),
        Some(value) if value == expected => Ok(LoginStatus::Enabled),
        Some(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "unrecognized login registration",
        )),
    }
}

#[cfg(test)]
const APP: AppIdentity = AppIdentity {
    identifier: "org.example.inbox",
    name: "Inbox 盒",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_identities_and_development_builds_before_os_access() {
        assert!(validate(APP, false, false).is_ok());
        for id in ["", "one", "org./app", "a..b", "org.a\0"] {
            assert_eq!(
                validate(
                    AppIdentity {
                        identifier: id,
                        ..APP
                    },
                    false,
                    false
                )
                .unwrap_err()
                .kind(),
                io::ErrorKind::InvalidInput
            );
        }
        for name in ["", " ", "../test", "hi\nExec=test", "bad\0name"] {
            assert!(validate(AppIdentity { name, ..APP }, false, false).is_err());
        }
        for (debug, preview) in [(true, false), (false, true)] {
            assert_eq!(
                validate(APP, debug, preview).unwrap_err().kind(),
                io::ErrorKind::Unsupported
            );
        }
    }

    #[test]
    fn foreign_registrations_are_not_disabled_or_ours() {
        assert_eq!(registration(None, "ours").unwrap(), LoginStatus::Disabled);
        assert_eq!(
            registration(Some("ours"), "ours").unwrap(),
            LoginStatus::Enabled
        );
        assert_eq!(
            registration(Some("ours -arg"), "ours").unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
    }
}
