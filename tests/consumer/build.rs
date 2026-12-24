#[cfg(feature = "binding-probe")]
#[path = "probes/compile.rs"]
mod probe;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut compiler = rui_build::Compiler::default();
    compiler.register(
        "editor",
        rui_build::ElementSpec::new("crate::widgets::Editor")
            .text("value", true)
            .event("on_value_changed", true)
            .event("on_accept", true),
    )?;
    compiler.register(
        "action",
        rui_build::ElementSpec::new("::widget_lib::Action")
            .children()
            .event("on_click", false),
    )?;
    compiler.register_all(widget_contract::controls!(
        rui_build::control_specs,
        "::widget_lib"
    ))?;
    compiler.utility("step-frame", "::widget_lib::FRAME")?;
    compiler.class("field-frame", "w-[200px] h-[40px]")?;
    rui_build::build_with(&compiler)?;
    #[cfg(feature = "binding-probe")]
    probe::generate(compiler)?;
    Ok(())
}
