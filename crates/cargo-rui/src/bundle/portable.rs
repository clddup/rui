//! Native binary distribution, not an installer or a shared-library collector.
use flate2::{Compression, write::GzEncoder};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};
use tar::{Builder, Header};

fn target(os: &str, arch: &str) -> io::Result<u16> {
    match (os, arch) {
        ("windows", "x86_64") => Ok(0x8664),
        ("windows", "aarch64") => Ok(0xaa64),
        ("linux", "x86_64") => Ok(62),
        ("linux", "aarch64") => Ok(183),
        _ => Err(io::Error::other("expected Windows or Linux x86_64/aarch64")),
    }
}

// Catch foreign outputs selected by .cargo/config.toml. This is not a loader.
fn check_native(file: &mut File, os: &str) -> io::Result<()> {
    let machine = target(os, std::env::consts::ARCH)?;
    let mut header = [0; 64];
    file.read_exact(&mut header)?;
    let valid = if os == "windows" && &header[..2] == b"MZ" {
        let offset = u32::from_le_bytes(header[60..].try_into().unwrap());
        file.seek(SeekFrom::Start(offset.into()))?;
        file.read_exact(&mut header)?;
        offset >= 64
            && &header[..4] == b"PE\0\0"
            && header[4..6] == machine.to_le_bytes()
            && u16::from_le_bytes([header[22], header[23]]) & 0x2002 == 2
            && header[24..26] == 0x20bu16.to_le_bytes()
    } else {
        let offset = u64::from_le_bytes(header[32..40].try_into().unwrap());
        let count = u16::from_le_bytes([header[56], header[57]]);
        os == "linux"
            && &header[..7] == b"\x7fELF\x02\x01\x01"
            && matches!(header[7], 0 | 3)
            && matches!(&header[16..18], [2 | 3, 0])
            && header[18..20] == machine.to_le_bytes()
            && header[24..32] != [0; 8]
            && header[54..56] == 56u16.to_le_bytes()
            && count > 0
            && offset >= 64
            && offset.saturating_add(56 * u64::from(count)) <= file.metadata()?.len()
    };
    if !valid {
        return Err(io::Error::other("binary does not match native platform"));
    }
    file.rewind()
}

fn entry(size: u64, mode: u32) -> Header {
    let mut h = Header::new_gnu();
    h.set_size(size);
    h.set_mode(mode);
    h.set_entry_type(tar::EntryType::Regular);
    h
}

pub(super) fn publish(
    executable: &Path,
    bin: &str,
    name: &str,
    identifier: &str,
    version: &str,
    dest: &Path,
    os: &str,
) -> io::Result<()> {
    if bin.contains('/')
        || !rui_contract::valid_asset_key(bin)
        || !executable.symlink_metadata()?.is_file()
    {
        return Err(io::Error::other("expected a regular application binary"));
    }
    let mut source = File::open(executable)?;
    check_native(&mut source, os)?;
    let filename = if os == "windows" {
        format!("{bin}.exe")
    } else {
        bin.to_owned()
    };
    let metadata = serde_json::to_vec_pretty(&serde_json::json!({
        "schema": 1, "executable": filename, "name": name, "identifier": identifier,
        "version": version, "rui_cli_version": env!("CARGO_PKG_VERSION"),
        "os": os, "arch": std::env::consts::ARCH,
        "bundled_system_libraries": false,
    }))?;
    let mut temp = tempfile::NamedTempFile::new_in(dest.parent().unwrap())?;
    let mut tar = Builder::new(GzEncoder::new(&mut temp, Compression::default()));
    tar.append_data(
        &mut entry(source.metadata()?.len(), 0o755),
        filename,
        source,
    )?;
    tar.append_data(
        &mut entry(metadata.len() as u64, 0o644),
        "rui-app.json",
        metadata.as_slice(),
    )?;
    tar.into_inner()?.finish()?;
    temp.as_file().sync_all()?;
    temp.persist_noclobber(dest).map_err(|e| e.error)?;
    println!("Created {}", dest.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archive_contract_and_refusal() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("source");
        for os in ["linux", "windows"] {
            let file = tmp.path().join(format!("{os}.tar.gz"));
            let pack = |bin| {
                publish(
                    &source,
                    bin,
                    "编辑",
                    "org.example.ed",
                    "1.2.3-rc.1+build.7",
                    &file,
                    os,
                )
            };
            let mut data = [0u8; 192];
            let machine = target(os, std::env::consts::ARCH).unwrap();
            let pos = if os == "windows" {
                data[..2].copy_from_slice(b"MZ");
                data[60] = 64;
                data[64..68].copy_from_slice(b"PE\0\0");
                data[86] = 2;
                data[88..90].copy_from_slice(&0x20bu16.to_le_bytes());
                68
            } else {
                data[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
                data[16] = 3;
                data[24] = 1;
                data[32] = 64;
                data[54] = 56;
                data[56] = 1;
                18
            };
            std::fs::write(&source, data).unwrap();
            assert!(pack("editor").is_err());
            assert!(!file.exists());
            data[pos..pos + 2].copy_from_slice(&machine.to_le_bytes());
            std::fs::write(&source, data).unwrap();
            assert!(pack("aux").is_err());
            assert!(pack("../escape").is_err());
            pack("editor").unwrap();
            let bytes = std::fs::read(&file).unwrap();
            assert_eq!(
                pack("editor").unwrap_err().kind(),
                io::ErrorKind::AlreadyExists
            );
            assert_eq!(std::fs::read(&file).unwrap(), bytes);
            let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(bytes.as_slice()));
            let mut entries = tar.entries().unwrap();
            let mut binary = entries.next().unwrap().unwrap();
            let expected = if os == "windows" {
                "editor.exe"
            } else {
                "editor"
            };
            assert_eq!(&*binary.path().unwrap(), Path::new(expected));
            assert_eq!(binary.header().mode().unwrap(), 0o755);
            let mut unpacked = vec![];
            binary.read_to_end(&mut unpacked).unwrap();
            assert_eq!(unpacked, data);
            let manifest = entries.next().unwrap().unwrap();
            assert_eq!(&*manifest.path().unwrap(), Path::new("rui-app.json"));
            assert_eq!(manifest.header().mode().unwrap(), 0o644);
            let meta: serde_json::Value = serde_json::from_reader(manifest).unwrap();
            assert_eq!(meta["executable"], expected);
            assert_eq!(meta["version"], "1.2.3-rc.1+build.7");
            assert_eq!(meta["rui_cli_version"], env!("CARGO_PKG_VERSION"));
            assert_eq!(meta["os"], os);
            assert_eq!(meta["arch"], std::env::consts::ARCH);
            assert!(entries.next().is_none());
        }
    }
}
