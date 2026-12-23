#![cfg(windows)]

use object::{LittleEndian as LE, Object, ObjectSection, pe, read::pe::ResourceDirectory};
use std::{env, fs, path::Path, process::Command};

// Read the linked executable, not the intermediates in the build script's OUT_DIR.
fn resource(exe: &[u8], kind: u16, id: u16) -> Option<&[u8]> {
    let file = object::File::parse(exe).unwrap();
    let section = file.section_by_name(".rsrc")?;
    let directory = ResourceDirectory::new(section.data().unwrap());
    let mut table = directory.root().unwrap();
    for key in [kind, id] {
        let entry = table
            .entries
            .iter()
            .find(|e| e.name_or_id().id() == Some(key))?;
        table = entry.data(directory).unwrap().table().unwrap();
    }
    let data = table.entries[0].data(directory).unwrap().data().unwrap();
    let address = file.relative_address_base() + u64::from(data.offset_to_data.get(LE));
    section
        .data_range(address, data.size.get(LE).into())
        .unwrap()
}

fn version(exe: &[u8]) -> String {
    let bytes = resource(exe, pe::RT_VERSION, 1).unwrap();
    // VS_FIXEDFILEINFO: file and product versions are each two packed DWORDs.
    assert_eq!(&bytes[40..44], &0xfeef04bdu32.to_le_bytes());
    for offset in [48, 56] {
        assert_eq!(&bytes[offset..offset + 8], &[11, 0, 7, 0, 0, 0, 19, 0]);
    }
    let units: Vec<_> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes)
        .collect();
    String::from_utf16_lossy(&units)
}

#[test]
fn cargo_consumer_embeds_windows_resources_and_tracks_changes() {
    let dir = tempfile::Builder::new()
        .prefix("rui 应用 ")
        .tempdir()
        .unwrap();
    let root = dir.path();
    let helper = env::current_dir().unwrap();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("src/main.rs"), "fn main() {}").unwrap();
    let manifest = format!(
        r#"[workspace]
[package]
name = "rui-windows-resource-fixture"
version = "7.11.19-pre.4+5"
edition = "2024"
[build-dependencies]
rui-build = {{ path = {helper:?} }}
[profile.dev]
debug = 0
"#
    );
    fs::write(root.join("Cargo.toml"), &manifest).unwrap();
    fs::write(
        root.join("build.rs"),
        "fn main() { rui_build::build().unwrap() }",
    )
    .unwrap();

    // Reuse the outer Cargo build cache, but keep final artifacts in the fixture.
    let cache = Path::new(env!("CARGO_TARGET_TMPDIR")).parent().unwrap();
    let target = root.join("target");
    let cargo = || {
        Command::new(env!("CARGO"))
            .current_dir(root)
            .env("CARGO_BUILD_BUILD_DIR", cache)
            .args(["build", "--offline", "--target-dir"])
            .arg(&target)
            .output()
            .unwrap()
    };
    let build = || {
        let output = cargo();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        fs::read(target.join("debug/rui-windows-resource-fixture.exe")).unwrap()
    };
    let exe = build();
    assert!(resource(&exe, pe::RT_VERSION, 1).is_none());
    assert!(resource(&exe, pe::RT_GROUP_ICON, 1).is_none());

    let config = "[app]\nidentifier = 'org.example.desk'\n";
    fs::write(root.join("Rui.toml"), config).unwrap();
    let exe = build();
    assert!(version(&exe).contains("rui-windows-resource-fixture"));
    assert!(resource(&exe, pe::RT_GROUP_ICON, 1).is_none());

    fs::write(
        root.join("build.rs"),
        "fn main() { rui_build::build_with(&rui_build::Compiler::default()).unwrap() }",
    )
    .unwrap();
    let icon = root.join("resources/图标 app.png");
    fs::create_dir(root.join("resources")).unwrap();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([95, 150, 42, 200]))
        .save(&icon)
        .unwrap();
    fs::write(
        root.join("Rui.toml"),
        format!("{config}name = '门 𐐀 Desk'\n[bundle]\nicon = 'resources/图标 app.png'\n"),
    )
    .unwrap();
    let exe = build();
    let text = version(&exe);
    for value in ["门 𐐀 Desk", "org.example.desk", "7.11.19-pre.4+5"] {
        assert!(text.contains(value), "missing {value} in {text:?}");
    }
    let group = resource(&exe, pe::RT_GROUP_ICON, 1).unwrap();
    assert_eq!(&group[..6], &[0, 0, 1, 0, 10, 0]);
    let sizes = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
    let entries = group[6..].as_chunks::<14>().0;
    assert_eq!(entries.len(), sizes.len());
    for (entry, size) in entries.iter().zip(sizes) {
        assert_eq!(entry[..2], [size as u8; 2]); // 256 is encoded as 0.
        let id = u16::from_le_bytes([entry[12], entry[13]]);
        let png = resource(&exe, pe::RT_ICON, id).unwrap();
        let frame = image::load_from_memory(png).unwrap().into_rgba8();
        assert_eq!(frame.dimensions(), (size, size));
        assert_eq!(frame.get_pixel(0, 0).0, [95, 150, 42, 200]);
    }

    // A plausible PNG header alone must invalidate the old output and fail decoding.
    fs::write(&icon, &fs::read(&icon).unwrap()[..33]).unwrap();
    let output = cargo();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("图标 app.png"));
}
