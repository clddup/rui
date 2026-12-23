#[path = "compiler/bindings.rs"]
mod bindings;
use std::{env, fs, io, path::PathBuf, process::Command};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for input in ["src", "compiler", "tsconfig.json", "package-lock.json"] {
        println!("cargo:rerun-if-changed={input}");
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    bindings::generate(&out);
    if !Command::new("node")
        .arg("compiler/tsx.mjs")
        .arg(&out)
        .status()?
        .success()
    {
        return Err(io::Error::other("TSX compilation failed (run npm ci first)").into());
    }

    // Reuse the component ABI, class validator and Rust code generation. No
    // application .rui source or JS renderer is needed at run time.
    let layout = fs::read_to_string(out.join("layout.txt"))?;
    let source = r#"
        use rui_kit::Button;

        struct State { script: Result<crate::bridge::Script, String> }
        impl Default for State {
            fn default() -> Self { Self { script: crate::bridge::Script::open() } }
        }
        impl State {
            fn click(&mut self, id: usize) {
                if let Ok(vm) = &mut self.script && let Err(error) = vm.dispatch(id) {
                    self.script = Err(error);
                }
            }
        }
        fn App() -> View {
            return (
                <div class="size-full">
                    {#if let Ok(vm) = &state.script}
                        __LAYOUT__
                    {:else}
                        <text>{state.script.as_ref().err().unwrap()}</text>
                    {/if}
                </div>
            );
        }
    "#
    .replace("__LAYOUT__", &layout);
    let module = rui_compiler::Compiler::default().compile(&source)?;
    fs::write(out.join("app.rs"), prettyplease::unparse(&module))?;
    if env::var_os("CARGO_FEATURE_COMPARISON").is_some() {
        println!("cargo:rerun-if-changed=compare/Native.rui");
        let native = fs::read_to_string("compare/Native.rui")?;
        let module = rui_compiler::Compiler::default().compile(&native)?;
        fs::write(out.join("native.rs"), prettyplease::unparse(&module))?;
    }
    if env::var_os("CARGO_FEATURE_DESKTOP").is_some() {
        println!("cargo:rerun-if-changed=desktop");
        if !Command::new("node")
            .arg("compiler/live.mjs")
            .arg(&out)
            .status()?
            .success()
        {
            return Err(io::Error::other("desktop TSX compilation failed").into());
        }
        let source = r#"
            use rui_kit::Button;
            use crate::{label as NativeLabel, records as Records};
            #[derive(Clone)]
            pub struct Props { __CALLBACKS__ pub model: std::rc::Rc<crate::Bindings> }
            fn App() -> View { return (__LAYOUT__); }
        "#
        .replace("__CALLBACKS__", &fs::read_to_string(out.join("props.txt"))?)
        .replace("__LAYOUT__", &fs::read_to_string(out.join("monitor.txt"))?);
        let module = rui_compiler::Compiler::default().compile(&source)?;
        fs::write(out.join("monitor.rs"), prettyplease::unparse(&module))?;
    }
    if env::var_os("CARGO_FEATURE_SCROLL_PROBE").is_some() {
        println!("cargo:rerun-if-changed=compare/scroll");
        println!("cargo:rerun-if-changed=compare/records");
        if !Command::new("node")
            .arg("compare/scroll/compiler.mjs")
            .arg(&out)
            .status()?
            .success()
        {
            return Err(io::Error::other("scroll fixture compilation failed").into());
        }
        let template = fs::read_to_string("compare/scroll/script.txt")?
            .replace("__LAYOUT__", &fs::read_to_string(out.join("scroll.txt"))?);
        for (name, source) in [
            ("scroll_script.rs", template),
            (
                "scroll_native.rs",
                fs::read_to_string("compare/scroll/Native.rui")?,
            ),
        ] {
            let module = rui_compiler::Compiler::default().compile(&source)?;
            fs::write(out.join(name), prettyplease::unparse(&module))?;
        }
    }
    Ok(())
}
