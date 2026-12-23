//! One small, single-writer document with a stale snapshot check.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::NamedTempFile;

pub const CAPACITY: usize = 200;
const MAX_BYTES: u64 = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Note {
    #[serde(skip)]
    pub id: usize,
    pub title: String,
    pub body: String,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Document {
    pub snippets: Vec<Note>,
}

// Serde accepts positional arrays for structs. Require JSON objects at both
// levels, and keep the original bytes so duplicate fields are not collapsed.
fn object<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> io::Result<T> {
    if !bytes.trim_ascii_start().starts_with(b"{") {
        return Err(invalid("文档和每条片段都必须是 JSON 对象"));
    }
    Ok(serde_json::from_slice(bytes)?)
}

fn check_capacity(count: usize) -> io::Result<()> {
    if count > CAPACITY {
        return Err(invalid("文件超过 200 条记录"));
    }
    Ok(())
}

impl Document {
    fn parse(bytes: &[u8]) -> io::Result<Self> {
        // Missing means legacy; an explicit null is not a version.
        fn version<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<u32>, D::Error> {
            u32::deserialize(d).map(Some)
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Records<'a> {
            #[serde(default, deserialize_with = "version")]
            version: Option<u32>,
            #[serde(borrow)]
            snippets: Vec<&'a serde_json::value::RawValue>,
        }
        let records: Records<'_> = object(bytes)?;
        check_capacity(records.snippets.len())?;
        let snippets = records
            .snippets
            .into_iter()
            .map(|raw| object(raw.get().as_bytes()))
            .collect::<io::Result<_>>()?;
        let document = Self { snippets };
        match records.version {
            None if document.needs_v2() => Err(invalid("旧格式片段内容必须是单行，不允许制表符")),
            None | Some(2) => Ok(document),
            Some(_) => Err(invalid("无法识别的片段文件版本")),
        }
    }

    fn needs_v2(&self) -> bool {
        self.snippets.iter().any(|n| n.body.contains(['\n', '\t']))
    }

    fn encode(&self) -> io::Result<Vec<u8>> {
        #[derive(Serialize)]
        struct Records<'a> {
            #[serde(skip_serializing_if = "Option::is_none")]
            version: Option<u32>,
            snippets: &'a [Note],
        }
        self.validate()?;
        Ok(serde_json::to_vec(&Records {
            version: self.needs_v2().then_some(2),
            snippets: &self.snippets,
        })?)
    }

    fn validate(&self) -> io::Result<()> {
        check_capacity(self.snippets.len())?;
        for note in &self.snippets {
            if note.title.contains(['\r', '\n', '\t']) || note.body.contains('\r') {
                return Err(invalid("标题必须是单行且不含制表符，正文请使用 LF 换行"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct File {
    path: PathBuf,
    original: Option<Arc<[u8]>>,
    pub saved: Arc<Document>,
}

impl File {
    pub fn open(path: PathBuf) -> io::Result<Self> {
        let original = read(&path)?;
        let mut document = match &original {
            Some(bytes) => Document::parse(bytes)?,
            None => Document::default(),
        };
        document.validate()?;
        for (id, note) in document.snippets.iter_mut().enumerate() {
            note.id = id;
        }
        Ok(Self {
            path,
            original,
            saved: Arc::new(document),
        })
    }

    pub fn open_existing(path: PathBuf) -> io::Result<Self> {
        let file = Self::open(path)?;
        if file.original.is_none() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "所选文件不存在"));
        }
        Ok(file)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn save(self, snapshot: Arc<Document>) -> io::Result<Self> {
        Self::write(self.path, self.original, snapshot)
    }

    pub fn save_as(path: PathBuf, snapshot: Arc<Document>) -> io::Result<Self> {
        // Never adopt the target's bytes as a baseline, even if it already exists.
        Self::write(path, None, snapshot)
    }

    fn write(
        path: PathBuf,
        original: Option<Arc<[u8]>>,
        snapshot: Arc<Document>,
    ) -> io::Result<Self> {
        let bytes = snapshot.encode()?;
        check_size(bytes.len())?;
        let parent = path.parent().ok_or_else(|| invalid("请指定文件名"))?;
        let mut temp = NamedTempFile::new_in(parent)?;
        temp.write_all(&bytes)?;
        temp.as_file().sync_all()?;
        if original.is_some() {
            if read(&path)? != original {
                return Err(io::Error::other("文件已被外部修改，请重新打开"));
            }
            temp.persist(&path)?;
        } else {
            temp.persist_noclobber(&path)?;
        }
        Ok(Self {
            path,
            original: Some(bytes.into()),
            saved: snapshot,
        })
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn check_size(size: usize) -> io::Result<()> {
    if size as u64 > MAX_BYTES {
        return Err(invalid("文件不能超过 1 MiB"));
    }
    Ok(())
}

fn read(path: &Path) -> io::Result<Option<Arc<[u8]>>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => (),
        Ok(_) => return Err(invalid("仅支持普通文件")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    check_size(bytes.len())?;
    Ok(Some(bytes.into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compact_file_at_the_limit_allows_an_equal_size_edit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("full.json");
        let mut data = Document {
            snippets: vec![Note {
                id: 0,
                title: "A".into(),
                body: String::new(),
            }],
        };
        let overhead = data.encode().unwrap().len();
        data.snippets[0].body = "x".repeat(MAX_BYTES as usize - overhead);
        fs::write(&path, data.encode().unwrap()).unwrap();
        let file = File::open(path.clone()).unwrap();
        data.snippets[0].title = "B".into();
        let file = file.save(Arc::new(data.clone())).unwrap();
        data.snippets[0].body.push('x');
        assert!(file.save(Arc::new(data)).is_err());
        assert_eq!(fs::metadata(&path).unwrap().len(), MAX_BYTES);
        assert_eq!(File::open(path).unwrap().saved.snippets[0].title, "B");
    }

    #[test]
    fn rejects_unknown_or_lossy_documents_without_rewriting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        fs::write(&path, " \r\n{\"snippets\":[]}").unwrap();
        assert!(File::open(path.clone()).unwrap().saved.snippets.is_empty());
        for data in [
            "{",
            "[[]]",
            r#"{"snippets":[["title","body"]]}"#,
            r#"{"snippets":[{"title":"a","title":"b","body":"c"}]}"#,
            r#"{"snippets":[],"other":true}"#,
            r#"{"version":null,"snippets":[]}"#,
            r#"{"version":3,"snippets":[]}"#,
            r#"{"version":2,"version":2,"snippets":[]}"#,
            r#"{"version":2,"snippets":[{"title":"a","body":"x\ry"}]}"#,
            r#"{"version":2,"snippets":[{"title":"a\nb","body":"x"}]}"#,
            r#"{"snippets":[{"title":"a","body":"two\nlines"}]}"#,
            r#"{"snippets":[{"title":"a","body":"b","metadata":0}]}"#,
        ] {
            fs::write(&path, data).unwrap();
            assert!(File::open(path.clone()).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), data);
        }
        fs::write(&path, vec![b' '; MAX_BYTES as usize + 1]).unwrap();
        assert!(File::open(path).is_err());
    }

    #[test]
    fn picker_requires_an_existing_valid_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("picked.json");
        assert_eq!(
            File::open_existing(path.clone()).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(!path.exists());
        assert!(File::open_existing(dir.path().into()).is_err());
        fs::write(&path, r#"{"snippets":[],"version":3}"#).unwrap();
        assert!(File::open_existing(path.clone()).is_err());
        fs::write(&path, r#"{"snippets":[]}"#).unwrap();
        assert!(File::open_existing(path).unwrap().saved.snippets.is_empty());
    }

    #[test]
    fn save_as_never_replaces_a_target_and_tracks_the_new_baseline() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("copy.json");
        let snapshot = Arc::new(Document {
            snippets: vec![Note {
                id: 0,
                title: "copy".into(),
                body: "two\nlines".into(),
            }],
        });
        let copy = File::save_as(path.clone(), snapshot.clone()).unwrap();
        assert_eq!(copy.path(), path);
        assert_eq!(copy.saved, snapshot);
        for data in [snapshot.clone(), Arc::default()] {
            let error = File::save_as(path.clone(), data).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        }
        assert_eq!(File::open_existing(path.clone()).unwrap().saved, snapshot);
        copy.save(Arc::default()).unwrap();
        assert!(File::open_existing(path).unwrap().saved.snippets.is_empty());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn stale_saves_and_failed_creates_leave_no_debris() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.json");
        let new = File::open(path.clone()).unwrap();
        let existing = new.clone().save(Arc::default()).unwrap();
        fs::write(&path, "external").unwrap();
        for file in [new, existing] {
            assert!(file.save(Arc::default()).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), "external");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
