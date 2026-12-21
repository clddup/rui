#[path = "src/colors.rs"]
mod colors;
mod compiler;

use std::{collections::BTreeMap, env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=compiler.rs");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let mut modules = BTreeMap::new();
    for entry in fs::read_dir("src").unwrap() {
        let path = entry.unwrap().path();
        if !path.is_file() || path.extension().is_none_or(|ext| ext != "rsx") {
            continue;
        }
        let name = path.file_stem().unwrap().to_str().unwrap().to_lowercase();
        if syn::parse_str::<syn::Ident>(&name).is_err() || name.starts_with("r#") {
            panic!("{}: invalid Rust module name: {name}", path.display());
        }
        if let Some(previous) = modules.insert(name, path.clone()) {
            panic!(
                "duplicate module: {} and {}",
                previous.display(),
                path.display()
            );
        }
    }
    let mut index = String::new();
    for (name, path) in modules {
        let input = fs::read_to_string(&path).unwrap();
        let rust = compiler::compile(&input).unwrap_or_else(|err| {
            let pos = err.span().start();
            panic!("{}:{}:{}: {err}", path.display(), pos.line, pos.column + 1)
        });
        let file = syn::parse2(rust).expect("invalid generated Rust");
        fs::write(out.join(format!("{name}.rs")), prettyplease::unparse(&file)).unwrap();
        index.push_str(&format!("mod {name} {{ include!(\"{name}.rs\"); }}\n"));
    }
    // rust-analyzer indexes generated Rust sources by their .rs extension.
    fs::write(out.join("rsx_modules.generated.rs"), index).unwrap();
}
