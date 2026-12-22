//! prettyplease inserts whitespace and trailing commas. Align only equivalent
//! token lists at each delimiter depth: no global text search or guessed offsets.
use proc_macro2::{Group, Span, TokenStream, TokenTree};
use quote::ToTokens;
use rui_sourcemap::SourceMap;
use std::path::PathBuf;

pub fn generate(
    path: PathBuf,
    source: &str,
    anchor: Span,
    file: &syn::File,
    rust: &str,
) -> SourceMap {
    let mut map = SourceMap::new(path, source, rust);
    // Isolate module items: normalizing a grouped `use`, for example, must
    // not discard mappings for the entire render function that follows it.
    if let Ok(formatted) = syn::parse_file(rust)
        && file.items.len() == formatted.items.len()
    {
        for (before, after) in file.items.iter().zip(formatted.items) {
            align(
                &mut map,
                anchor,
                before.to_token_stream(),
                after.to_token_stream(),
            );
        }
    }
    map
}

fn record(map: &mut SourceMap, anchor: Span, from: Span, to: Span) {
    // Paths parsed from a registry entry and call_site tokens do not belong to
    // this component, even if their offsets happen to be in bounds.
    if from.join(anchor).is_some() && !from.byte_range().is_empty() && !to.byte_range().is_empty() {
        map.push(to.byte_range(), from.byte_range());
    }
}

fn siblings(stream: TokenStream) -> Vec<TokenTree> {
    let mut tokens: Vec<_> = stream.into_iter().collect();
    if matches!(tokens.last(), Some(TokenTree::Punct(p)) if p.as_char() == ',') {
        tokens.pop();
    }
    tokens
}

fn same_kind(a: &TokenTree, b: &TokenTree) -> bool {
    use TokenTree::*;
    match (a, b) {
        (Group(a), Group(b)) => a.delimiter() == b.delimiter(),
        (Punct(a), Punct(b)) => a.as_char() == b.as_char(),
        (Ident(a), Ident(b)) => a == b,
        (Literal(a), Literal(b)) => a.to_string() == b.to_string(),
        _ => false,
    }
}

fn align(map: &mut SourceMap, anchor: Span, original: TokenStream, generated: TokenStream) {
    let a = siblings(original);
    let b = siblings(generated);
    if a.len() != b.len() || !a.iter().zip(&b).all(|(a, b)| same_kind(a, b)) {
        // Formatting can rewrite an expression, e.g. adding a block around a
        // closure. Discard that subtree rather than matching a repeated token.
        return;
    }
    for (a, b) in a.into_iter().zip(b) {
        match (a, b) {
            (TokenTree::Group(a), TokenTree::Group(b)) => group(map, anchor, a, b),
            (a, b) => record(map, anchor, a.span(), b.span()),
        }
    }
}

fn group(map: &mut SourceMap, anchor: Span, from: Group, to: Group) {
    record(map, anchor, from.span_open(), to.span_open());
    align(map, anchor, from.stream(), to.stream());
    record(map, anchor, from.span_close(), to.span_close());
}
