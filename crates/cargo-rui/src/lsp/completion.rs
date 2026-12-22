use super::{Document, Server};
use proc_macro2::{Delimiter, TokenStream, TokenTree};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use syn::{GenericArgument, Item, PathArguments, Type, UseTree, Visibility};

macro_rules! tags {
    ($($module:ident [$($tag:ident),*] $fields:tt)*) => {
        &[$($(stringify!($tag),)*)*]
    };
}
const BUILTINS: &[&str] = rui_contract::builtins!(tags);

// Keep non-local bindings for tag suggestions, but only resolve a single,
// unconditional, explicit `crate::...` binding. Never search by basename.
#[derive(Default)]
struct Imports(BTreeMap<String, Option<Vec<String>>>);

impl Imports {
    fn add(&mut self, tree: &UseTree, path: &mut Vec<String>, unconditional: bool) {
        let (name, alias) = match tree {
            UseTree::Name(n) => (&n.ident, None),
            UseTree::Rename(r) => (&r.ident, Some(r.rename.to_string())),
            UseTree::Path(p) => {
                path.push(p.ident.to_string());
                self.add(&p.tree, path, unconditional);
                path.pop();
                return;
            }
            UseTree::Group(group) => {
                for child in &group.items {
                    self.add(child, path, unconditional);
                }
                return;
            }
            UseTree::Glob(_) => return,
        };
        let mut target = path.clone();
        if name != "self" {
            target.push(name.to_string());
        }
        let Some(label) = alias.or_else(|| target.last().cloned()) else {
            return;
        };
        if label.starts_with(char::is_uppercase) {
            let local = unconditional && target.first().is_some_and(|s| s == "crate");
            self.0
                .entry(label)
                .and_modify(|value| *value = None)
                .or_insert_with(|| local.then(|| target[1..].to_vec()));
        }
    }

    fn resolve(&self, server: &Server, uri: &str, name: &str) -> Option<Component> {
        let modules = self.0.get(name)?.as_ref()?;
        let (uri, doc) = server.target(uri, modules)?;
        let parsed = rui_syntax::parse(&doc.text).ok()?;
        let root = doc.range(parsed.root.tag.span().byte_range());
        let mut fields = BTreeMap::new();
        let mut props = parsed.script.iter().filter_map(|item| match item {
            Item::Struct(s) if s.ident == "Props" => Some(s),
            _ => None,
        });
        if let (Some(props), None) = (props.next(), props.next())
            && visible(&props.vis)
        {
            for field in &props.fields {
                let Some(ident) = &field.ident else { continue };
                if !visible(&field.vis) {
                    continue;
                }
                let name = ident.to_string();
                let event = callback(&field.ty).then(|| event_name(&name)).flatten();
                let label = event.clone().unwrap_or_else(|| name.clone());
                let range = doc.range(ident.span().byte_range());
                fields.insert(
                    label,
                    Field {
                        name,
                        range,
                        event: event.is_some(),
                    },
                );
            }
        }
        Some(Component { uri, root, fields })
    }
}

struct Component {
    uri: String,
    root: Value,
    fields: BTreeMap<String, Field>,
}

struct Field {
    name: String,
    range: Value,
    event: bool,
}

fn visible(vis: &Visibility) -> bool {
    matches!(vis, Visibility::Public(_))
        || matches!(vis, Visibility::Restricted(r) if r.path.is_ident("crate"))
}

fn callback(ty: &Type) -> bool {
    let Type::Path(path) = ty else { return false };
    let Some(last) = path.path.segments.last() else {
        return false;
    };
    if last.ident == "Option"
        && let PathArguments::AngleBracketed(args) = &last.arguments
        && let Some(GenericArgument::Type(inner)) = args.args.first()
    {
        return callback(inner);
    }
    last.ident == "Callback"
}

// Only callback fields get event sugar: `on_sale: bool` remains `on_sale`.
fn event_name(name: &str) -> Option<String> {
    let mut label = String::from("on");
    for word in name.strip_prefix("on_")?.split('_') {
        let mut chars = word.chars();
        let first = chars.next()?;
        if !first.is_lowercase() || word.contains(char::is_uppercase) {
            return None;
        }
        label.extend(first.to_uppercase());
        label.push_str(chars.as_str());
    }
    Some(label)
}

fn punct(token: &TokenTree, ch: char) -> bool {
    matches!(token, TokenTree::Punct(p) if p.as_char() == ch)
}

// Only inspect top-level tokens. Rust groups, strings and comments are opaque,
// and a half-written template need not parse as a complete component.
fn template(tokens: &[TokenTree]) -> Option<(Imports, &[TokenTree])> {
    let mut imports = Imports::default();
    if !matches!(tokens, [lt, TokenTree::Ident(name), gt, ..] if punct(lt, '<') && name == "script" && punct(gt, '>'))
    {
        return Some((imports, tokens));
    }
    let end = tokens.windows(4).position(|w| matches!(w,
        [lt, slash, TokenTree::Ident(name), gt] if punct(lt, '<') && punct(slash, '/') && name == "script" && punct(gt, '>')
    ))?;
    let script = syn::parse2::<syn::File>(tokens[3..end].iter().cloned().collect()).ok()?;
    for item in script.items {
        if let Item::Use(import) = item {
            let unconditional = import.leading_colon.is_none()
                && !import
                    .attrs
                    .iter()
                    .any(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"));
            imports.add(&import.tree, &mut Vec::new(), unconditional);
        }
    }
    Some((imports, &tokens[end + 4..]))
}

fn tag_start(tokens: &[TokenTree]) -> bool {
    matches!(tokens, [.., lt] if punct(lt, '<'))
        || matches!(tokens, [.., lt, slash] if punct(lt, '<') && punct(slash, '/'))
}

fn opening(tokens: &[TokenTree]) -> Option<(String, BTreeSet<String>)> {
    let start = tokens
        .iter()
        .rposition(|token| punct(token, '<') || punct(token, '>'))?;
    let [lt, TokenTree::Ident(tag), rest @ ..] = &tokens[start..] else {
        return None;
    };
    if !punct(lt, '<') {
        return None;
    }
    let mut used = BTreeSet::new();
    let mut attrs = rest;
    while !attrs.is_empty() {
        let [TokenTree::Ident(key), eq, value, more @ ..] = attrs else {
            return None;
        };
        if !punct(eq, '=')
            || !(matches!(value, TokenTree::Literal(_))
                || matches!(value, TokenTree::Group(g) if g.delimiter() == Delimiter::Brace))
        {
            return None;
        }
        used.insert(key.to_string());
        attrs = more;
    }
    Some((tag.to_string(), used))
}

pub(super) fn items(server: &Server, uri: &str, doc: &Document, cursor: usize) -> Option<Value> {
    // The sentinel also disappears inside a line comment; never propose a
    // field there just because the last visible token was a tag name.
    let stream = format!("{} ;", &doc.text[..cursor])
        .parse::<TokenStream>()
        .ok()?;
    let mut tokens: Vec<_> = stream.into_iter().collect();
    if tokens.pop()?.span().byte_range().start != cursor + 1 {
        return None;
    }
    let (imports, tokens) = template(&tokens)?;
    let (before, start) = match tokens {
        [before @ .., TokenTree::Ident(ident)] if ident.span().byte_range().end == cursor => {
            (before, ident.span().byte_range().start)
        }
        _ => (tokens, cursor),
    };
    let prefix = &doc.text[start..cursor];
    let range = doc.range(start..cursor);
    let mut items = Vec::new();
    let mut add = |label: &str, kind: u8| {
        if label.starts_with(prefix) {
            items.push(
                json!({"label":label, "kind":kind, "textEdit":{"range":range, "newText":label}}),
            );
        }
    };
    if tag_start(before) && before.last()?.span().byte_range().end == start {
        let mut labels: BTreeSet<_> = imports.0.keys().map(String::as_str).collect();
        labels.extend(BUILTINS.iter().copied());
        labels.extend(["slot", "fill"]);
        for label in labels {
            add(label, 7);
        }
    } else if doc.text[..start].ends_with(char::is_whitespace) {
        let (tag, mut used) = opening(before)?;
        let component = imports.resolve(server, uri, &tag)?;
        // A cursor can be in the middle of a tag, before existing attributes.
        if let Ok(rest) = doc.text[cursor..].parse::<TokenStream>() {
            let rest: Vec<_> = rest
                .into_iter()
                .take_while(|t| !punct(t, '>') && !punct(t, '<'))
                .collect();
            for pair in rest.windows(2) {
                if let [TokenTree::Ident(key), eq] = pair
                    && punct(eq, '=')
                {
                    used.insert(key.to_string());
                }
            }
        }
        for (label, field) in component.fields {
            if !used.contains(&label) && !used.contains(&field.name) {
                add(&label, if field.event { 23 } else { 5 });
            }
        }
    }
    Some(Value::Array(items))
}

pub(super) fn definition(
    server: &Server,
    uri: &str,
    doc: &Document,
    cursor: usize,
) -> Option<Value> {
    let tokens: Vec<_> = doc.text.parse::<TokenStream>().ok()?.into_iter().collect();
    let (imports, tokens) = template(&tokens)?;
    let index = tokens.iter().position(|token| {
        let span = token.span().byte_range();
        matches!(token, TokenTree::Ident(_)) && (span.start..=span.end).contains(&cursor)
    })?;
    let before = &tokens[..index];
    let name = tokens[index].to_string();
    let (uri, range) = if tag_start(before) {
        let component = imports.resolve(server, uri, &name)?;
        (component.uri, component.root)
    } else {
        let (tag, _) = opening(before)?;
        let component = imports.resolve(server, uri, &tag)?;
        let field = component
            .fields
            .get(&name)
            .or_else(|| component.fields.values().find(|f| f.name == name))?;
        (component.uri, field.range.clone())
    };
    Some(json!({"uri":uri, "range":range}))
}
