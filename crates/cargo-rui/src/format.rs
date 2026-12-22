//! Change only horizontal whitespace before the first template token on a line.
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use rui_syntax::{Component, Node};
use std::{ffi::OsString, fs, io, ops::Range, path::Path};

pub fn run(args: &[OsString]) -> io::Result<()> {
    let check = args.first().is_some_and(|arg| arg == "--check");
    let files = &args[usize::from(check)..];
    if files.is_empty()
        || files
            .iter()
            .any(|arg| arg.to_string_lossy().starts_with('-'))
    {
        return Err(io::Error::other(
            "usage: cargo rui fmt [--check] <file.rui>...",
        ));
    }

    // Validate the entire batch before writing even the first file.
    let mut changes = Vec::new();
    for path in files.iter().map(Path::new) {
        let source = fs::read_to_string(path)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
        let output =
            document(&source).map_err(|e| io::Error::other(format!("{}:{e}", path.display())))?;
        proc_macro2::extra::invalidate_current_thread_spans();
        if output != source {
            changes.push((path, output));
        }
    }
    if check && !changes.is_empty() {
        for (path, _) in changes {
            eprintln!("Would format {}", path.display());
        }
        return Err(io::Error::other("templates need formatting"));
    }
    for (path, output) in changes {
        fs::write(path, output)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", path.display())))?;
    }
    Ok(())
}

struct Parsed {
    tokens: TokenStream,
    root: usize,
    texts: Vec<Range<usize>>,
}

impl Parsed {
    fn parse(source: &str) -> Result<Self, String> {
        let component: Component = rui_syntax::parse(source).map_err(|e| {
            let at = e.span().start();
            format!("{}:{}: {e}", at.line, at.column + 1)
        })?;
        let mut texts = Vec::new();
        crate::visit_nodes(&component.root.children, &mut |node| {
            if let Node::Text(text) = node {
                texts.push(text.span().byte_range());
            }
        });
        Ok(Self {
            tokens: source.parse::<TokenStream>().map_err(|e| e.to_string())?,
            root: component.root.tag.span().byte_range().start,
            texts,
        })
    }
}

pub fn document(source: &str) -> Result<String, String> {
    let parsed = Parsed::parse(source)?;
    let output = indent(source, &parsed);
    if output == source {
        return Ok(output);
    }
    // Rui also joins spans to form *unquoted* text. Equal Rust tokens alone
    // would not detect changes to whitespace or comments between those tokens.
    let after = Parsed::parse(&output)?;
    if parsed.tokens.to_string() != after.tokens.to_string()
        || parsed
            .texts
            .iter()
            .map(|r| &source[r.clone()])
            .ne(after.texts.iter().map(|r| &output[r.clone()]))
    {
        return Err(" refusing to change template tokens or text".into());
    }
    Ok(output)
}

fn punct(token: &TokenTree, ch: char) -> bool {
    matches!(token, TokenTree::Punct(p) if p.as_char() == ch)
}

fn indent(source: &str, parsed: &Parsed) -> String {
    // Groups (including Rust expressions) and literals are opaque. Comments
    // have no tokens, so lines beginning with them also remain untouched.
    let tokens: Vec<_> = parsed.tokens.clone().into_iter().collect();
    let root = tokens
        .iter()
        .position(|t| t.span().byte_range().start == parsed.root)
        .unwrap()
        - 1;
    let mut texts = parsed.texts.iter().peekable();
    let mut output = String::with_capacity(source.len());
    let mut copied = 0;
    let mut depth = 0;
    let mut header = false;
    let mut closing = false;
    for (i, token) in tokens.iter().enumerate().skip(root) {
        let start = token.span().byte_range().start;
        while texts.next_if(|r| r.end <= start).is_some() {}
        let mut level = depth;
        if let Some(text) = texts.peek().filter(|r| r.contains(&start)) {
            if start != text.start {
                continue;
            }
        } else if punct(token, '<') {
            header = true;
            closing = punct(&tokens[i + 1], '/');
            if closing {
                depth -= 1;
                level = depth;
            }
        } else if header {
            if punct(token, '>') {
                header = false;
                if !closing && !punct(&tokens[i - 1], '/') {
                    depth += 1;
                }
            } else if !closing && !punct(token, '/') {
                level += 1;
            }
        } else if let TokenTree::Group(group) = token
            && group.delimiter() == Delimiter::Brace
        {
            let mut inner = group.stream().into_iter();
            match (inner.next(), inner.next()) {
                (Some(marker), Some(TokenTree::Ident(_))) if punct(&marker, '#') => depth += 1,
                (Some(marker), Some(TokenTree::Ident(_))) if punct(&marker, '/') => {
                    depth -= 1;
                    level = depth;
                }
                (Some(marker), Some(TokenTree::Ident(name)))
                    if punct(&marker, ':') && name == "else" =>
                {
                    level -= 1
                }
                _ => {}
            }
        }
        let before = source[..start].trim_end_matches([' ', '\t']);
        if (before.is_empty() || before.ends_with('\n'))
            && !source[start..].starts_with("//")
            && !source[start..].starts_with("/*")
        {
            output.push_str(&source[copied..before.len()]);
            output.push_str(&"    ".repeat(level));
            copied = start;
        }
    }
    output.push_str(&source[copied..]);
    output
}
