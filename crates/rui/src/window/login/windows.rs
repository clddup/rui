use super::{AppIdentity, LoginStatus, registration, unsupported};
use std::{
    env, io,
    path::{Path, PathBuf},
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, MAX_PATH},
    System::Registry::*,
    UI::Shell::{
        CSIDL_LOCAL_APPDATA, CSIDL_PROGRAM_FILES, CSIDL_PROGRAM_FILESX86, SHGetFolderPathW,
    },
};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub(super) fn access(app: AppIdentity, enabled: Option<bool>) -> io::Result<LoginStatus> {
    let canonical = env::current_exe()?.canonicalize()?;
    // canonicalize returns a verbatim path. Only convert local drive paths
    // which are safe to execute using regular Win32 path semantics.
    let path = canonical
        .to_str()
        .and_then(|p| p.strip_prefix(r"\\?\"))
        .ok_or_else(|| unsupported("expected a local Windows installation"))?;
    let command = command(path)?;
    let dir = Path::new(path).parent().ok_or_else(not_installed)?;
    if ![
        CSIDL_PROGRAM_FILES,
        CSIDL_PROGRAM_FILESX86,
        CSIDL_LOCAL_APPDATA,
    ]
    .into_iter()
    .any(|folder| install_root(folder).is_some_and(|root| dir != root && dir.starts_with(root)))
    {
        return Err(not_installed());
    }
    let uninstall = format!(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{}",
        app.identifier
    );
    let record = Key::open(&uninstall, None)?.ok_or_else(not_installed)?;
    verify_record(app, path, |key| record.read(key))?;

    let Some(run) = Key::open(RUN, enabled)? else {
        return Ok(LoginStatus::Disabled);
    };
    let before = registration(run.read(app.identifier)?.as_deref(), command.as_str())?;
    let name = wide(app.identifier);
    // SAFETY: run owns the opened HKCU handle. Both buffers are terminated
    // UTF-16, and the byte count includes the command's trailing NUL.
    unsafe {
        match (enabled, before) {
            (Some(true), LoginStatus::Disabled) => {
                let data = wide(&command);
                check(RegSetValueExW(
                    run.0,
                    name.as_ptr(),
                    0,
                    REG_SZ,
                    data.as_ptr().cast(),
                    (data.len() * 2) as u32,
                ))?;
                Ok(LoginStatus::Enabled)
            }
            (Some(false), LoginStatus::Enabled) => {
                check(RegDeleteValueW(run.0, name.as_ptr()))?;
                Ok(LoginStatus::Disabled)
            }
            _ => Ok(before),
        }
    }
}

fn verify_record(
    app: AppIdentity,
    path: &str,
    read: impl Fn(&str) -> io::Result<Option<String>>,
) -> io::Result<()> {
    let (dir, _) = path.rsplit_once('\\').ok_or_else(not_installed)?;
    for (key, expected) in [
        ("DisplayName", app.name),
        ("InstallLocation", dir),
        ("DisplayIcon", path),
    ] {
        if read(key)?.as_deref() != Some(expected) {
            return Err(not_installed());
        }
    }
    Ok(())
}

fn not_installed() -> io::Error {
    unsupported("expected a matching current-user Windows installation record")
}

fn command(path: &str) -> io::Result<String> {
    if !matches!(
        path.as_bytes(),
        [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..]
    ) || path[3..].contains([':', '"', '%', '/'])
        || path.chars().any(char::is_control)
        || path
            .split('\\')
            .any(|part| part.is_empty() || part.ends_with(['.', ' ']))
        || !path.to_ascii_lowercase().ends_with(".exe")
        || path.encode_utf16().count() + 3 > MAX_PATH as usize
    {
        return Err(unsupported("unsupported Windows Run command path"));
    }
    Ok(format!("\"{path}\""))
}

fn install_root(folder: u32) -> Option<PathBuf> {
    let mut path = [0; MAX_PATH as usize];
    // SAFETY: the output buffer holds MAX_PATH WCHARs. No CSIDL_FLAG_CREATE.
    let hr =
        unsafe { SHGetFolderPathW(null_mut(), folder as i32, null_mut(), 0, path.as_mut_ptr()) };
    if hr != 0 {
        return None;
    }
    let len = path.iter().position(|&c| c == 0)?;
    let mut root = PathBuf::from(String::from_utf16(&path[..len]).ok()?);
    if folder == CSIDL_LOCAL_APPDATA {
        root.push("Programs");
    }
    Some(root)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn check(code: u32) -> io::Result<()> {
    if code == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: only handles successfully opened below are owned.
        unsafe {
            RegCloseKey(self.0);
        }
    }
}

impl Key {
    fn open(path: &str, enabled: Option<bool>) -> io::Result<Option<Self>> {
        let path = wide(path);
        let mut key = null_mut();
        let access = KEY_QUERY_VALUE | if enabled.is_some() { KEY_SET_VALUE } else { 0 };
        // SAFETY: a terminated subkey under HKCU and a writable handle slot.
        // Read-only checks and disabling must never create a registry key.
        let code = unsafe {
            if enabled == Some(true) {
                RegCreateKeyExW(
                    HKEY_CURRENT_USER,
                    path.as_ptr(),
                    0,
                    null(),
                    0,
                    access,
                    null(),
                    &mut key,
                    null_mut(),
                )
            } else {
                RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, access, &mut key)
            }
        };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(code)?;
        Ok(Some(Self(key)))
    }

    fn read(&self, name: &str) -> io::Result<Option<String>> {
        let mut data = [0u16; MAX_PATH as usize];
        let mut bytes = size_of_val(&data) as u32;
        let mut kind = 0;
        // SAFETY: live key, terminated name, writable type and byte count,
        // and the buffer is exactly the supplied capacity. No REG_EXPAND_SZ.
        let code = unsafe {
            RegQueryValueExW(
                self.0,
                wide(name).as_ptr(),
                null(),
                &mut kind,
                data.as_mut_ptr().cast(),
                &mut bytes,
            )
        };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        check(code)?;
        let data = &data[..bytes as usize / 2];
        if kind != REG_SZ || !bytes.is_multiple_of(2) || data.last() != Some(&0) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "expected a terminated REG_SZ",
            ));
        }
        String::from_utf16(&data[..data.len() - 1])
            .map(Some)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uninstall_record_must_bind_both_identity_and_executable() {
        let app = super::super::APP;
        let path = r"C:\Apps\Inbox\inbox.exe";
        let read = |key: &str| {
            Ok(Some(
                match key {
                    "DisplayName" => app.name,
                    "InstallLocation" => r"C:\Apps\Inbox",
                    "DisplayIcon" => path,
                    _ => panic!(),
                }
                .to_owned(),
            ))
        };
        assert!(verify_record(app, path, read).is_ok());
        assert!(verify_record(app, path, |_| Ok(None)).is_err());
        assert!(verify_record(app, r"C:\Apps\Inbox\other.exe", read).is_err());
        assert!(
            verify_record(
                AppIdentity {
                    name: "Other",
                    ..app
                },
                path,
                read
            )
            .is_err()
        );
    }

    #[test]
    fn run_only_accepts_a_single_quoted_local_executable() {
        let path = r"C:\Program Files\Inbox 盒\inbox.exe";
        assert_eq!(command(path).unwrap(), format!("\"{path}\""));
        for bad in [
            r"\\server\x.exe",
            r"C:\%temp%\x.exe",
            r"C:\x:fork.exe",
            r"C:\..\x.exe",
            "C:\\a\" --other.exe",
            "C:\\a\0.exe",
            "x.exe",
        ] {
            assert!(command(bad).is_err());
        }
        assert!(command(&format!("C:\\{}.exe", "a".repeat(255))).is_err());
    }
}
