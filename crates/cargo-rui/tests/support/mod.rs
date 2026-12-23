use std::{fs, path::Path, process::Command};

// A flat pixel, expanded by the same system tool used to make iconset slots.
pub fn png(path: &Path, size: u32) {
    let source = path.with_extension("ppm");
    fs::write(&source, "P3\n1 1\n255\n50 60 70\n").unwrap();
    let size = size.to_string();
    let result = Command::new("/usr/bin/sips")
        .args(["-s", "format", "png", "-z", &size, &size])
        .arg(&source)
        .arg("--out")
        .arg(path)
        .output()
        .unwrap();
    fs::remove_file(source).unwrap();
    assert!(result.status.success() && path.is_file(), "{result:?}");
}
