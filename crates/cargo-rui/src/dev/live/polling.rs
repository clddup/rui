//! Run with `cargo test --release -p cargo-rui poll_cost -- --ignored --nocapture`.
use super::*;
use std::time::Instant;

fn sample<T: PartialEq>(label: &str, read: impl Fn() -> io::Result<T>) -> io::Result<()> {
    let previous = read()?;
    let mut micros = Vec::new();
    for i in 0..105 {
        let start = Instant::now();
        assert!(read()? == previous);
        if i >= 5 {
            micros.push(start.elapsed().as_secs_f64() * 1e6);
        }
    }
    micros.sort_by(f64::total_cmp);
    println!(
        "{label}: median {:.1} us, P95 {:.1} us ({:.2}% of 300 ms)",
        (micros[49] + micros[50]) / 2.,
        micros[94],
        micros[94] / 3000.
    );
    Ok(())
}

#[test]
#[ignore = "release-only local filesystem measurement"]
fn poll_cost() -> io::Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    fs::create_dir_all(root.join("src/assets"))?;
    fs::write(root.join("Cargo.toml"), "[package]\nname='fixture'")?;
    for i in 0..1000 {
        fs::write(
            root.join(format!("src/Item{i}.rui")),
            format!("fn Item{i}() -> View {{ return (<div>行 {i}</div>); }}"),
        )?;
    }
    for i in 0..100 {
        fs::write(
            root.join(format!("src/assets/{i}.svg")),
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><circle cx="2" cy="2" r="1"/></svg>"#,
        )?;
    }
    for (name, dir) in [
        ("workbench", Path::new("../../examples/workbench")),
        ("1000+100", root),
    ] {
        let project = Project::new(Some(dir.join("Cargo.toml")), None)?;
        sample(&format!("{name} dev"), || project.snapshot())?;
        sample(&format!("{name} live"), || Sources::read(&project, true))?;
    }
    Ok(())
}
