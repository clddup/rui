fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut compiler = rui_build::Compiler::default();
    compiler.utility("pointer", "crate::pointer")?;
    compiler.register(
        "copy",
        rui_build::ElementSpec::new("crate::copy")
            .styled()
            .children()
            .text("value", true)
            .text("label", true)
            .event("on_copy", true),
    )?;
    rui_build::build_with(&compiler)?;
    Ok(())
}
