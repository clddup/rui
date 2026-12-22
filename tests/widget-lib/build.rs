fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut compiler = rui_build::Compiler::default();
    compiler.register_all(widget_contract::controls!(
        rui_build::control_specs,
        "crate"
    ))?;
    compiler.class("step-frame", "w-[90px] h-[40px]")?;
    rui_build::build_with(&compiler)?;
    Ok(())
}
