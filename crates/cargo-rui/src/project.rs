//! One explicit Cargo package and binary, shared by preview and distribution.
use crate::Diagnostics;
use rui_contract::manifest::{AppConfig, read_config};
use serde_json::Value;
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// Match Cargo member or exclusion patterns without enumerating the filesystem.
pub(crate) fn matches_workspace_patterns(
    patterns: &toml::Value,
    relative: &Path,
) -> io::Result<bool> {
    let options = glob::MatchOptions {
        require_literal_separator: true,
        ..glob::MatchOptions::new()
    };
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid workspace member patterns",
        )
    };
    let mut matched = false;
    for pattern in patterns.as_array().ok_or_else(invalid)? {
        let pattern = pattern.as_str().ok_or_else(invalid)?;
        let pattern = pattern.trim_start_matches("./").trim_end_matches('/');
        matched |= glob::Pattern::new(pattern)
            .map_err(io::Error::other)?
            .matches_path_with(relative, options);
    }
    Ok(matched)
}

pub(crate) enum Build<'a> {
    Dev(u64),
    Live(&'a Path),
    Release(&'a str),
}
pub(crate) struct Project {
    pub manifest: PathBuf,
    pub(crate) package: String,
    pub bin: String,
    pub app: AppConfig,
}

impl Project {
    pub fn new(manifest: PathBuf, bin: Option<String>, overrides: AppConfig) -> io::Result<Self> {
        let manifest = manifest.canonicalize()?;
        let (package, app) = Self::parse_manifest(
            &fs::read(&manifest)?,
            read_config(manifest.parent().unwrap())?.as_deref(),
            overrides,
        )?;
        Ok(Self {
            manifest,
            bin: bin.unwrap_or_else(|| package.clone()),
            package,
            app,
        })
    }

    pub fn parse_manifest(
        bytes: &[u8],
        rui: Option<&[u8]>,
        overrides: AppConfig,
    ) -> io::Result<(String, AppConfig)> {
        let config: toml::Table = toml::from_slice(bytes).map_err(io::Error::other)?;
        let package = config
            .get("package")
            .and_then(toml::Value::as_table)
            .ok_or_else(|| io::Error::other("pass a package manifest, not a virtual workspace"))?;
        let name = package
            .get("name")
            .and_then(toml::Value::as_str)
            .ok_or_else(|| io::Error::other("missing package name"))?;
        Ok((
            name.to_owned(),
            AppConfig::from_manifests(&config, rui, overrides)?,
        ))
    }

    pub fn root(&self) -> &Path {
        self.manifest.parent().unwrap()
    }

    pub fn build(&self, mode: Build<'_>) -> io::Result<Option<PathBuf>> {
        let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        cargo
            .env_remove("RUI_DEV_ICON")
            .env_remove("RUI_DEV_PREVIEW")
            .env_remove("RUI_BUNDLE_METADATA")
            .env_remove("RUI_DEV_ASSETS")
            .env_remove("RUI_LIVE_PACKAGE")
            .env_remove("RUI_LIVE_SNAPSHOT")
            .env_remove("RUI_LIVE_FILE");
        if matches!(mode, Build::Dev(_) | Build::Live(_)) {
            cargo.env("RUI_DEV_PREVIEW", "1");
        }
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
        if let Build::Release(_) = mode {
            cargo.arg("--release");
            #[cfg(target_os = "macos")]
            {
                // Only the selected package may apply bundle overrides. Dependencies
                // and sibling build scripts still read their own Rui.toml.
                let metadata = serde_json::to_string(&(
                    self.root(),
                    self.app.name.as_ref().unwrap_or(&self.bin),
                    &self.app.identifier,
                    &self.app.icon,
                ))?;
                cargo.env("RUI_BUNDLE_METADATA", metadata);
            }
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
