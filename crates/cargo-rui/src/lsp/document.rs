use super::workspace::{Workspace, local_path};
use proc_macro2::{Delimiter, Group, TokenStream, TokenTree};
use rui_syntax::Component;
use serde_json::{Value, json};
use std::ops::Range;
use syn::{Ident, ImplItem, Item};

pub(super) fn parse(uri: &str, source: &str) -> syn::Result<Component> {
    let component = checked(uri, rui_syntax::parse(source)?)?;
    rui_compiler::validate_component(&component)?;
    Ok(component)
}

fn checked(uri: &str, component: Component) -> syn::Result<Component> {
    if let Some(path) = local_path(uri)
        && let Some(name) = path.file_stem().and_then(|stem| stem.to_str())
    {
        rui_syntax::check_name(&component.name, name)?;
    }
    Ok(component)
}

fn check_directory(uri: &str, component: &Component, workspace: &Workspace) -> syn::Result<()> {
    let Some(path) = local_path(uri) else {
        return Ok(());
    };
    let mut roots = path
        .ancestors()
        .skip(1)
        .filter(|p| p.file_name().is_some_and(|s| s == "src"));
    let Some(nearest) = roots.next() else {
        return Ok(());
    };
    // Only ambiguous paths need manifest resolution. Never probe outside
    // authorized workspace roots. For virtual files inspect from the first src.
    let root = if let Some(outermost) = roots.last() {
        workspace
            .package_src(&path)
            .unwrap_or_else(|| outermost.to_owned())
    } else {
        nearest.to_owned()
    };
    if let Some(dir) = path
        .ancestors()
        .skip(1)
        .take_while(|d| *d != root)
        .find(|dir| {
            !dir.file_name()
                .and_then(|s| s.to_str())
                .is_some_and(rui_syntax::valid_module_name)
        })
    {
        return Err(syn::Error::new(
            component.name.span(),
            format!("{}: invalid Rust module name", dir.display()),
        ));
    }
    Ok(())
}

// Keep both sides of the cursor in one token stream. Only substitute the
// template group, preserving spans even for module items after the function.
// The normal component parser still validates the signature, locals and return.
pub(super) fn outline(uri: &str, source: &str) -> Option<(Component, Vec<TokenTree>)> {
    let stream: TokenStream = source
        .parse()
        .or_else(|_| {
            // At EOF the user may not have closed the return or the function yet.
            format!("{source}\n);}}").parse()
        })
        .ok()?;
    let mut tokens: Vec<_> = stream.into_iter().collect();
    for i in 3..tokens.len() {
        if !matches!(&tokens[i-3..i], [TokenTree::Punct(dash), TokenTree::Punct(gt), TokenTree::Ident(name)]
            if dash.as_char() == '-' && gt.as_char() == '>' && name == "View")
        {
            continue;
        }
        let TokenTree::Group(body) = &tokens[i] else {
            continue;
        };
        if body.delimiter() != Delimiter::Brace {
            continue;
        }
        let mut stmts: Vec<_> = body.stream().into_iter().collect();
        let [
            ..,
            TokenTree::Ident(ret),
            TokenTree::Group(group),
            TokenTree::Punct(end),
        ] = &mut stmts[..]
        else {
            continue;
        };
        if ret != "return" || group.delimiter() != Delimiter::Parenthesis || end.as_char() != ';' {
            continue;
        }
        let template = group.stream().into_iter().collect();
        *group = Group::new(Delimiter::Parenthesis, "<div/>".parse().ok()?);
        tokens[i] = Group::new(Delimiter::Brace, stmts.into_iter().collect()).into();
        let component = syn::parse2(tokens.into_iter().collect()).ok()?;
        return Some((checked(uri, component).ok()?, template));
    }
    None
}

#[derive(Clone)]
pub(super) struct Document {
    pub text: String,
    starts: Vec<usize>,
}

impl Document {
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        for (i, byte) in text.bytes().enumerate() {
            if byte == b'\n' || (byte == b'\r' && text.as_bytes().get(i + 1) != Some(&b'\n')) {
                starts.push(i + 1);
            }
        }
        Self {
            text: text.to_owned(),
            starts,
        }
    }

    fn position(&self, offset: usize) -> Value {
        let line = self.starts.partition_point(|&start| start <= offset) - 1;
        let prefix = self.text[self.starts[line]..offset].trim_end_matches('\r');
        json!({"line":line, "character":prefix.encode_utf16().count()})
    }

    pub fn range(&self, bytes: Range<usize>) -> Value {
        json!({"start":self.position(bytes.start), "end":self.position(bytes.end)})
    }

    pub fn offset(&self, position: &Value) -> Option<usize> {
        let line = usize::try_from(position["line"].as_u64()?).ok()?;
        let mut units = usize::try_from(position["character"].as_u64()?).ok()?;
        let start = *self.starts.get(line)?;
        let end = self
            .starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.text.len());
        let content = self.text[start..end].trim_end_matches(['\r', '\n']);
        for (index, ch) in content.char_indices() {
            if units == 0 {
                return Some(start + index);
            }
            units = units.checked_sub(ch.len_utf16())?;
        }
        // LSP clamps columns past the line to its end.
        Some(start + content.len())
    }

    pub fn diagnostics(&self, uri: &str, workspace: &Workspace) -> Value {
        let Err(errors) = parse(uri, &self.text)
            .and_then(|component| check_directory(uri, &component, workspace))
        else {
            return json!([]);
        };
        Value::Array(errors.into_iter().map(|error| {
            let span = error.span();
            let mut range = span.byte_range();
            if span.source_text().is_none() {
                range = self.text.len()..self.text.len();
            } else if range.is_empty() && let Some(ch) = self.text[range.start..].chars().next() {
                range.end += ch.len_utf8();
            }
            json!({"source":"rui-syntax", "severity":1, "message":error.to_string(), "range":self.range(range)})
        }).collect())
    }

    pub fn formatting(&self, uri: &str) -> Value {
        let path = local_path(uri);
        let name = path.as_ref().and_then(|p| p.file_stem()?.to_str());
        match crate::format::document(&self.text, name) {
            Ok(output) if output != self.text => json!([{
                "range":self.range(0..self.text.len()), "newText":output
            }]),
            _ => json!([]),
        }
    }

    // Flat SymbolInformation works with clients both with and without
    // hierarchicalDocumentSymbolSupport. Navigate to the exact identifier.
    pub fn symbols(&self, uri: &str) -> Value {
        let Some((component, template)) = outline(uri, &self.text) else {
            return json!([]);
        };
        let mut symbols = Vec::new();
        let mut add = |ident: &Ident, kind: u8| {
            symbols.push((ident.span().byte_range(), ident.to_string(), kind));
        };
        for item in &component.items {
            match item {
                Item::Mod(m) => add(&m.ident, 2),
                Item::Enum(e) => add(&e.ident, 10),
                Item::Trait(t) => add(&t.ident, 11),
                Item::Fn(f) => add(&f.sig.ident, 12),
                Item::Static(s) => add(&s.ident, 13),
                Item::Const(c) => add(&c.ident, 14),
                Item::Struct(s) => add(&s.ident, 23),
                Item::Type(t) => add(&t.ident, 26),
                Item::Impl(i) => {
                    for member in &i.items {
                        if let ImplItem::Fn(method) = member {
                            add(&method.sig.ident, 6);
                        }
                    }
                }
                _ => {}
            }
        }
        add(&component.name, 12);
        for stmt in &component.locals {
            if let syn::Stmt::Local(local) = stmt {
                let pat = match &local.pat {
                    syn::Pat::Type(typed) => &*typed.pat,
                    pat => pat,
                };
                if let syn::Pat::Ident(binding) = pat {
                    add(&binding.ident, 13);
                }
            }
        }
        // Only opening tags at template depth; Rust groups and literals stay opaque.
        for pair in template.windows(2) {
            if let [TokenTree::Punct(lt), TokenTree::Ident(tag)] = pair
                && lt.as_char() == '<'
            {
                add(tag, 5);
            }
        }
        symbols.sort_by_key(|(range, _, _)| range.start);
        Value::Array(symbols.into_iter().map(|(range, name, kind)| {
            json!({"name":name, "kind":kind, "location":{"uri":uri, "range":self.range(range)}})
        }).collect())
    }
}
