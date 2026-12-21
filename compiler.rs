use crate::colors::{Color, parse_color};
use proc_macro2::{TokenStream, TokenTree};
use quote::{format_ident, quote};
use syn::{
    Error, Expr, FnArg, Ident, LitStr, Result, Signature, Stmt, Token, Type, braced,
    parse::{ParseStream, Parser},
    parse_quote,
};

// A .rsx file is a Rust module. Only top-level functions returning View
// need our JSX grammar; rustc resolves imports and visibility as usual.
pub fn compile(source: &str) -> Result<TokenStream> {
    use syn::parse::discouraged::Speculative;
    (|input: ParseStream| {
        let mut module = TokenStream::new();
        while !input.is_empty() {
            let ahead = input.fork();
            let attrs = ahead.call(syn::Attribute::parse_outer)?;
            let vis: syn::Visibility = ahead.parse()?;
            if ahead.peek(Token![fn]) {
                let sig: Signature = ahead.parse()?;
                if let syn::ReturnType::Type(_, ty) = &sig.output
                    && matches!(ty.as_ref(), Type::Path(path) if path.path.is_ident("View"))
                {
                    input.advance_to(&ahead);
                    let view = view_function(input, sig)?;
                    module.extend(quote!(#(#attrs)* #[allow(non_snake_case)] #vis #view));
                    continue;
                }
            }
            let item: syn::Item = input.parse()?;
            module.extend(quote!(#item));
        }
        Ok(module)
    })
    .parse_str(source)
}

fn view_function(input: ParseStream, mut sig: Signature) -> Result<TokenStream> {
    let stateless = sig.inputs.is_empty();
    if !stateless {
        let Some(FnArg::Typed(arg)) = sig.inputs.first().filter(|_| sig.inputs.len() == 1) else {
            return Err(Error::new_spanned(sig, "expected () or (state: &Model)"));
        };
        let Type::Reference(reference) = &*arg.ty else {
            return Err(Error::new_spanned(arg, "expected a reference to the model"));
        };
        let model = &reference.elem;
        sig.inputs
            .push(parse_quote!(__cx: &mut gpui::Context<#model>));
    }
    sig.output = parse_quote!(-> gpui::AnyElement);
    let body;
    braced!(body in input);
    let mut locals = Vec::<Stmt>::new();
    while body.peek(Token![let]) {
        locals.push(body.parse()?);
    }
    let mut clicks = 0;
    let root = element(&body, &mut clicks)?;
    if !body.is_empty() {
        return Err(body.error("expected a single root element"));
    }
    if stateless && clicks > 0 {
        return Err(Error::new_spanned(sig, "onClick requires a state argument"));
    }
    Ok(quote!(#sig {
        use gpui::prelude::*;
        #(#locals)*
        (#root).into_any_element()
    }))
}

fn expression(input: ParseStream) -> Result<Expr> {
    let inner;
    braced!(inner in input);
    let value = inner.parse()?;
    if !inner.is_empty() {
        return Err(inner.error("expected one Rust expression"));
    }
    Ok(value)
}

fn element(input: ParseStream, next_id: &mut usize) -> Result<TokenStream> {
    input.parse::<Token![<]>()?;
    let tag: Ident = input.parse()?;
    let mut node = match tag.to_string().as_str() {
        "div" | "text" => quote!(gpui::div()),
        "button" => quote!(
            gpui::div()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
        ),
        name if name.starts_with(char::is_uppercase) => {
            if !input.peek(Token![/]) {
                return Err(input.error("components currently only support <Name />"));
            }
            input.parse::<Token![/]>()?;
            input.parse::<Token![>]>()?;
            return Ok(quote!(#tag()));
        }
        _ => return Err(Error::new(tag.span(), "expected div, text or button")),
    };
    let mut class = None;
    let mut style = None;
    let mut click = None;
    while input.peek(Ident) {
        let attr: Ident = input.parse()?;
        input.parse::<Token![=]>()?;
        match attr.to_string().as_str() {
            "class" if class.is_none() => {
                class = Some(if input.peek(syn::token::Brace) {
                    expression(input)?
                } else {
                    let value: LitStr = input.parse()?;
                    parse_quote!(#value)
                });
            }
            "style" if style.is_none() => style = Some(inline_style(input)?),
            "onClick" if click.is_none() => click = Some(expression(input)?),
            _ => return Err(Error::new(attr.span(), "unknown or duplicate attribute")),
        }
    }
    if let Some(class) = class {
        node = apply_class(node, &class)?;
    }
    // Inline properties always take precedence, regardless of attribute order.
    node.extend(style);
    if let Some(handler) = click {
        let id = format!("rsx-{}", *next_id);
        *next_id += 1;
        node.extend(quote! {
            .id(#id).on_click(__cx.listener(|state, _, _, cx| {
                (#handler)(state);
                cx.notify();
            }))
        });
    }
    if input.peek(Token![/]) {
        input.parse::<Token![/]>()?;
        input.parse::<Token![>]>()?;
        return Ok(node);
    }
    input.parse::<Token![>]>()?;
    loop {
        if input.is_empty() {
            return Err(Error::new(tag.span(), format!("missing </{tag}>")));
        }
        let child = if input.peek(Token![<]) && input.peek2(Token![/]) {
            input.parse::<Token![<]>()?;
            input.parse::<Token![/]>()?;
            let end: Ident = input.parse()?;
            if end != tag {
                return Err(Error::new(end.span(), format!("expected </{tag}>")));
            }
            input.parse::<Token![>]>()?;
            break;
        } else if input.peek(Token![<]) {
            element(input, next_id)?
        } else if input.peek(syn::token::Brace) {
            let expr = expression(input)?;
            quote!((#expr).to_string())
        } else if input.peek(LitStr) {
            let literal: LitStr = input.parse()?;
            quote!(#literal)
        } else {
            // Keep spaces and punctuation in raw JSX text, not TokenStream::to_string().
            let mut span = input.parse::<TokenTree>()?.span();
            while !input.is_empty() && !input.peek(Token![<]) && !input.peek(syn::token::Brace) {
                let next = input.parse::<TokenTree>()?.span();
                span = span
                    .join(next)
                    .ok_or_else(|| input.error("quote this text"))?;
            }
            let text = span
                .source_text()
                .ok_or_else(|| input.error("quote this text"))?;
            quote!(#text)
        };
        node.extend(quote!(.child(#child)));
    }
    Ok(node)
}

// Lower mixed arrays in order, without allocating a joined string at runtime.
fn apply_class(node: TokenStream, expr: &Expr) -> Result<TokenStream> {
    match expr {
        Expr::Array(items) => items.elems.iter().try_fold(node, apply_class),
        Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(class),
            ..
        }) => {
            let mut methods = TokenStream::new();
            for token in class.value().split_whitespace() {
                methods.extend(match token {
                    "flex" | "flex-col" | "items-center" | "justify-center" | "justify-between"
                    | "p-6" | "px-4" | "gap-3" | "gap-4" | "size-full" | "size-10" | "h-10"
                    | "h-full" | "flex-1" | "w-16" | "rounded-lg" | "text-sm" | "text-xl" => {
                        let method = format_ident!("{}", token.replace('-', "_"));
                        quote!(.#method())
                    }
                    "font-bold" => quote!(.font_weight(gpui::FontWeight::BOLD)),
                    "font-medium" => quote!(.font_weight(gpui::FontWeight::MEDIUM)),
                    _ => match parse_color(token) {
                        Some(Color::Background(rgb)) => quote!(.bg(gpui::rgb(#rgb))),
                        Some(Color::Text(rgb)) => quote!(.text_color(gpui::rgb(#rgb))),
                        None => {
                            return Err(Error::new(
                                class.span(),
                                format!("unsupported class: {token}"),
                            ));
                        }
                    },
                });
            }
            Ok(quote!(#node #methods))
        }
        _ => Ok(quote!(crate::apply_colors(#node, &(#expr)))),
    }
}

fn inline_style(input: ParseStream) -> Result<TokenStream> {
    let outer;
    let props;
    braced!(outer in input);
    braced!(props in outer);
    if !outer.is_empty() {
        return Err(outer.error("expected only a style object"));
    }
    let mut methods = TokenStream::new();
    while !props.is_empty() {
        let key: Ident = props.parse()?;
        props.parse::<Token![:]>()?;
        let value: Expr = props.parse()?;
        let method = match key.to_string().as_str() {
            "width" => quote!(w),
            "height" => quote!(h),
            "border_radius" => quote!(rounded),
            "font_size" => quote!(text_size),
            _ => return Err(Error::new(key.span(), "unsupported style property")),
        };
        methods.extend(quote!(.#method(gpui::px((#value) as f32))));
        if !props.is_empty() {
            props.parse::<Token![,]>()?;
        }
    }
    Ok(methods)
}
