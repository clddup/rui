#[cfg(test)]
mod limits;
mod reads;
mod roots;

use roots::{Roots, methods};
use rui_compiler::Compiler;
use std::{env, fs, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let verbose = env::args().any(|s| s == "--verbose");
    let mut files = Vec::new();
    for app in fs::read_dir(examples)? {
        let src = app?.path().join("src");
        if !src.is_dir() {
            continue;
        }
        for entry in fs::read_dir(src)? {
            let path = entry?.path();
            if path.extension().is_some_and(|v| v == "rui") {
                files.push(path)
            }
        }
    }
    files.sort();
    let compiler = Compiler::default();
    let mut total = [0; 8];
    println!(
        "component,methods,roots_only,single_root,no_root,fallback,read_sites,direct_reads,with_local_summary,existing_text_leaves,compiler_reason"
    );
    for path in files {
        let source = fs::read_to_string(&path)?;
        let c = compiler
            .analyze(&source)
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        if c.state.is_none() {
            continue;
        }
        let (_, plan) = compiler.generate_shared_explained(&c, 0)?;
        let mut counts = [0; 8];
        let all = || methods(&c.before).chain(methods(&c.after));
        let local = roots::Local::new(all());
        for m in all().filter(|m| m.sig.receiver().unwrap().mutability.is_some()) {
            let roots = Roots::analyze(m);
            let expanded = local.expand(roots.clone());
            if expanded.fallback.is_empty() && !expanded.names.is_empty() {
                counts[7] += 1;
            }
            counts[0] += 1;
            if !roots.fallback.is_empty() || !roots.calls.is_empty() {
                counts[4] += 1
            } else if roots.names.is_empty() {
                counts[3] += 1
            } else {
                counts[1] += 1;
                counts[2] += usize::from(roots.names.len() == 1);
            }
            if verbose {
                eprintln!("{}::{} {:?} -> {:?}", c.name, m.sig.ident, roots, expanded);
            }
        }
        [counts[5], counts[6]] = reads::count(&c);
        for (sum, n) in total.iter_mut().zip(counts) {
            *sum += n;
        }
        println!(
            "{},{},{},{}",
            c.name,
            csv(counts),
            plan.automatic_texts,
            plan.reason
        );
    }
    println!("total,{},,", csv(total));
    Ok(())
}

fn csv(counts: [usize; 8]) -> String {
    counts.map(|n| n.to_string()).join(",")
}
