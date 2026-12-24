//! Cargo subcommands for Rui applications and single-file components.
#[cfg(target_os = "macos")]
mod bundle;
mod dev;
mod format;
#[cfg(target_os = "macos")]
mod icon;
mod lsp;
mod new;
mod project;
use rui_sourcemap::Document;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    env,
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, ExitCode, Stdio},
};

const USAGE: &str = "Usage: cargo rui new <directory> [--rui-path <Rui source>]
       cargo rui check [--explain] [cargo check options]
       cargo rui fmt [--check] <file.rui>...
       cargo rui dev [--manifest-path Cargo.toml] [--bin name] [--restart | --live]
       cargo rui bundle [--manifest-path Cargo.toml] [--bin name] [--out-dir dir] (macOS)
                        [--name display-name] [--identifier org.example.app] [--icon path/to/icon.png]
       cargo rui lsp

Create or check an app, indent templates, or serve the Language Server Protocol on stdio.
new uses the matching Git tag (local sources in the SDK). Use --rui-path to select a checkout.";

fn main() -> io::Result<ExitCode> {
    let mut args = env::args_os().skip(1).peekable();
    // Cargo repeats the subcommand as argv[1]. Also accept direct invocation.
    if args.peek().is_some_and(|a| a == "rui") {
        args.next();
    }
    match args.next().as_deref().and_then(|arg| arg.to_str()) {
        Some("check") => (),
        Some(command @ ("new" | "fmt" | "lsp" | "dev" | "bundle")) => {
            let options: Vec<_> = args.collect();
            if matches!(&options[..], [flag] if flag == "--help" || flag == "-h") {
                println!("{USAGE}");
                return Ok(ExitCode::SUCCESS);
            }
            let result = match command {
                "new" => new::run(&options),
                "dev" => dev::run(&options),
                #[cfg(target_os = "macos")]
                "bundle" => bundle::run(&options),
                #[cfg(not(target_os = "macos"))]
                "bundle" => Err(io::Error::other("bundle currently requires macOS")),
                "fmt" => format::run(&options),
                "lsp" if options.is_empty() => return lsp::run(),
                _ => {
                    eprintln!("{USAGE}");
                    return Ok(ExitCode::from(2));
                }
            };
            if let Err(error) = result {
                eprintln!("cargo rui {command}: {error}");
                return Ok(ExitCode::FAILURE);
            }
            return Ok(ExitCode::SUCCESS);
        }
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(ExitCode::SUCCESS);
        }
        _ => {
            eprintln!("{USAGE}");
            return Ok(ExitCode::from(2));
        }
    }
    let mut options: Vec<_> = args.collect();
    let mut cargo = Command::new(env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    if let Some(index) = options.iter().position(|v| v == "--explain") {
        options.remove(index);
        // Change the input on every invocation so Cargo runs the real project's
        // build script, including third-party registrations, even on warm builds.
        let nonce = tempfile::tempdir()?;
        cargo.env("RUI_EXPLAIN", nonce.path());
    }
    if options
        .iter()
        .any(|v| v == "--message-format" || v.to_string_lossy().starts_with("--message-format="))
    {
        eprintln!("cargo rui check manages --message-format; use cargo check for raw JSON");
        return Ok(ExitCode::from(2));
    }
    let mut child = cargo
        .args(["check", "--message-format=json"])
        .args(options)
        .stdout(Stdio::piped())
        .spawn()?;
    let mut diagnostics = Diagnostics::default();
    let messages = BufReader::new(child.stdout.take().unwrap());
    for line in messages.lines() {
        let line = line?;
        match serde_json::from_str::<Value>(&line) {
            Ok(event) if event["reason"] == "compiler-message" => {
                let message = &event["message"];
                for note in diagnostics.notes(message) {
                    eprintln!("{note}");
                }
                // Keep rustc's labels, macro trace, fix suggestions and unmapped spans intact.
                if let Some(rendered) = message["rendered"].as_str() {
                    eprint!("{rendered}");
                } else {
                    eprintln!("{message}");
                }
            }
            Ok(event) if event["reason"].is_string() => (),
            _ => println!("{line}"),
        }
    }
    let status = child.wait()?;
    Ok(ExitCode::from(
        status
            .code()
            .and_then(|c| u8::try_from(c).ok())
            .unwrap_or(1),
    ))
}

// Keep template text and symbols in source order, including both branches.
fn visit_nodes(nodes: &[rui_syntax::Node], visit: &mut impl FnMut(&rui_syntax::Node)) {
    use rui_syntax::Node;
    for node in nodes {
        visit(node);
        match node {
            Node::Element(element) => visit_nodes(&element.children, visit),
            Node::If { yes, no, .. } => {
                visit_nodes(yes, visit);
                visit_nodes(no, visit);
            }
            Node::Presence { body, .. } | Node::Provide { body, .. } | Node::Each { body, .. } => {
                visit_nodes(body, visit)
            }
            Node::Text(_) | Node::Expression(_) => {}
        }
    }
}

#[derive(Default)]
struct Diagnostics {
    documents: HashMap<PathBuf, Option<Document>>,
}

impl Diagnostics {
    fn notes(&mut self, diagnostic: &Value) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut notes = Vec::new();
        visit(diagnostic, &mut |span| {
            let Some((file, range)) = span_range(span) else {
                return;
            };
            let Some(document) = self
                .documents
                .entry(file.to_owned())
                .or_insert_with(|| Document::load(file).ok())
            else {
                return;
            };
            let Some(at) = document.locate(range) else {
                return;
            };
            if seen.insert((at.path.to_owned(), at.line, at.column)) {
                let label = span["label"].as_str().unwrap_or_default();
                notes.push(format!(
                    "  --> {}:{}:{} {label}\n   | {}",
                    at.path.display(),
                    at.line,
                    at.column,
                    at.excerpt
                ));
            }
        });
        notes
    }
}

fn span_range(span: &Value) -> Option<(&Path, std::ops::Range<usize>)> {
    let file = Path::new(span["file_name"].as_str()?);
    if file.extension()? != "rs" || !file.ancestors().any(|dir| dir.ends_with("out/rui")) {
        return None;
    }
    let start = usize::try_from(span["byte_start"].as_u64()?).ok()?;
    let end = usize::try_from(span["byte_end"].as_u64()?).ok()?;
    Some((file, start..end))
}

fn visit(diagnostic: &Value, emit: &mut impl FnMut(&Value)) {
    if let Some(spans) = diagnostic["spans"].as_array() {
        for primary in [true, false] {
            for span in spans
                .iter()
                .filter(|s| s["is_primary"].as_bool().unwrap_or(false) == primary)
            {
                let mut current = span;
                while current.is_object() {
                    emit(current);
                    current = &current["expansion"]["span"];
                }
            }
        }
    }
    if let Some(children) = diagnostic["children"].as_array() {
        for child in children {
            visit(child, emit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn primary_location_precedes_secondary_expansion_and_notes() {
        let message = json!({"spans": [
            {"byte_start": 2, "is_primary": false, "expansion": {"span": {"byte_start": 3}}},
            {"byte_start": 1, "is_primary": true}
        ], "children": [{"spans": [{"byte_start": 4}]}]});
        let mut order = Vec::new();
        visit(&message, &mut |span| {
            order.push(span["byte_start"].as_u64().unwrap())
        });
        assert_eq!(order, [1, 2, 3, 4]);
    }

    #[test]
    fn ordinary_rust_input_and_missing_maps_do_not_create_notes() {
        let message = json!({"spans": [
            {"file_name": "src/main.rs", "byte_start": 0, "byte_end": 5},
            {"file_name": "target/test/out/rui/widgets/Missing.rs", "byte_start": 1, "byte_end": 4}
        ]});
        let mut diagnostics = Diagnostics::default();
        assert!(diagnostics.notes(&message).is_empty());
        assert_eq!(diagnostics.documents.len(), 1);
    }
}
