//! Experimental lowering for a closed, audited fixture. No framework changes.
use quote::{format_ident, quote};
use rui_compiler::{Compiler, ir::*};
use std::{env, fs, path::PathBuf};
mod lowering;
use lowering::{height, project};

fn main() {
    println!("cargo:rerun-if-changed=lowering.rs");
    let compiler = Compiler::default();
    let source = |name: &str| {
        let path = format!("src/{name}.rui");
        println!("cargo:rerun-if-changed={path}");
        fs::read_to_string(path).unwrap()
    };
    let controls = compiler.compile(&source("Controls")).unwrap();
    let dashboard = source("Dashboard");
    let rows = source("Rows");
    let mut modules = vec![];
    for (name, select, keep) in [
        ("plain", false, false),
        ("select", true, false),
        ("keep", false, true),
        ("both", true, true),
    ] {
        let mut page = compiler.analyze(&dashboard).unwrap();
        let mut child = compiler.analyze(&rows).unwrap();
        if select {
            project(&mut page).expect("unsupported dashboard input");
        }
        if keep {
            let h = height(&child).expect("unsupported row layout");
            child.retained_height = Some(RetainedHeight::Pixels(h));
        }
        let page = compiler.generate(&page).unwrap();
        let child = compiler.generate(&child).unwrap();
        let id = format_ident!("{name}");
        modules.push(quote!(
            mod #id {
                #[allow(non_snake_case)] pub mod Dashboard { #page }
                #[allow(non_snake_case)] mod Rows { #child }
            }
        ));
    }
    let out = quote!(#[allow(non_snake_case)] mod Controls {#controls} #(#modules)*);
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("windows.rs"),
        out.to_string(),
    )
    .unwrap();
}
