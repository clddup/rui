use proc_macro2::TokenTree;
use syn::{
    Error, Expr, Ident, LitStr, Result, Token, braced,
    parse::{Parse, ParseStream},
    token::{Brace, Bracket},
};

use crate::{Element, Node, Value, control_flow};

pub(crate) fn closing_tag(input: ParseStream) -> bool {
    input.peek(Token![<]) && input.peek2(Token![/])
}

impl Parse for Element {
    fn parse(input: ParseStream) -> Result<Self> {
        input.parse::<Token![<]>()?;
        let tag: Ident = input.parse()?;
        let mut attrs = Vec::new();
        while input.peek(Ident) {
            let name: Ident = input.parse()?;
            if attrs.iter().any(|(key, _)| *key == name) {
                return Err(Error::new(name.span(), "duplicate attribute"));
            }
            input.parse::<Token![=]>()?;
            attrs.push((name, input.parse()?));
        }

        let mut children = Vec::new();
        if input.peek(Token![/]) {
            input.parse::<Token![/]>()?;
            input.parse::<Token![>]>()?;
        } else {
            input.parse::<Token![>]>()?;
            while !closing_tag(input) {
                if input.is_empty() {
                    return Err(Error::new(tag.span(), format!("missing </{tag}>")));
                }
                children.push(input.parse()?);
            }
            input.parse::<Token![<]>()?;
            input.parse::<Token![/]>()?;
            let end: Ident = input.parse()?;
            if end != tag {
                return Err(Error::new(end.span(), format!("expected </{tag}>")));
            }
            input.parse::<Token![>]>()?;
        }
        Ok(Self {
            tag,
            attrs,
            children,
        })
    }
}

impl Parse for Value {
    fn parse(input: ParseStream) -> Result<Self> {
        if input.peek(LitStr) {
            // Parse just the literal; `>` and `/` belong to the tag, not Rust.
            return Ok(Self::Expr(Expr::Lit(input.parse()?)));
        }
        let value;
        braced!(value in input);
        if !object_ahead(&value)? {
            return expression(&value).map(Self::Expr);
        }

        let fields;
        braced!(fields in value);
        let mut entries = Vec::new();
        while !fields.is_empty() {
            reject_object_attrs(&fields.call(syn::Attribute::parse_outer)?)?;
            let key: Ident = fields.parse()?;
            if entries.iter().any(|(name, _)| *name == key) {
                return Err(Error::new(key.span(), "duplicate object field"));
            }
            fields.parse::<Token![:]>()?;
            entries.push((key, fields.parse()?));
            if !fields.is_empty() {
                fields.parse::<Token![,]>()?;
            }
        }
        Ok(Self::Object(entries))
    }
}

fn reject_object_attrs(attrs: &[syn::Attribute]) -> Result<()> {
    if let Some(attr) = attrs.first() {
        return Err(Error::new_spanned(
            attr,
            "outer attributes are not supported on attribute objects",
        ));
    }
    Ok(())
}

// Only a standalone `{}` or `{ name: ... }` is an object. In particular,
// `{ name::f() }` and `{ let x = 1; x }` are Rust blocks.
fn object_ahead(input: ParseStream) -> Result<bool> {
    if !input.peek(Brace) && !input.peek(Token![#]) {
        return Ok(false);
    }
    let ahead = input.fork();
    let attrs = ahead.call(syn::Attribute::parse_outer)?;
    if !ahead.peek(Brace) {
        return Ok(false);
    }
    let fields;
    braced!(fields in ahead);
    if !ahead.is_empty() || fields.is_empty() {
        return Ok(ahead.is_empty() && attrs.is_empty());
    }
    fields.call(syn::Attribute::parse_outer)?;
    let object = fields.peek(Ident) && fields.peek2(Token![:]) && !fields.peek2(Token![::]);
    if object {
        reject_object_attrs(&attrs)?;
    }
    Ok(object)
}

pub(crate) fn expression(input: ParseStream) -> Result<Expr> {
    let expr = input.parse()?;
    if !input.is_empty() {
        return Err(input.error("expected one Rust expression"));
    }
    Ok(expr)
}

impl Parse for Node {
    fn parse(input: ParseStream) -> Result<Self> {
        if input.peek(Token![<]) {
            return input.parse().map(Self::Element);
        }
        if input.peek(Brace) {
            let inner;
            braced!(inner in input);
            if inner.peek(Token![#]) && !inner.peek2(Bracket) {
                return control_flow::directive(&inner, input);
            }
            return Ok(Self::Expression(Box::new(expression(&inner)?)));
        }
        if input.peek(LitStr) {
            return input.parse().map(Self::Text);
        }
        // Joining source spans keeps punctuation, spacing and line breaks intact.
        let mut span = input.parse::<TokenTree>()?.span();
        while !input.is_empty() && !input.peek(Token![<]) && !input.peek(Brace) {
            let next = input.parse::<TokenTree>()?.span();
            span = span
                .join(next)
                .ok_or_else(|| input.error("quote this text"))?;
        }
        let text = span
            .source_text()
            .ok_or_else(|| input.error("quote this text"))?;
        Ok(Self::Text(LitStr::new(&text, span)))
    }
}
