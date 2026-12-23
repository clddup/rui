use super::{AppIdentity, LoginStatus, unsupported};
use objc2_foundation::{NSBundle, NSString};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use std::{
    env, io,
    path::{Path, PathBuf},
};

pub(super) fn access(app: AppIdentity, enabled: Option<bool>) -> io::Result<LoginStatus> {
    if !objc2::available!(macos = 13.0) {
        return Err(unsupported("launch at login requires macOS 13 or later"));
    }
    let bundle = NSBundle::mainBundle();
    let info = |key: &str| {
        let value = bundle.objectForInfoDictionaryKey(&NSString::from_str(key))?;
        Some(value.downcast_ref::<NSString>()?.to_string())
    };
    let root = PathBuf::from(bundle.bundlePath().to_string()).canonicalize()?;
    let exe = env::current_exe()?.canonicalize()?;
    if !installed(&root, &exe, env::home_dir().as_deref())
        || bundle
            .executablePath()
            .map(|path| PathBuf::from(path.to_string()))
            != Some(exe)
        || bundle
            .bundleIdentifier()
            .is_none_or(|id| id.to_string() != app.identifier)
        || info("CFBundleName").as_deref() != Some(app.name)
        || info("CFBundlePackageType").as_deref() != Some("APPL")
    {
        return Err(unsupported(
            "expected the matching main .app installed in Applications",
        ));
    }

    // SAFETY: checked OS availability above. Only the current bundle's main
    // service is used, retained for all calls; no caller-provided service IDs.
    unsafe {
        let service = SMAppService::mainAppService();
        let before = status(service.status())?;
        let result = match (enabled, before) {
            (Some(true), LoginStatus::Disabled) => service.registerAndReturnError(),
            (Some(false), LoginStatus::Enabled | LoginStatus::RequiresApproval) => {
                service.unregisterAndReturnError()
            }
            _ => return Ok(before),
        };
        let after = status(service.status())?;
        // A denial can accompany registration. Never retry or prompt for approval.
        if !(enabled == Some(true) && after == LoginStatus::RequiresApproval) {
            result.map_err(|error| io::Error::other(error.to_string()))?;
        }
        Ok(after)
    }
}

fn installed(root: &Path, exe: &Path, home: Option<&Path>) -> bool {
    root.extension().is_some_and(|ext| ext == "app")
        && (root.parent() == Some(Path::new("/Applications"))
            || home.is_some_and(|home| root.parent() == Some(&home.join("Applications"))))
        && exe.parent() == Some(&root.join("Contents/MacOS"))
}

fn status(value: SMAppServiceStatus) -> io::Result<LoginStatus> {
    match value {
        SMAppServiceStatus::NotRegistered => Ok(LoginStatus::Disabled),
        SMAppServiceStatus::Enabled => Ok(LoginStatus::Enabled),
        SMAppServiceStatus::RequiresApproval => Ok(LoginStatus::RequiresApproval),
        _ => Err(unsupported("macOS did not find this app's login service")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_installed_main_executable_qualifies() {
        let home = Some(Path::new("/Users/example"));
        for (path, valid) in [
            ("/Applications/X.app", true),
            ("/Users/example/Applications/X.app", true),
            ("/tmp/target/bundle/X.app", false),
            ("/Applications/X", false),
            ("/Applications/X.app/Contents/Helpers/Y.app", false),
        ] {
            let root = Path::new(path);
            assert_eq!(installed(root, &root.join("Contents/MacOS/x"), home), valid);
            assert!(!installed(root, Path::new("/tmp/x"), home));
        }
    }

    #[test]
    fn distinguishes_consent_from_missing_service() {
        assert_eq!(
            status(SMAppServiceStatus::RequiresApproval).unwrap(),
            LoginStatus::RequiresApproval
        );
        assert_eq!(
            status(SMAppServiceStatus::NotRegistered).unwrap(),
            LoginStatus::Disabled
        );
        assert_eq!(
            status(SMAppServiceStatus::Enabled).unwrap(),
            LoginStatus::Enabled
        );
        assert!(status(SMAppServiceStatus::NotFound).is_err());
    }
}
