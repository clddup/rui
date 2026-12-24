//! Parse a Rui single-file component with [parse].
//! The tree preserves source order and spans; names are resolved by the caller.

mod ast;
mod control_flow;
pub mod live;
mod sfc;
mod template;

pub use ast::{Component, Element, Node, Value};

/// Names emitted verbatim in Rust 2024. syn also accepts edition-specific
/// future keywords, but the generated module cannot use a raw identifier.
pub fn valid_module_name(name: &str) -> bool {
    name != "gen"
        && !name.starts_with("r#")
        && syn::parse_str::<syn::Ident>(name).is_ok_and(|ident| ident == name)
}

/// File-aware callers supply the exact module name, without the `.rui` suffix.
pub fn check_name(name: &syn::Ident, expected: &str) -> syn::Result<()> {
    if name != expected {
        return Err(syn::Error::new(
            name.span(),
            format!("组件函数 `{name}` 必须与文件名 `{expected}.rui` 一致"),
        ));
    }
    Ok(())
}

/// Keep Rust token locations and give authors an actionable lexical diagnostic.
pub fn parse(source: &str) -> syn::Result<Component> {
    let tokens = source.parse::<proc_macro2::TokenStream>().map_err(|error| {
        let span = error.span();
        let ch = source.get(span.byte_range().start..).and_then(|s| s.chars().next());
        if let Some(ch) = ch.filter(|c| !c.is_ascii()) {
            syn::Error::new(span, format!(
                "unexpected character `{ch}`; for template text use a string literal, e.g. <text>\"你好，世界！\"</text>"
            ))
        } else {
            syn::Error::new(span, error)
        }
    })?;
    syn::parse2(tokens)
}
