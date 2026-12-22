fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut compiler = rui_build::Compiler::default();
    compiler.utility("kit-control", "crate::theme::control")?;
    compiler.utility("kit-disabled-outline", "crate::actions::disabled_outline")?;
    compiler.utility("kit-danger-outline", "crate::actions::danger_outline")?;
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
                "outline",
            ][..],
        ),
        ("forms", &["field", "invalid", "inert"]),
        ("theme", &["panel", "ink", "muted", "error"]),
    ] {
        for name in names {
            compiler.utility(&format!("kit-{name}"), &format!("crate::{module}::{name}"))?;
        }
    }
    rui_build::build_with(&compiler)?;
    Ok(())
}
