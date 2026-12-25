use std::{env, fs, io, path::Path};

fn collect(root: &Path, relative: &Path, files: &mut Vec<String>) -> io::Result<()> {
    let path = root.join(relative);
    let meta = path.symlink_metadata()?;
    if meta.is_dir() {
        for entry in fs::read_dir(path)? {
            let name = entry?.file_name();
            if !name.to_string_lossy().starts_with('.') && name != "target" {
                collect(root, &relative.join(name), files)?;
            }
        }
    } else if !meta.is_file() {
        return Err(io::Error::other(format!(
            "not a regular source: {}",
            path.display()
        )));
    } else if matches!(
        relative.extension().and_then(|e| e.to_str()),
        Some("rs" | "rui")
    ) || matches!(
        relative.file_name().and_then(|n| n.to_str()),
        Some("Cargo.toml" | "LICENSE-Lucide")
    ) {
        let name = relative
            .to_str()
            .ok_or_else(|| io::Error::other("invalid SDK filename"))?;
        files.push(name.replace('\\', "/"));
    }
    Ok(())
}

fn main() -> io::Result<()> {
    println!("cargo:rerun-if-changed=build.rs");
    if env::var_os("CARGO_FEATURE_EMBEDDED_SOURCE").is_none() {
        return Ok(());
    }
    let root = Path::new("../..");
    let mut files = Vec::new();
    for name in [
        "rui",
        "rui-kit",
        "rui-build",
        "rui-compiler",
        "rui-style",
        "rui-contract",
        "rui-syntax",
        "rui-sourcemap",
    ] {
        let base = Path::new("crates").join(name);
        if !root.join(&base).symlink_metadata()?.is_dir() {
            return Err(io::Error::other("expected an SDK crate directory"));
        }
        println!("cargo:rerun-if-changed=../../crates/{name}/src");
        for file in ["Cargo.toml", "src", "build.rs", "LICENSE-Lucide"] {
            let relative = base.join(file);
            if matches!(file, "build.rs" | "LICENSE-Lucide")
                && !root.join(&relative).try_exists()?
            {
                continue;
            }
            collect(root, &relative, &mut files)?;
        }
    }
    files.sort();
    let mut generated = String::from("&[\n");
    for file in files {
        generated.push_str(&format!(
            "({file:?}, include_bytes!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../../\", {file:?})) as &[u8]),\n"
        ));
    }
    generated.push(']');
    fs::write(
        Path::new(&env::var_os("OUT_DIR").unwrap()).join("embedded.rs"),
        generated,
    )
}
