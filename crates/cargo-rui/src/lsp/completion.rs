mod kit;
use super::{Document, Server, document, workspace::Target};
use proc_macro2::{Delimiter, Spacing, TokenStream, TokenTree};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use syn::{Attribute, Expr, Item, Lit, Meta, UseTree, Visibility, ext::IdentExt, spanned::Spanned};

// Project only syntax and display strings from the same contracts as the
// compiler. Payload types do not need to resolve in the editor process.
macro_rules! tags {
    ($($module:ident [$($tag:ident),+] {
        $($name:ident : $kind:ident $(($ty:ty))?),* $(,)?
    })+) => {
        const BUILTINS: &[&str] = &[$($(stringify!($tag),)*)*];

        fn builtin_props(tag: &str, mut add: impl FnMut(&str, bool, &str)) {
            match tag {
                $($(stringify!($tag))|+ => {
                    $(tags!(@field add $name $kind $(($ty))?);)*
                })+
                _ => (),
            }
        }
    };
    (@field $add:ident style styles) => {{
        $add("class", false, "optional utility classes");
        $add("style", false, "optional inline style: {{ property: expression }}");
    }};
    (@field $add:ident children children) => {};
    (@field $add:ident $name:ident text) => { $add(stringify!($name), false, "required text") };
    (@field $add:ident $name:ident optional_text) => { $add(stringify!($name), false, "optional text") };
    (@field $add:ident $name:ident borrowed($ty:ty)) => {
        $add(stringify!($name), false, concat!("required: embedded asset key or rui::", stringify!($ty)))
    };
    (@field $add:ident $name:ident required($ty:ty)) => {
        $add(stringify!($name), false, concat!("required: ", stringify!($ty)))
    };
    (@field $add:ident $name:ident optional($ty:ty)) => {
        $add(stringify!($name), false, concat!("optional: ", stringify!($ty)))
    };
    (@field $add:ident $name:ident event($ty:ty)) => {
        $add(stringify!($name), true, concat!("required event: ", stringify!($ty)))
    };
    (@field $add:ident $name:ident optional_event($ty:ty)) => {
        $add(stringify!($name), true, concat!("optional event: ", stringify!($ty)))
    };
}
rui_contract::builtins!(tags);

// Resolve only an explicit, unambiguous import. The workspace authorizes
// its crate root and export path; never search by basename.
#[derive(Default)]
struct Imports {
    tags: BTreeMap<String, Option<Vec<String>>>,
    bindings: BTreeSet<String>,
    wildcard: bool,
}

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
            UseTree::Glob(_) => {
                self.wildcard = true;
                return;
            }
        };
        let mut target = path.clone();
        if name != "self" {
            target.push(name.to_string());
        }
        let Some(label) = alias.or_else(|| target.last().cloned()) else {
            return;
        };
        self.bindings
            .insert(label.trim_start_matches("r#").to_owned());
        if label.starts_with(char::is_uppercase) {
            let explicit = unconditional && target.len() >= 2;
            self.tags
                .entry(label)
                .and_modify(|value| *value = None)
                .or_insert(explicit.then_some(target));
        }
    }

    fn path(&self, name: &str) -> Option<&[String]> {
        let modules = self.tags.get(name)?.as_ref()?;
        let binding = modules.first()?;
        if binding != "crate" && (self.wildcard || self.bindings.contains(binding)) {
            return None;
        }
        Some(modules)
    }

    fn resolve(&self, server: &Server, uri: &str, name: &str) -> Option<Component> {
        let modules = self.path(name)?;
        let local = modules.first()? == "crate";
        let target = server.target(uri, modules)?;
        let kit_icon = matches!(target, Target::Bundled("rui-kit"))
            && modules.last().is_some_and(|m| m == "Icon");
        let (uri, doc, items, native, mut function) = match target {
            Target::Source(uri, doc) => {
                // Diagnostics validate the complete document. A damaged default
                // or unfinished template must not hide unrelated declarations.
                let (parsed, _) = document::outline(&uri, &doc.text)?;
                let function = Symbol {
                    range: doc.range(parsed.name.span().byte_range()),
                    detail: aliased(name, &parsed.name, format!("fn {}() -> View", parsed.name)),
                    docs: None,
                };
                (Some(uri), doc, parsed.items, false, function)
            }
            Target::Bundled(package) => {
                let export = modules.last()?;
                let (doc, items, native) = if modules.len() == 3 {
                    kit::nested(package, &modules[1], export)?
                } else {
                    kit::interface(export)?
                };
                let detail = format!("{package} {} · {export}", env!("CARGO_PKG_VERSION"));
                let function = Symbol {
                    range: Value::Null,
                    detail: if name == export {
                        detail
                    } else {
                        format!("{name} → {detail}")
                    },
                    docs: None,
                };
                (None, std::borrow::Cow::Owned(doc), items, native, function)
            }
        };
        let mut fields = BTreeMap::new();
        let mut props = items.iter().filter_map(|item| match item {
            Item::Struct(s) if s.ident.unraw() == "Props" => Some(s),
            _ => None,
        });
        if let (Some(props), None) = (props.next(), props.next())
            && visible(&props.vis, local)
        {
            // Rui component functions cannot have attributes. Their public
            // interface (the top-level Props declaration) carries the docs.
            function.docs = documentation(&props.attrs);
            for field in &props.fields {
                if !visible(&field.vis, local) {
                    continue;
                }
                let Ok(prop) = rui_compiler::describe_prop(field) else {
                    continue;
                };
                let Some(ident) = &prop.name else { continue };
                let name = ident.to_string();
                // Raw attributes are rejected. An onUpperCamelCase attribute
                // always denotes the normalized field, never a literal one.
                if !rui_syntax::valid_module_name(&name)
                    || rui_compiler::attribute_field(&name) != name
                {
                    continue;
                }
                let event = prop.event;
                let label = event.clone().unwrap_or_else(|| name.clone());
                let ty = &doc.text[prop.ty.span().byte_range()];
                let mut detail = aliased(&label, ident, format!("{name}: {ty}"));
                for attr in prop.text.into_iter().chain(prop.optional).chain(
                    prop.default.map(|d| d.marker).or_else(|| {
                        field
                            .attrs
                            .iter()
                            .find(|a| native && a.path().is_ident("builder"))
                    }),
                ) {
                    detail.push(' ');
                    detail.push_str(&doc.text[attr.span().byte_range()]);
                }
                let symbol = Symbol {
                    range: doc.range(ident.span().byte_range()),
                    detail,
                    docs: documentation(&field.attrs),
                };
                fields.insert(
                    label,
                    Field {
                        name,
                        symbol,
                        event: event.is_some(),
                    },
                );
            }
        }
        if kit_icon {
            fields.insert(
                "name".into(),
                Field {
                    name: "name".into(),
                    symbol: Symbol {
                        range: Value::Null,
                        detail: "name: Rui Kit icon literal, e.g. \"rui:search\"".into(),
                        docs: Some("Use either name or path, not both.".into()),
                    },
                    event: false,
                },
            );
        }
        Some(Component {
            kit_icon,
            uri,
            function,
            fields,
        })
    }
}

struct Component {
    kit_icon: bool,
    uri: Option<String>,
    function: Symbol,
    fields: BTreeMap<String, Field>,
}

struct Field {
    name: String,
    symbol: Symbol,
    event: bool,
}

struct Symbol {
    range: Value,
    detail: String,
    docs: Option<String>,
}

impl Symbol {
    fn describe(self, item: &mut Value) {
        item["detail"] = Value::String(self.detail);
        if let Some(docs) = self.docs {
            item["documentation"] = Value::String(docs);
        }
    }
}

fn aliased(label: &str, ident: &syn::Ident, detail: String) -> String {
    if ident == label {
        detail
    } else {
        format!("{label} → {detail}")
    }
}

fn documentation(attrs: &[Attribute]) -> Option<String> {
    let mut lines = Vec::new();
    for attr in attrs {
        if attr.path().is_ident("doc")
            && let Meta::NameValue(meta) = &attr.meta
            && let Expr::Lit(expr) = &meta.value
            && let Lit::Str(text) = &expr.lit
        {
            // Includes desugared /// and /** ... */; never expand doc macros.
            lines.push(text.value().trim().to_owned());
        }
    }
    let docs = lines.join("\n");
    (!docs.trim().is_empty()).then_some(docs)
}

fn visible(vis: &Visibility, local: bool) -> bool {
    matches!(vis, Visibility::Public(_))
        || local && matches!(vis, Visibility::Restricted(r) if r.path.is_ident("crate"))
}

fn punct(token: &TokenTree, ch: char) -> bool {
    matches!(token, TokenTree::Punct(p) if p.as_char() == ch)
}

fn template(uri: &str, source: &str) -> Option<(Imports, Vec<TokenTree>)> {
    let (component, tokens) = document::outline(uri, source)?;
    let mut imports = Imports::default();
    for item in component.items {
        if let Item::Mod(module) = &item {
            imports
                .bindings
                .insert(module.ident.to_string().trim_start_matches("r#").to_owned());
        }
        if let Item::ExternCrate(external) = &item {
            let name = external
                .rename
                .as_ref()
                .map_or(&external.ident, |(_, name)| name);
            imports
                .bindings
                .insert(name.to_string().trim_start_matches("r#").to_owned());
        }
        if let Item::Use(import) = item {
            let unconditional = import.leading_colon.is_none()
                && !import
                    .attrs
                    .iter()
                    .any(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"));
            imports.add(&import.tree, &mut Vec::new(), unconditional);
        }
    }
    Some((imports, tokens))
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

// The underscore lets Rust lex the rest of a split name as one identifier,
// even if the suffix starts with a digit or a combining character.
const MARKER: &str = " ; _";

// Expressions and control-flow headers are opaque groups in the outline.
// Resolve each alias once even when a template has many icons.
fn icon_literals(
    server: &Server,
    uri: &str,
    imports: &Imports,
    tokens: &[TokenTree],
) -> Vec<(std::ops::Range<usize>, String)> {
    let mut verified = BTreeMap::new();
    let mut result = Vec::new();
    for (index, attr) in tokens.windows(3).enumerate() {
        let [TokenTree::Ident(key), eq, TokenTree::Literal(value)] = attr else {
            continue;
        };
        if key != "name" || !punct(eq, '=') {
            continue;
        }
        let Some((tag, _)) = opening(&tokens[..index]) else {
            continue;
        };
        let bundled = verified.entry(tag.clone()).or_insert_with(|| {
            imports.path(&tag).is_some_and(|path| {
                path.last().is_some_and(|export| export == "Icon")
                    && path[0] != "crate"
                    && matches!(server.target(uri, path), Some(Target::Bundled("rui-kit")))
            })
        });
        if *bundled && let Ok(name) = syn::parse_str::<syn::LitStr>(&value.to_string()) {
            result.push((value.span().byte_range(), name.value()));
        }
    }
    result
}

pub(super) fn icon_diagnostics(server: &Server, uri: &str, doc: &Document) -> Vec<Value> {
    if !doc.text.contains("Icon") || !doc.text.contains("name") {
        return vec![];
    }
    let Some((imports, tokens)) = template(uri, &doc.text) else {
        return vec![];
    };
    icon_literals(server, uri, &imports, &tokens)
        .into_iter()
        .filter(|(_, name)| kit::icon(name).is_none())
        .map(|(span, name)| {
            json!({"source":"rui-kit","severity":1,"range":doc.range(span),
            "message":format!("unknown Rui Kit icon: {name}; expected e.g. rui:search")})
        })
        .collect()
}

// Inside a string the marker is part of the literal, not a punctuation token.
// Use the original source rather than the decoded string for UTF-16 edits.
fn literal_items(
    server: &Server,
    uri: &str,
    doc: &Document,
    imports: &Imports,
    tokens: &[TokenTree],
    cursor: usize,
) -> Option<Value> {
    let index = tokens
        .iter()
        .position(|t| t.span().byte_range().contains(&cursor))?;
    let [
        before @ ..,
        TokenTree::Ident(key),
        eq,
        TokenTree::Literal(lit),
    ] = &tokens[..=index]
    else {
        return None;
    };
    if !punct(eq, '=') {
        return None;
    }
    let (tag, _) = opening(before)?;
    let span = lit.span().byte_range();
    let quoted = doc
        .text
        .get(span.start..span.end.checked_sub(MARKER.len())?)?;
    let content = quoted.strip_prefix('"')?.strip_suffix('"')?;
    let tag = if (key == "path" || key == "name")
        && let Some(path) = imports.path(&tag)
        && path.last().is_some_and(|name| name == "Icon")
        && let Some(Target::Bundled(package)) = server.target(uri, path)
    {
        if key == "name" && package == "rui-kit" {
            let range = doc.range(span.start + 1..span.start + quoted.len() - 1);
            let prefix = content.get(..cursor.checked_sub(span.start + 1)?)?;
            return Some(Value::Array(kit::ICONS.iter()
                .map(|(name, _)| *name)
                .filter(|name| name.starts_with(prefix) || name.strip_prefix("rui:").is_some_and(|n| n.starts_with(prefix)))
                .map(|name| json!({"label":name,"kind":12,"data":{"ruiIcon":name},"textEdit":{"range":range,"newText":name}}))
                .collect()));
        }
        "icon"
    } else {
        tag.as_str()
    };
    match (tag, key.to_string().as_str()) {
        ("image", "src") | ("icon", "path") => {
            return asset_items(
                server,
                uri,
                doc,
                cursor,
                span.start..span.start + quoted.len(),
                Some(tag == "image"),
            );
        }
        ("image", "fit") => {
            let range = doc.range(span.start + 1..span.start + quoted.len() - 1);
            let prefix = content.get(..cursor.checked_sub(span.start + 1)?)?;
            return Some(Value::Array(
                rui_contract::IMAGE_FITS
                    .iter()
                    .filter(|v| v.starts_with(prefix))
                    .map(|v| json!({"label":v,"kind":12,"textEdit":{"range":range,"newText":v}}))
                    .collect(),
            ));
        }
        (_, "class") => {}
        _ => return None,
    }
    let offset = span.start + 1;
    let pos = cursor.checked_sub(offset)?;
    let prefix = content.get(..pos)?.rsplit(char::is_whitespace).next()?;
    let suffix = content.get(pos..)?.split(char::is_whitespace).next()?;
    let range = doc.range(cursor - prefix.len()..cursor + suffix.len());
    let items = rui_compiler::live::class_candidates(tag)
        .into_iter()
        .filter(|label| label.starts_with(prefix))
        .map(|label| json!({"label":label, "kind":12, "textEdit":{"range":range,"newText":label}}))
        .collect();
    Some(Value::Array(items))
}

// Descend only through groups containing the cursor. Stop at other macro
// bodies: their tokens need not be Rust expressions (e.g. stringify!).
fn asset_literal(source: &str, cursor: usize) -> Option<std::ops::Range<usize>> {
    if !source[..cursor].contains("asset") {
        return None;
    }
    let mut stream = source.parse::<TokenStream>().ok()?;
    loop {
        let tokens: Vec<_> = stream.into_iter().collect();
        let index = tokens
            .iter()
            .position(|t| t.span().byte_range().contains(&cursor))?;
        let TokenTree::Group(group) = &tokens[index] else {
            return None;
        };
        let before = &tokens[..index];
        if let [
            prefix @ ..,
            TokenTree::Ident(krate),
            TokenTree::Punct(colon),
            colon2,
            TokenTree::Ident(name),
            bang,
        ] = before
            && krate == "rui"
            && colon.as_char() == ':'
            && colon.spacing() == Spacing::Joint
            && punct(colon2, ':')
            && name == "asset"
            && punct(bang, '!')
            && group.delimiter() == Delimiter::Parenthesis
            && !matches!(prefix, [.., a, b] if punct(a, ':') && punct(b, ':'))
            && !matches!(prefix, [.., t] if punct(t, '.') || punct(t, '$'))
        {
            let mut args = group.stream().into_iter();
            let TokenTree::Literal(lit) = args.next()? else {
                return None;
            };
            if args.next().is_some_and(|t| !punct(&t, ',')) || args.next().is_some() {
                return None;
            }
            return Some(lit.span().byte_range());
        }
        if matches!(before, [.., t] if punct(t, '!') || punct(t, '#'))
            || matches!(before, [.., t, TokenTree::Ident(_)] if punct(t, '!'))
        {
            return None;
        }
        stream = group.stream();
    }
}

fn assets(server: &Server, uri: &str, doc: &Document, cursor: usize) -> Option<Value> {
    let span = asset_literal(&doc.text, cursor)?;
    asset_items(server, uri, doc, cursor, span, None)
}

fn asset_items(
    server: &Server,
    uri: &str,
    doc: &Document,
    cursor: usize,
    span: std::ops::Range<usize>,
    raster: Option<bool>,
) -> Option<Value> {
    let key = doc
        .text
        .get(span.clone())?
        .strip_prefix('"')?
        .strip_suffix('"')?;
    let content = span.start + 1..span.end - 1;
    let prefix = key.get(..cursor.checked_sub(content.start)?)?;
    // Permit an empty or unfinished last segment, but no escapes, traversal,
    // or invalid suffix hidden after the cursor. Never decode a literal.
    let unfinished = cursor == content.end
        && key.ends_with(['.', ' '])
        && !matches!(key.rsplit('/').next()?, "." | "..");
    if !key.is_empty()
        && !rui_contract::valid_asset_key(key.strip_suffix('/').unwrap_or(key))
        && !(unfinished && rui_contract::valid_asset_key(&format!("{key}x")))
    {
        return None;
    }
    let range = doc.range(content);
    let items = server
        .workspace
        .asset_keys(uri)?
        .into_iter()
        .filter(|key| key.starts_with(prefix))
        .filter(|key| {
            raster.is_none_or(|image| {
                rui_contract::AssetKind::from_path(key.as_ref())
                    .is_some_and(|kind| kind.is_image() == image)
            })
        })
        .map(|key| json!({"label":key,"kind":17,"textEdit":{"range":range,"newText":key}}))
        .collect();
    Some(Value::Array(items))
}

// Only complete the first word of a template directive. Rust expression
// groups, attributes, comments and quoted text must not produce suggestions.
fn directive_items(doc: &Document, tokens: &[TokenTree], cursor: usize) -> Option<Value> {
    let index = tokens
        .iter()
        .position(|t| t.span().byte_range().contains(&cursor))?;
    let TokenTree::Group(group) = &tokens[index] else {
        return None;
    };
    let boundary = tokens[..index]
        .iter()
        .rev()
        .find(|t| punct(t, '<') || punct(t, '>'))?;
    if group.delimiter() != Delimiter::Brace || !punct(boundary, '>') {
        return None;
    }
    let inside = group.span_open().byte_range().end;
    let header = doc.text.get(inside..cursor)?.trim_start();
    let prefix = header.strip_prefix(['#', '/'])?.trim_start();
    let end = cursor
        + doc.text[cursor..]
            .chars()
            .take_while(|c| c.is_ascii_alphabetic() || *c == '_')
            .count();
    let range = doc.range(cursor - prefix.len()..end);
    let items: Vec<_> = ["if", "each", "key", "provide", "provide_eq", "presence"]
        .into_iter()
        .filter(|word| word.starts_with(prefix))
        .map(|word| json!({"label":word,"kind":14,"textEdit":{"range":range,"newText":word}}))
        .collect();
    Some(json!(items))
}

pub(super) fn items(server: &Server, uri: &str, doc: &Document, cursor: usize) -> Option<Value> {
    // The sentinel also disappears inside a line comment; never propose a
    // field there just because the last visible token was a tag name.
    let mut source = doc.text.clone();
    source.insert_str(cursor, MARKER);
    let (imports, tokens) = template(uri, &source)?;
    let Some(marker) = tokens
        .iter()
        .position(|t| punct(t, ';') && t.span().byte_range().start == cursor + 1)
    else {
        return directive_items(doc, &tokens, cursor)
            .or_else(|| literal_items(server, uri, doc, &imports, &tokens, cursor))
            .or_else(|| assets(server, uri, doc, cursor));
    };
    let (left, right) = (&tokens[..marker], &tokens[marker + 1..]);
    let (before, start) = match left {
        [before @ .., TokenTree::Ident(ident)] if ident.span().byte_range().end == cursor => {
            (before, ident.span().byte_range().start)
        }
        _ => (left, cursor),
    };
    let prefix = &doc.text[start..cursor];
    let [TokenTree::Ident(tail), right @ ..] = right else {
        return None;
    };
    let span = tail.span().byte_range();
    if span.start != cursor + MARKER.len() - 1 {
        return None;
    }
    let end = span.end - MARKER.len();
    // At `|title=...` the user is inserting a sibling before an existing
    // assignment. At `ti|tle=...` replace the name, preserving its value.
    let inserting =
        prefix.is_empty() && end > cursor && right.first().is_some_and(|t| punct(t, '='));
    let range = doc.range(start..if inserting { cursor } else { end });
    let mut items = Vec::new();
    let item = |label: &str, kind: u8| {
        let text = if inserting {
            format!("{label} ")
        } else {
            label.to_owned()
        };
        json!({"label":label, "kind":kind, "textEdit":{"range":range, "newText":text}})
    };
    if tag_start(before) && before.last()?.span().byte_range().end == start {
        let mut labels: BTreeSet<_> = imports.tags.keys().map(String::as_str).collect();
        labels.extend(BUILTINS.iter().copied());
        labels.extend(["slot", "fill"]);
        for label in labels.into_iter().filter(|s| s.starts_with(prefix)) {
            let mut tag = item(label, 7);
            // Defer reading a target until the client selects one suggestion.
            if matches!(imports.tags.get(label), Some(Some(_))) {
                tag["data"] = json!({"uri":uri});
            }
            items.push(tag);
        }
    } else if doc.text[..start].ends_with(char::is_whitespace) {
        let (tag, mut used) = opening(before)?;
        if inserting {
            used.insert(doc.text[cursor..end].to_owned());
        }
        // A cursor can be in the middle of a tag, before existing attributes.
        for pair in right.windows(2) {
            if punct(&pair[0], '>') || punct(&pair[0], '<') {
                break;
            }
            if let [TokenTree::Ident(key), eq] = pair
                && punct(eq, '=')
            {
                used.insert(key.to_string());
            }
        }
        let candidate = |label: &str, name: &str, event: bool| {
            (label.starts_with(prefix) && !used.contains(label) && !used.contains(name))
                .then(|| item(label, if event { 23 } else { 5 }))
        };
        if BUILTINS.contains(&tag.as_str()) {
            let editor = matches!(tag.as_str(), "input" | "textarea");
            if editor && let Some(mut prop) = candidate("ownedValue", "value", false) {
                prop["detail"] = json!("owned String, replaces value");
                items.push(prop);
            }
            builtin_props(&tag, |name, event, detail| {
                if editor && name == "value" && used.contains("ownedValue") {
                    return;
                }
                let alias = event.then(|| rui_compiler::event_name(name)).flatten();
                if let Some(mut prop) = candidate(alias.as_deref().unwrap_or(name), name, event) {
                    let detail = detail.replace("$crate", "rui").replace(" :: ", "::");
                    prop["detail"] = Value::String(detail);
                    items.push(prop);
                }
            });
        } else {
            let component = imports.resolve(server, uri, &tag)?;
            let has_source = component.kit_icon && (used.contains("name") || used.contains("path"));
            for (label, field) in component.fields {
                if has_source && matches!(label.as_str(), "name" | "path") {
                    continue;
                }
                // A type named Callback can be unrelated to Rui. Retain
                // the literal field spelling when the author types snake_case.
                let spelling = if field.event
                    && field.name.starts_with(prefix)
                    && !label.starts_with(prefix)
                {
                    &field.name
                } else {
                    &label
                };
                if !used.contains(&label)
                    && let Some(mut prop) =
                        candidate(spelling, &field.name, field.event && spelling == &label)
                {
                    field.symbol.describe(&mut prop);
                    items.push(prop);
                }
            }
        }
    }
    Some(Value::Array(items))
}

pub(super) fn resolve_item(server: &Server, item: &Value, label: &str) -> Value {
    let mut result = item.clone();
    if item["data"]["ruiIcon"].as_str() == Some(label)
        && let Some(preview) = kit::preview(label)
    {
        result["documentation"] = preview;
        return result;
    }
    // Client data only identifies an open buffer. Recheck the current import
    // and workspace authorization instead of accepting a target from the wire.
    if let Some(uri) = item["data"]["uri"].as_str()
        && let Some(doc) = server.documents.get(uri)
        && let Some((imports, _)) = template(uri, &doc.text)
        && let Some(component) = imports.resolve(server, uri, label)
    {
        component.function.describe(&mut result);
    }
    result
}

pub(super) fn lookup(
    server: &Server,
    uri: &str,
    doc: &Document,
    cursor: usize,
    hover: bool,
) -> Option<Value> {
    let (imports, tokens) = template(uri, &doc.text)?;
    let index = tokens.iter().position(|token| {
        let span = token.span().byte_range();
        matches!(token, TokenTree::Ident(_)) && (span.start..=span.end).contains(&cursor)
    });
    let Some(index) = index else {
        if !hover || !doc.text.contains("Icon") {
            return None;
        }
        let (span, name) = icon_literals(server, uri, &imports, &tokens)
            .into_iter()
            .find(|(span, _)| span.contains(&cursor))?;
        return Some(json!({"contents":kit::preview(&name)?, "range":doc.range(span)}));
    };
    let before = &tokens[..index];
    let name = tokens[index].to_string();
    let (uri, symbol) = if tag_start(before) {
        let component = imports.resolve(server, uri, &name)?;
        (component.uri, component.function)
    } else {
        let (tag, _) = opening(before)?;
        let mut component = imports.resolve(server, uri, &tag)?;
        let field = component
            .fields
            .remove(&name)
            .or_else(|| component.fields.into_values().find(|f| f.name == name))?;
        (component.uri, field.symbol)
    };
    if !hover {
        return Some(json!({"uri":uri?, "range":symbol.range}));
    }
    let mut text = symbol.detail;
    if let Some(docs) = symbol.docs {
        text.push_str("\n\n");
        text.push_str(&docs);
    }
    let origin = doc.range(tokens[index].span().byte_range());
    Some(json!({"contents":{"kind":"plaintext","value":text}, "range":origin}))
}
