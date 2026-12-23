//! Rust backend. All targets follow the same component calling convention.
use crate::ir::*;
use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{Expr, Lit};

pub fn utilities(compiler: &crate::Compiler) -> TokenStream {
    let entries = compiler
        .utilities
        .iter()
        .map(|(name, utility)| match utility {
            Utility::Alias(rules) => {
                quote!((#name, ::rui::__private::Utility::Alias(&[#(#rules),*])))
            }
            Utility::Native(path) => quote!((#name, ::rui::__private::Utility::Native(#path))),
        });
    quote! { static __RUI_UTILITIES: ::rui::__private::Utilities = &[#(#entries),*]; }
}

pub fn module(component: &Component, table: Option<TokenStream>) -> TokenStream {
    let before = &component.before;
    let after = &component.after;
    let props = component.implicit_props.then(|| {
        quote!(
            #[derive(Default)]
            pub struct Props {}
        )
    });
    let table = table.map(|table| {
        let path = &component.source_path;
        quote!(#table let __rui_source = #path;)
    });
    let locals = &component.locals;
    let view = call(&component.root, quote!(returned));
    let body = if let Some(state) = &component.state {
        let init = match &component.init {
            Some(name) => quote_spanned!(name.span()=> self::#name),
            None => {
                quote_spanned!(state.span()=> |_| <#state as ::core::default::Default>::default())
            }
        };
        quote_spanned! {state.span()=>
            __scope.with_state(props, #init, |state: &#state, props, __scope, __owner| { #(#locals)* #view })
        }
    } else {
        quote! { #(#locals)* #view }
    };
    quote! {
        #(#before)*
        #props
        #[allow(unused_variables)]
        pub fn render(__scope: &mut ::rui::__private::Scope<'_>, props: Props) -> ::rui::__private::View {
            #table
            #body
        }
        #(#after)*
    }
}

fn call(call: &Call, method: TokenStream) -> TokenStream {
    let Call {
        tag,
        site,
        target,
        imported,
        fields,
    } = call;
    let fields = fields.iter().map(|field| {
        let name = &field.name;
        let value = match &field.value {
            None => quote!(::core::option::Option::None),
            Some(value) => {
                let expr = binding(value);
                match (field.optional, value) {
                    // Forward either Callback<T> or an existing Option<Callback<T>>.
                    (true, Binding::Event(Handler::Forward(_))) => {
                        quote_spanned!(name.span()=> ::core::convert::Into::into(#expr))
                    }
                    (true, _) => quote!(::core::option::Option::Some(#expr)),
                    (false, _) => expr,
                }
            }
        };
        quote_spanned! {name.span()=> #name: #value }
    });
    // `use` imports the type and, only for opt-in components, a macro of the
    // same name. The outer fallback preserves ordinary Rust struct diagnostics.
    let props = if *imported {
        quote_spanned! {tag.span()=> {
            #[allow(unused_imports)]
            use ::rui::__private::literal_props as __RuiProps;
            {
                use #target::Props as __RuiProps;
                __RuiProps!(__RuiProps { #(#fields),* })
            }
        }}
    } else {
        quote_spanned!(tag.span()=> #target::Props { #(#fields),* })
    };
    // Evaluate all fields (including slot content) in the declaring scope.
    quote_spanned! {tag.span()=> {
        let __props = #props;
        __scope.#method(#site, #target::render, __props)
    }}
}

fn binding(value: &Binding) -> TokenStream {
    match value {
        Binding::Value(Expr::Lit(lit)) if matches!(lit.lit, Lit::Str(_)) => {
            quote_spanned!(lit.span()=> #lit.into())
        }
        Binding::Value(expr) => quote!(#expr),
        Binding::Text(expr) => quote_spanned!(expr.span()=> (#expr).to_string()),
        Binding::Event(Handler::Forward(expr)) => quote_spanned!(expr.span()=> (#expr).clone()),
        Binding::Event(Handler::Method(method)) => {
            quote_spanned!(method.span()=> ::rui::__private::bind(&__owner, #method, ()))
        }
        Binding::Event(Handler::Capture(call)) => {
            let method = &call.func;
            let args = call.args.iter();
            quote_spanned! {method.span()=> ::rui::__private::bind(&__owner, #method, (#((#args).to_owned(),)*)) }
        }
        Binding::Children(nodes) if nodes.is_empty() => quote!(::rui::Children::default()),
        Binding::Children(nodes) => {
            let size = nodes.len();
            let body = children(nodes);
            quote! {{
                let mut __nodes = ::rui::Children::with_capacity(#size);
                #body
                __nodes
            }}
        }
        Binding::Styles(plan) => {
            if plan
                .iter()
                .all(|op| matches!(op, StyleOp::Static(..) | StyleOp::Native(_)))
            {
                let rules = plan.iter().map(|op| match op {
                    StyleOp::Static(rules, _) => {
                        quote! { #(::rui::__private::Rule::Builtin(#rules),)* }
                    }
                    StyleOp::Native(path) => quote! { ::rui::__private::Rule::Native(#path), },
                    _ => unreachable!("only static rules can be borrowed"),
                });
                // Reading a static fn pointer prevents implicit array promotion.
                return quote!(::rui::Styles::from_static(const { &[#(#rules)*] }));
            }
            let dynamic = plan.iter().any(|op| matches!(op, StyleOp::Dynamic(_)));
            let origin = |span: proc_macro2::Span| {
                let at = span.start();
                let (line, column) = (at.line, at.column + 1);
                quote! { .at(__rui_source, #line, #column) }
            };
            let ops = plan.iter().map(|op| match op {
                StyleOp::Static(rules, span) => {
                    // A later dynamic expression may resolve to a native transform.
                    let at = (dynamic && rules.iter().any(|r| r.is_button_state()))
                        .then(|| origin(*span));
                    quote! { #at .extend(&[#(#rules),*]) }
                }
                StyleOp::Native(path) => quote! { .native(#path) },
                StyleOp::Dynamic(expr) => {
                    let at = origin(expr.span());
                    quote_spanned! {expr.span()=> #at .dynamic(&(#expr), __RUI_UTILITIES) }
                }
                StyleOp::Color(property, span, value) => {
                    quote_spanned! {*span=> .inline_color(#property, #value) }
                }
                StyleOp::Inline(property, span, value) => {
                    quote_spanned! {*span=> .inline(#property, #value) }
                }
            });
            quote!(::rui::Styles::default() #(#ops)*)
        }
    }
}

fn children(nodes: &[Node]) -> TokenStream {
    nodes.iter().map(|node| match node {
        Node::Text(text) => quote! { __nodes.push(::rui::__private::text(#text)); },
        Node::Expression(expr) => quote_spanned! {expr.span()=> __nodes.push(::rui::__private::text((#expr).to_string())); },
        Node::Slot { field, fallback } => {
            let body = children(fallback);
            let insert = if fallback.is_empty() {
                quote! { __nodes.extend(__slot); }
            } else {
                quote! { if __slot.is_empty() { #body } else { __nodes.extend(__slot); } }
            };
            quote_spanned! {field.span()=> {
                let __slot: ::rui::Children = props.#field;
                #insert
            }}
        }
        Node::Call(child) => {
            let elem = call(child, quote!(child));
            quote! { __nodes.push(#elem); }
        }
        Node::If { condition, yes, no } => {
            let yes = children(yes);
            let alternate = (!no.is_empty()).then(|| {
                let body = children(no);
                quote!(else { #body })
            });
            quote! { if #condition { #yes } #alternate }
        }
        Node::Presence { site, binding, show, policy, body } => {
            let body = children(body);
            let policy = policy.as_ref().map_or_else(|| quote!(::rui::motion::default_presence()), |p| quote!(#p));
            quote_spanned! {show.span()=> {
                let #binding = __scope.presence(#site, #show, #policy);
                if #binding.should_render() { #body }
            }}
        }
        Node::Provide { value, body } => {
            let body = children(body);
            quote_spanned! {value.span()=> ::rui::provide(#value, || { #body }); }
        }
        Node::Each { site, iterable, item, key, body } => {
            let body = children(body);
            quote_spanned! {iterable.span()=> __nodes.extend(__scope.rows(#site,
                ::core::iter::IntoIterator::into_iter(#iterable).map(|#item| ((#key).to_string(), #item)),
                |__scope, #item, __nodes| { #body }
            )); }
        }
    }).collect()
}
