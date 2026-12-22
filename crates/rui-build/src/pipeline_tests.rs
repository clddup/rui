use super::*;
use rui_sourcemap::Document;
use std::time::{Duration, SystemTime};

#[test]
fn failed_batch_reports_multiple_sources_without_partial_publication() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src");
    let out = dir.path().join("out/rui");
    let build = || build_tree(&Compiler::default(), &src, &out, None);
    fs::create_dir_all(src.join("widgets"))?;
    fs::write(src.join("App.rui"), "<text>old</text>")?;
    build()?;
    let snapshot = || {
        ["App.rs", "App.rs.map", "components.generated.rs"].map(|f| fs::read(out.join(f)).unwrap())
    };
    let before = snapshot();
    fs::write(src.join("App.rui"), "<text>new</text>")?;
    fs::write(src.join("widgets/Panel.rui"), "<div typo={2}/>")?;
    fs::write(src.join("Card.rui"), "<text></div>")?;
    let message = build().unwrap_err().to_string();
    let first = message.find("Card.rui:1:9: expected </text>").unwrap();
    let second = message.find("Panel.rui:1:6: unknown attribute").unwrap();
    assert!(first < second);
    assert_eq!(before, snapshot());
    assert!(!out.join("Card.rs").exists());
    fs::write(src.join("widgets/Panel.rui"), "<div/>")?;
    fs::write(src.join("Card.rui"), "<text/>")?;
    build()?;
    assert_ne!(before, snapshot());
    assert!(fs::read_to_string(out.join("App.rs"))?.contains("new"));
    assert!(fs::read_to_string(out.join("components.generated.rs"))?.contains("widgets/Panel.rs"));
    fs::remove_file(src.join("widgets/Panel.rui"))?;
    build()?;
    assert!(!fs::read_to_string(out.join("components.generated.rs"))?.contains("widgets"));
    Ok(())
}

#[test]
fn unchanged_files_keep_their_mtime_and_whitespace_refreshes_only_the_map() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src");
    let out = dir.path().join("out/rui");
    let build = || build_tree(&Compiler::default(), &src, &out, None);
    fs::create_dir_all(&src)?;
    fs::write(src.join("App.rui"), "<Card value={false}/>")?;
    fs::write(src.join("Other.rui"), "<div/>")?;
    build()?;
    let paths = [
        "App.rs.map",
        "App.rs",
        "Other.rs",
        "Other.rs.map",
        "components.generated.rs",
    ]
    .map(|name| out.join(name));
    // Use an old sentinel so the test does not depend on clock resolution.
    let sentinel = SystemTime::UNIX_EPOCH + Duration::from_secs(1_600_000_000);
    for file in &paths {
        fs::File::options()
            .write(true)
            .open(file)?
            .set_modified(sentinel)?;
    }
    let changed = || {
        paths
            .each_ref()
            .map(|path| fs::metadata(path).unwrap().modified().unwrap() != sentinel)
    };
    build()?;
    assert_eq!(changed(), [false; 5]);
    fs::write(src.join("App.rui"), "\n<Card value={false}/>")?;
    assert!(Document::load(&paths[1]).is_err());
    build()?;
    assert_eq!(changed(), [true, false, false, false, false]);
    let offset = fs::read_to_string(&paths[1])?.find("false").unwrap();
    let doc = Document::load(&paths[1])?;
    let pos = doc.locate(offset..offset + 5).unwrap();
    assert_eq!((pos.line, pos.column), (2, 14));
    fs::write(&paths[0], "not a map")?;
    assert!(Document::load(&paths[1]).is_err());
    build()?;
    Document::load(&paths[1])?;
    fs::write(src.join("App.rui"), "<Card value={true}/>")?;
    build()?;
    assert_eq!(changed(), [true, true, false, false, false]);
    Ok(())
}

#[test]
fn nested_components_share_one_sorted_table_and_update_only_the_index() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("src");
    let out = dir.path().join("out");
    fs::create_dir_all(src.join("widgets/nested"))?;
    let source = "<div class={props.theme} style={{ width: props.w }}/>";
    fs::write(src.join("App.rui"), source)?;
    fs::write(src.join("widgets/nested/Card.rui"), source)?;
    fs::write(src.join("Fixed.rui"), "<div/>")?;
    let mut compiler = Compiler::default();
    compiler.utility("z-pane", "crate::pane").unwrap();
    compiler.class("a-frame", "p-2").unwrap();
    build_tree(&compiler, &src, &out, None)?;
    let read = |name| fs::read_to_string(out.join(name));
    let index = read("components.generated.rs")?;
    assert_eq!(index.matches("static __RUI_UTILITIES").count(), 1);
    assert!(index.find("a-frame").unwrap() < index.find("z-pane").unwrap());
    assert!(!read("Fixed.rs")?.contains("__RUI_UTILITIES"));
    let card = read("widgets/nested/Card.rs")?;
    assert!(card.contains("use super::super::super::__RUI_UTILITIES;"));
    assert!(read("App.rs")?.contains("use super::__RUI_UTILITIES;"));
    assert!(!card.contains("z-pane"));
    let doc = Document::load(&out.join("widgets/nested/Card.rs"))?;
    for (generated, original) in [("inline(", "width"), ("props.w", "props.w")] {
        let at = card.find(generated).unwrap();
        let pos = doc.locate(at..at + 1).unwrap();
        assert_eq!(pos.column, source.find(original).unwrap() + 1);
    }
    compiler.class("another", "flex").unwrap();
    build_tree(&compiler, &src, &out, None)?;
    assert_eq!(card, read("widgets/nested/Card.rs")?);
    assert!(read("components.generated.rs")?.contains("another"));

    fs::remove_file(src.join("widgets/nested/Card.rui"))?;
    fs::write(src.join("App.rui"), "<div/>")?;
    build_tree(&compiler, &src, &out, None)?;
    assert!(!read("components.generated.rs")?.contains("__RUI_UTILITIES"));
    Ok(())
}
