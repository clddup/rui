include!("store.rs");

fn measure_actions(
    cx: &mut HeadlessAppContext,
    w: AnyWindowHandle,
    model: &dyn Model,
    capture: impl Fn(&mut HeadlessAppContext, &str) -> Result<()>,
    dir: &std::path::Path,
) -> Result<()> {
    use std::fmt::Write;
    let mut samples = String::new();
    assert_eq!(model.count(), 10000);
    assert_eq!(model.position("R-00001"), 0);
    for trial in 0..44 {
        for (phase, back) in [("filter", "reset"), ("sort", "reset"), ("edit", "undo")] {
            for op in [phase, back] {
                range_probe::take();
                let start = Instant::now();
                let count = model.change(op);
                let mutation = start.elapsed().as_nanos();
                cx.update_window(w, |_, win, _| win.refresh())?;
                cx.run_until_parked();
                let total = start.elapsed().as_nanos();
                let stats = range_probe::take();
                assert_eq!((stats.ranges, stats.start, stats.end), (1, 0, 16), "{op}");
                assert_eq!(count, if op == "filter" { 3334 } else { 10000 });
                assert_eq!(model.count(), count);
                if trial == 0 || trial == 43 {
                    eprintln!("signature {op} {}", model.signature());
                    if trial == 0 && op == phase {
                        capture(cx, phase)?;
                    }
                }
                if trial >= 4 && op == phase {
                    writeln!(samples, "{phase},{trial},{mutation},{total}")?;
                }
            }
        }
    }
    capture(cx, "restored")?;
    std::fs::write(dir.join("actions.csv"), samples)?;
    Ok(())
}
