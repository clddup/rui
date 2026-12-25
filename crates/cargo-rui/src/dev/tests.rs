use super::*;

#[test]
fn live_rejects_stale_package_even_with_identical_bin_and_app() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let manifest = dir.path().join("Cargo.toml");
    fs::write(&manifest, "[package]\nname='old'")?;
    let options = parse(&[
        "--manifest-path".into(),
        manifest.clone().into(),
        "--live".into(),
        "--bin".into(),
        "old".into(),
    ])?;
    let accepted = Manifests::read(&manifest)?;
    let project = accepted.project(&options)?;
    fs::write(&manifest, "[package]\nname='new'")?;
    let next = Manifests::read(&manifest)?.project(&options)?;
    assert_eq!(project.bin, next.bin);
    assert_eq!(project.app, next.app);
    assert_ne!(project.package, next.package);
    assert!(
        live::run(&project, &accepted)
            .unwrap_err()
            .to_string()
            .contains("changed during startup")
    );
    Ok(())
}

#[test]
fn package_script_tracks_absence_replacement_and_disabled_autodetection() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let manifest = root.join("Cargo.toml");
    let mut icon = icon::Watch::default();
    for (config, path) in [
        ("", "build.rs"),
        ("build=true", "build.rs"),
        ("build='./中文 目录/register.rs'", "中文 目录/register.rs"),
    ] {
        fs::write(&manifest, format!("[package]\nname='sample'\n{config}"))?;
        let project = Project::new(manifest.clone(), None, Default::default())?;
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        let absent = project.snapshot(&mut icon)?;
        fs::write(&path, "one")?;
        let first = project.snapshot(&mut icon)?;
        assert!(absent != first);
        let mtime = path.metadata()?.modified()?;
        fs::write(&path, "two")?;
        fs::File::options()
            .write(true)
            .open(&path)?
            .set_modified(mtime)?;
        assert!(first != project.snapshot(&mut icon)?);
        fs::remove_file(path)?;
        assert!(absent == project.snapshot(&mut icon)?);
    }
    fs::write(&manifest, "[package]\nname='sample'\nbuild=false")?;
    let project = Project::new(manifest, None, Default::default())?;
    let before = project.snapshot(&mut icon)?;
    fs::write(root.join("build.rs"), "ignored")?;
    assert!(before == project.snapshot(&mut icon)?);
    Ok(())
}

#[test]
fn build_script_does_not_expand_watch_scope() -> io::Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("package");
    fs::create_dir(&root)?;
    fs::write(dir.path().join("build.rs"), "outside")?;
    let manifest = root.join("Cargo.toml");
    let check = |path: &str| -> io::Result<()> {
        fs::write(
            &manifest,
            format!("[package]\nname='sample'\nbuild='{path}'"),
        )?;
        let project = Project::new(manifest.clone(), None, Default::default())?;
        assert!(matches!(Script::read(&project), Script::Unwatched));
        Ok(())
    };
    check("../build.rs")?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.path(), root.join("linked"))?;
        check("linked/build.rs")?;
    }
    Ok(())
}
