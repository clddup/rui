fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut compiler = rui_build::Compiler::default();
    compiler.utility("kit-control", "crate::theme::control")?;
    for (module, names) in [
        (
            "actions",
            &[
                "frame",
                "activity",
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
        ("forms", &["field", "invalid", "inert"]),
        ("theme", &["panel", "ink", "muted", "error"]),
    ] {
        for name in names {
            let class = name.replace('_', "-");
            compiler.utility(&format!("kit-{class}"), &format!("crate::{module}::{name}"))?;
        }
    }
    rui_build::build_with(&compiler)?;
    Ok(())
}
