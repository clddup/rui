//! Disposable metadata for the default, statically linked build helper. The
//! manifest never supplies paths or Rust code. Discovery owns all filenames.
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

const MANIFEST: &str = "components.v1.json";
type Entries = BTreeMap<String, (bool, String)>;

pub(super) struct Cache {
    path: PathBuf,
    common: Sha256,
    previous: Entries,
    current: Entries,
}

fn finish(hash: Sha256) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in hash.finalize() {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

fn field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

// Bind the dynamic-table bit to both the input and the exact output pair.
fn output(input: &str, dynamic: bool, rust: &[u8], map: &[u8]) -> String {
    let mut hash = Sha256::new();
    hash.update(input);
    hash.update([u8::from(dynamic)]);
    field(&mut hash, rust);
    field(&mut hash, map);
    finish(hash)
}

// Hashing a debug build script can cost more than compiling a small application.
// File sizes only decide whether to try the cache; they never establish a hit.
pub(super) fn worthwhile(components: &[(PathBuf, String)]) -> bool {
    if components.len() < 2 || components.len() >= 64 {
        return components.len() >= 64;
    }
    let mut remaining: u64 = 16 * 1024;
    for (path, _) in components {
        let Ok(meta) = fs::metadata(path) else {
            return false;
        };
        remaining = remaining.saturating_sub(meta.len());
        if remaining == 0 {
            return true;
        }
    }
    false
}

impl Cache {
    pub fn open(src: &Path, out: &Path, live: bool, keys: &[String]) -> Option<Self> {
        // Local compiler, contract and style edits need not bump crate versions.
        let exe = fs::read(env::current_exe().ok()?).ok()?;
        let mut common = Sha256::new();
        field(&mut common, &exe);
        field(&mut common, src.as_os_str().as_encoded_bytes());
        field(
            &mut common,
            std::path::absolute(src)
                .ok()?
                .as_os_str()
                .as_encoded_bytes(),
        );
        common.update([u8::from(live)]);
        field(&mut common, &serde_json::to_vec(keys).ok()?);
        let path = out.join(MANIFEST);
        if fs::symlink_metadata(&path).is_ok_and(|m| !m.is_file()) {
            return None;
        }
        let previous = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Some(Self {
            path,
            common,
            previous,
            current: Entries::new(),
        })
    }

    // The relative module path also determines nesting depth and live key.
    pub fn input(&self, relative: &str, source: &str) -> String {
        let mut hash = self.common.clone();
        field(&mut hash, relative.as_bytes());
        field(&mut hash, source.as_bytes());
        finish(hash)
    }

    pub fn reuse(&mut self, input: &str, generated: &Path) -> Option<bool> {
        let (dynamic, expected) = self.previous.remove(input)?;
        let rust = fs::read(generated).ok()?;
        let map = fs::read(generated.with_extension("rs.map")).ok()?;
        if output(input, dynamic, &rust, &map) != expected {
            return None;
        }
        self.current.insert(input.to_owned(), (dynamic, expected));
        Some(dynamic)
    }

    pub fn record(&mut self, input: String, dynamic: bool, rust: &[u8], map: &[u8]) {
        let digest = output(&input, dynamic, rust, map);
        self.current.insert(input, (dynamic, digest));
    }

    pub fn save(self) {
        // A missing or interrupted cache write only costs a future recompile.
        if let Ok(bytes) = serde_json::to_vec(&self.current) {
            let _ = super::write_changed(&self.path, &bytes);
        }
    }
}
