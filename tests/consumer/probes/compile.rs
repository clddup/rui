//! Instrument only private copies of the final Rust. The hot path under
//! test still uses the ordinary compiler, callbacks and GPUI renderer.
use std::{env, fs, path::PathBuf};
use syn::{Expr, Item, parse_quote, visit_mut::VisitMut};

struct Probe;
impl VisitMut for Probe {
    fn visit_expr_mut(&mut self, expr: &mut Expr) {
        syn::visit_mut::visit_expr_mut(self, expr);
        let Expr::Call(call) = expr else { return };
        let Expr::Path(path) = call.func.as_ref() else {
            return;
        };
        let mut segments = path.path.segments.iter().map(|s| &s.ident);
        if !segments.next().is_some_and(|s| s == "rui")
            || !segments.next().is_some_and(|s| s == "__private")
        {
            return;
        }
        if let Some(name) = segments.next() {
            if name == "bind" {
                *expr = parse_quote!(crate::probe::capture(#expr));
            } else if name == "text" && !matches!(call.args.first(), Some(Expr::Lit(_))) {
                // Only the non-optimized control constructs these text values
                // inline. Optimized values come from actual Leaf::render.
                *call.func = parse_quote!(crate::probe::inline);
            }
        }
    }
}

pub fn generate(mut compiler: rui_build::Compiler) -> Result<(), Box<dyn std::error::Error>> {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let default = syn::parse_file(&fs::read_to_string(out.join("rui/AutoReadout.rs"))?)?;
    compiler.automatic_bindings(false);
    let plain = compiler.compile(&fs::read_to_string("src/AutoReadout.rui")?)?;
    for (name, mut file) in [("automatic", default), ("plain", plain)] {
        for item in &mut file.items {
            if let Item::Fn(f) = item
                && f.sig.ident == "render"
            {
                Probe.visit_block_mut(&mut f.block);
                f.block
                    .stmts
                    .insert(0, parse_quote!(crate::probe::begin();));
            }
        }
        fs::write(out.join(format!("{name}.rs")), prettyplease::unparse(&file))?;
    }
    Ok(())
}
