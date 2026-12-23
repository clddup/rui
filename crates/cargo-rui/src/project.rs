//! One explicit Cargo package and binary, shared by preview and distribution.
use crate::Diagnostics;
use serde_json::Value;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) enum Build<'a> {
    Dev(u64),
    Live(&'a Path),
    #[cfg(target_os = "macos")]
    Release(&'a str),
}
pub(crate) struct Project {
    pub manifest: PathBuf,
    package: String,
    pub bin: String,
}

impl Project {
    pub fn new(manifest: Option<PathBuf>, bin: Option<String>) -> io::Result<Self> {
        let manifest = manifest
            .ok_or_else(|| io::Error::other("--manifest-path Cargo.toml is required"))?
            .canonicalize()?;
        let config: toml::Table = fs::read_to_string(&manifest)?
            .parse()
            .map_err(io::Error::other)?;
        let package = config
            .get("package")
            .and_then(|p| p.get("name"))
            .and_then(|n| n.as_str())
            .ok_or_else(|| io::Error::other("pass a package manifest, not a virtual workspace"))?;
        Ok(Self {
            manifest,
            package: package.to_owned(),
            bin: bin.unwrap_or_else(|| package.to_owned()),
        })
    }

    pub fn root(&self) -> &Path {
        self.manifest.parent().unwrap()
    }

    pub fn build(&self, mode: Build<'_>) -> io::Result<Option<PathBuf>> {
        let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        cargo
            .env_remove("RUI_DEV_ASSETS")
            .env_remove("RUI_LIVE_PACKAGE")
            .env_remove("RUI_LIVE_SNAPSHOT")
            .env_remove("RUI_LIVE_FILE");
        if let Build::Dev(stamp) = mode {
            cargo.env("RUI_DEV_ASSETS", stamp.to_string());
        }
        if let Build::Live(path) = mode {
            cargo
                .env("RUI_LIVE_PACKAGE", self.root())
                .env("RUI_LIVE_SNAPSHOT", path);
        }
        cargo
            .args(["build", "--message-format=json", "--manifest-path"])
            .arg(&self.manifest)
            .arg("-p")
            .arg(&self.package)
            .arg("--bin")
            .arg(&self.bin);
        #[cfg(target_os = "macos")]
        if let Build::Release(_) = mode {
            cargo.arg("--release");
        }
        // Forward Cargo's progress immediately; a cold release link can take minutes.
        let output = cargo.stderr(std::process::Stdio::inherit()).output()?;
        let mut executable = None;
        let mut diagnostics = Diagnostics::default();
        for bytes in output.stdout.split(|b| *b == b'\n') {
            let Ok(event) = serde_json::from_slice::<Value>(bytes) else {
                continue;
            };
            match event["reason"].as_str() {
                Some("compiler-message") => {
                    let message = &event["message"];
                    for note in diagnostics.notes(message) {
                        eprintln!("{note}");
                    }
                    if let Some(text) = message["rendered"].as_str() {
                        eprint!("{text}");
                    }
                }
                Some("compiler-artifact")
                    if event["target"]["kind"][0] == "bin"
                        && event["target"]["name"] == self.bin
                        && event["manifest_path"]
                            .as_str()
                            .and_then(|s| Path::new(s).canonicalize().ok())
                            .as_ref()
                            == Some(&self.manifest) =>
                {
                    #[cfg(target_os = "macos")]
                    if let Build::Release(package_id) = mode
                        && event["package_id"] != package_id
                    {
                        return Err(io::Error::other(
                            "unexpected package ID for selected binary",
                        ));
                    }
                    if executable.is_some() {
                        return Err(io::Error::other("ambiguous Cargo binary"));
                    }
                    executable = Some(PathBuf::from(
                        event["executable"]
                            .as_str()
                            .ok_or_else(|| io::Error::other("missing binary path"))?,
                    ));
                }
                _ => {}
            }
        }
        if !output.status.success() {
            if matches!(mode, Build::Dev(_)) {
                eprintln!("Build failed; waiting for source changes.");
            }
            return Ok(None);
        }
        executable
            .map(Some)
            .ok_or_else(|| io::Error::other("Cargo did not report the selected package binary"))
    }
}
