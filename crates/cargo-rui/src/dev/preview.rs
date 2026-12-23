//! Own the process and (on Windows) its disposable executable as one unit.
use std::{
    io,
    path::Path,
    process::{Child, Command},
    sync::atomic::{AtomicBool, Ordering},
};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

pub(super) fn watch_interrupts() -> io::Result<()> {
    ctrlc::set_handler(|| INTERRUPTED.store(true, Ordering::Relaxed)).map_err(io::Error::other)
}

pub(super) fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::Relaxed)
}

#[derive(Default)]
pub(super) struct Preview {
    child: Option<Child>,
    #[cfg(any(windows, test))]
    copy: Option<tempfile::TempPath>,
}

#[cfg(any(windows, test))]
fn executable_copy(path: &Path) -> io::Result<tempfile::TempPath> {
    // Keep sibling DLL lookup unchanged. Never run Cargo's output in place on
    // Windows: an active image prevents Cargo from replacing that file.
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("missing binary directory"))?;
    let mut file = tempfile::Builder::new()
        .prefix(".rui-preview-")
        .suffix(".exe")
        .tempfile_in(parent)?;
    io::copy(&mut std::fs::File::open(path)?, &mut file)?;
    // CreateProcess needs the write handle closed before launch.
    Ok(file.into_temp_path())
}

impl Preview {
    pub(super) fn start(
        path: &Path,
        project: &super::Project,
        live: Option<&Path>,
    ) -> io::Result<Self> {
        let root = project.root();
        #[cfg(windows)]
        let mut preview = Self {
            child: None,
            copy: Some(executable_copy(path)?),
        };
        #[cfg(not(windows))]
        let mut preview = Self::default();
        #[cfg(windows)]
        let path = preview.copy.as_deref().unwrap();
        let mut command = Command::new(path);
        command.env_remove("RUI_DEV_ICON");
        #[cfg(target_os = "macos")]
        if let Some(icon) = &project.app.icon {
            command.env("RUI_DEV_ICON", root.join(icon));
        }
        if let Some(output) = live {
            command.env("RUI_LIVE_FILE", output);
        }
        preview.child = Some(command.current_dir(root).spawn()?);
        Ok(preview)
    }

    pub(super) fn finished(&mut self) -> io::Result<bool> {
        if let Some(child) = &mut self.child
            && let Some(status) = child.try_wait()?
        {
            self.child = None;
            self.cleanup();
            if !status.success() && !interrupted() {
                return Err(io::Error::other(format!("preview exited: {status}")));
            }
            return Ok(true);
        }
        Ok(false)
    }

    pub(super) fn stop(&mut self) -> io::Result<()> {
        if let Some(child) = &mut self.child {
            if let Err(error) = child.kill()
                && child.try_wait()?.is_none()
            {
                return Err(error);
            }
            child.wait()?;
            self.child = None;
        }
        self.cleanup();
        Ok(())
    }

    fn cleanup(&mut self) {
        #[cfg(any(windows, test))]
        if let Some(copy) = self.copy.take() {
            // Antivirus scanners can briefly keep an image open after wait().
            for attempt in 0..=5 {
                match std::fs::remove_file(&copy) {
                    Ok(()) => break,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => break,
                    Err(e) if attempt == 5 => eprintln!("Cannot clean up {}: {e}", copy.display()),
                    Err(_) => std::thread::sleep(std::time::Duration::from_millis(40)),
                }
            }
        }
    }
}

impl Drop for Preview {
    fn drop(&mut self) {
        if let Err(error) = self.stop() {
            eprintln!("Cannot stop preview: {error}");
        }
    }
}

#[test]
fn copies_are_unique_siblings_and_failed_preparation_leaves_no_file() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let exe = dir.path().join("app name.exe");
    assert!(executable_copy(&exe).is_err());
    std::fs::write(&exe, b"first")?;
    let old = Preview {
        child: None,
        copy: Some(executable_copy(&exe)?),
    };
    std::fs::write(&exe, b"second")?;
    let next = executable_copy(&exe)?;
    let first = old.copy.as_ref().unwrap();
    assert_eq!(next.parent(), Some(dir.path()));
    assert_ne!(first.to_path_buf(), next.to_path_buf());
    assert_eq!(std::fs::read(first)?, b"first");
    assert_eq!(std::fs::read(&next)?, b"second");
    drop(old);
    drop(next);
    assert_eq!(dir.path().read_dir()?.count(), 1);
    Ok(())
}
