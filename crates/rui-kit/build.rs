fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut compiler = rui_build::Compiler::default();
    compiler.appearance("kit-control", "crate::theme::metrics")?;
    for (module, names) in [
        (
            "actions",
            &[
                "frame",
                "concealed",
                "default",
                "primary",
                "secondary",
                "quiet",
                "ghost",
                "link",
                "text",
                "danger",
                "disabled",
                "faded_frame",
                "faded_primary",
                "faded_secondary",
                "faded_danger",
                "faded_quiet",
                "disabled_outline",
                "danger_outline",
                "outline",
            ][..],
        ),
        ("overlay", &["option", "selected"]),
        ("forms", &["field", "invalid", "inert"]),
        ("theme", &["panel", "ink", "muted", "error"]),
    ] {
        for name in names {
            let class = name.replace('_', "-");
            compiler.appearance(&format!("kit-{class}"), &format!("crate::{module}::{name}"))?;
        }
    }
    rui_build::build_with(&compiler)?;
    Ok(())
}
