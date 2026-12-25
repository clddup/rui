//! Rust backend. All targets follow the same component calling convention.
use crate::ir::*;
use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use syn::spanned::Spanned;
use syn::{Expr, Lit};

mod button;
mod content;
mod plan;
mod styled;
mod values;
use plan::Plan;
use values::Text;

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

/// Decision from the exact plan consumed by the Rust backend, not a runtime
/// cache-hit counter. The span identifies the first refusal or accepted root.
#[derive(Debug)]
pub struct Optimization {
    pub span: proc_macro2::Span,
    pub reason: &'static str,
    pub stateful: bool,
    pub projected: bool,
    pub retained: bool,
    pub routed_click: bool,
    pub automatic_texts: usize,
    /// Value-only string sites on the ordinary notification path, not views.
    pub text_values: usize,
    /// Marked declarations, potential reads (resolved by the recipient) and
    /// explicit editor transfers. None of these measure heap allocations.
    pub text_fields: usize,
    pub text_candidates: usize,
    pub owned_values: usize,
}

pub fn module(
    component: &Component,
    table: Option<TokenStream>,
    compiler: &crate::Compiler,
) -> syn::Result<(TokenStream, Optimization)> {
    let mut sites = content::TextSites::default();
    content::validate(&component.root, &mut sites)?;
    let text_props = crate::props::text_macro(component);
    let before = &component.before;
    let after = &component.after;
    let props = component.implicit_props.then(|| {
        quote!(
            #[derive(Default, Clone)]
            pub struct Props {}
        )
    });
    let table = table.map(|table| {
        let path = &component.source_path;
        quote!(#table let __rui_source = #path;)
    });
    let locals = &component.locals;
    let plan = Plan::analyze(component, compiler);
    let (span, reason) = plan
        .as_ref()
        .err()
        .copied()
        .unwrap_or((component.root.tag.span(), "automatic text"));
    let plan = plan.ok();
    let text = Text::new(component, compiler, plan.as_ref());
    let view = call(&component.root, quote!(returned), Some(&text));
    let text_values = text.count();
    let button_inputs = button::inputs(component, compiler);
    let decision = Optimization {
        routed_click: button_inputs.is_some(),
        span,
        reason,
        stateful: component.state.is_some(),
        projected: component.project.is_some(),
        retained: component.retained_height.is_some(),
        automatic_texts: plan.as_ref().map_or(0, Plan::len),
        text_values,
        text_fields: component.text_fields.len(),
        text_candidates: sites.candidates,
        owned_values: sites.owned,
    };
    let body = if let Some(state) = &component.state {
        let init = match &component.init {
            Some(name) => quote_spanned!(name.span()=> self::#name),
            None => {
                quote_spanned!(state.span()=> |_| <#state as ::core::default::Default>::default())
            }
        };
        if let Some(project) = &component.project {
            quote_spanned! {project.span()=>
                __scope.with_projection::<_, #state, _>(props, #init, self::#project,
                    |view, props, __scope, __owner| { #(#locals)* #view })
            }
        } else if let Some(plan) = plan {
            let setup = plan.setup();
            quote_spanned! {state.span()=>
                __scope.with_bindings(props, #init, #setup, |state: &#state, props, __scope, __owner, __rui_frame| { #view })
            }
        } else if text_values > 0 {
            quote_spanned! {state.span()=>
                __scope.with_text_values(props, #init, #text_values,
                    |state: &#state, props, __scope, __owner, __rui_values| { #(#locals)* #view })
            }
        } else {
            quote_spanned! {state.span()=>
                __scope.with_state(props, #init, |state: &#state, props, __scope, __owner| { #(#locals)* #view })
            }
        }
    } else {
        quote! { #(#locals)* #view }
    };
    let body = match &component.retained_height {
        Some(height) => {
            let height = match height {
                RetainedHeight::Pixels(pixels) => {
                    let value = *pixels as f32;
                    quote!(#value)
                }
                RetainedHeight::Prop(name) => quote_spanned! {name.span()=> {
                    let __height: ::core::num::NonZeroU16 = props.#name;
                    ::core::primitive::f32::from(__height.get())
                }},
            };
            let render = quote!(|__scope, props: Props| { #table #body });
            if let Some(names) = button_inputs {
                let comparisons = names.iter().map(|name| quote!(a.#name==b.#name));
                let compare = if names.is_empty() {
                    quote!(|_: &Props, _: &Props| true)
                } else {
                    quote!(|a:&Props, b:&Props| #(#comparisons)&&*)
                };
                // A Drop impl in another module could extract or invoke a routed
                // handle. Type-check a partial move without emitting runtime work.
                quote! {{
                    const _:fn(Props)=|p| {let _owned=p.on_click;};
                    __scope.retained_button(#height,#render,props,
                        #compare,
                        |props:&mut Props| &mut props.on_click)
                }}
            } else {
                quote! { __scope.retained_component(#height,#render,props) }
            }
        }
        None => quote!(#table #body),
    };
    Ok((
        quote! {
            #(#before)*
            #props
            #[allow(unused_variables)]
            pub fn render(__scope: &mut ::rui::__private::Scope<'_>, props: Props) -> ::rui::__private::View {
                #body
            }
            #(#after)*
            #text_props
        },
        decision,
    ))
}

fn call(call: &Call, method: TokenStream, plan: Option<&Text>) -> TokenStream {
    if let Some(index) = plan.and_then(|p| p.leaves?.leaf(call.site)) {
        return quote_spanned! {call.tag.span()=> __rui_frame.leaf(#index, __scope) };
    }
    let Call {
        tag,
        site,
        target,
        imported,
        fields,
        ..
    } = call;
    // The imported builder protocol requires `field: value`, even for
    // `<Grid rows={rows}/>`. Only the fallback struct literal sees this lint.
    let literal_lint = (*imported
        && fields.iter().any(|field| {
            matches!(&field.value, Some(Binding::Value(Expr::Path(path)))
            if path.qself.is_none() && path.path.is_ident(&field.name))
        }))
    .then(|| quote!(#[allow(clippy::redundant_field_names)]));
    // prettyplease wraps opaque macro tokens, even between a generated
    // `else` and its opening brace. Limit this to imported slot builders.
    let slot_lint = (*imported
        && fields.iter().any(
            |field| matches!(&field.value, Some(Binding::Children(nodes)) if !nodes.is_empty()),
        ))
    .then(|| quote!(#[allow(clippy::suspicious_else_formatting)]));
    let ordered = content::assembly(call, plan);
    let declaration = ordered.as_ref().map(|_| quote!(let __rui_content;));
    let fields = fields.iter().enumerate().map(|(index, field)| {
        let name = &field.name;
        let value = match &field.value {
            None => quote!(::core::option::Option::None),
            Some(value) => {
                let expr = match (&ordered, value) {
                    (Some(assembly), Binding::Children(_)) => {
                        let index = syn::Index::from(index - assembly.start);
                        if index.index == 0 {
                            let setup = &assembly.setup;
                            quote!({ #setup __rui_content.#index })
                        } else {
                            quote!(__rui_content.#index)
                        }
                    }
                    _ => binding(value, plan, target),
                };
                match (field.optional, value) {
                    // Forward either Callback<T> or an existing Option<Callback<T>>.
                    (true, Binding::Event(Handler::Forward(_) | Handler::Adapt(_))) => {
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
        // Keep the field expressions intact for literal structs, legacy
        // builders and handwritten macros (notably Icon). Only an opt-in
        // declaration consults this invocation's lexical classification.
        let candidates: Vec<_> = fields_for_text(call);
        let (alias, read) = if candidates.is_empty() {
            (quote!(__RuiProps), quote!())
        } else {
            (
                quote!(__RuiTextProps),
                quote! {
                    #[allow(unused_macros)]
                    macro_rules! __rui_read_text {
                        #((#candidates, $v:expr) => {{
                            let __text: &str = &($v);
                            ::std::string::String::from(__text)
                        }};)*
                        ($other:ident, $v:expr) => { $v };
                    }
                },
            )
        };
        quote_spanned! {tag.span()=> {
            #[allow(unused_imports)]
            use ::rui::__private::literal_props as #alias;
            {
                use #target::Props as #alias;
                #read
                #alias!(#alias { #(#fields),* })
            }
        }}
    } else {
        quote_spanned!(tag.span()=> #target::Props { #(#fields),* })
    };
    // Evaluate all fields (including slot content) in the declaring scope.
    quote_spanned! {tag.span()=> {
        #declaration
        #literal_lint
        #slot_lint
        let __props = #props;
        __scope.#method(#site, #target::render, __props)
    }}
}

fn fields_for_text(call: &Call) -> Vec<&syn::Ident> {
    call.fields
        .iter()
        .filter_map(|f| matches!(f.value, Some(Binding::TextCandidate(_))).then_some(&f.name))
        .collect()
}

fn binding(value: &Binding, plan: Option<&Text>, target: &syn::Path) -> TokenStream {
    match value {
        Binding::Value(Expr::Lit(lit)) if matches!(lit.lit, Lit::Str(_)) => {
            quote_spanned!(lit.span()=> #lit.into())
        }
        Binding::Value(expr) | Binding::TextCandidate(expr) | Binding::OwnedValue(expr) => {
            quote!(#expr)
        }
        Binding::Borrowed(expr) => {
            quote_spanned!(expr.span()=> ::core::convert::From::from(&(#expr)))
        }
        Binding::Text(expr) => quote_spanned!(expr.span()=> (#expr).to_string()),
        Binding::Event(Handler::Adapt(expr)) => quote_spanned!(expr.span()=> #expr),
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
            let body = children(nodes, plan);
            // Only the built-in containers guarantee that all their content
            // is mounted. Component slots may be discarded by the receiver.
            let eager = (!["container", "button", "scroll"]
                .iter()
                .any(|name| plan::absolute_builtin(target, name)))
            .then(|| quote! { let __scope = &mut __scope.slot_scope(); });
            quote! {{
                #eager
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
                let rules = styled::static_rules(plan);
                // Reading a static fn pointer prevents implicit array promotion.
                return quote!(::rui::Styles::from_static(const { &[#rules] }));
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

fn children(nodes: &[Node], plan: Option<&Text>) -> TokenStream {
    nodes.iter().map(|node| match node {
        Node::Text(text) => quote! { __nodes.push(::rui::__private::text(#text)); },
        // A literal inside braces is also &'static str. Keep the cheaper
        // SharedString path without changing evaluation of ordinary Rust.
        Node::Expression(expr) if matches!(expr.as_ref(), Expr::Lit(lit) if matches!(lit.lit, Lit::Str(_))) =>
            quote_spanned! {expr.span()=> __nodes.push(::rui::__private::text(#expr)); },
        Node::Expression(expr) => {
            let plain = quote_spanned!(expr.span()=> ::rui::__private::text((#expr).to_string()));
            let value = if let Some(index) = plan.and_then(|p| p.value(expr)) {
                quote_spanned! {expr.span()=>
                    if let ::core::option::Option::Some(__rui_text) = __rui_values.text(#index, &#expr) {
                        ::rui::__private::text(__rui_text)
                    } else {
                        #plain
                    }
                }
            } else {
                plain
            };
            quote_spanned! {expr.span()=> __nodes.push(#value); }
        }
        Node::Slot { field, fallback } => {
            let body = children(fallback, None);
            let insert = if fallback.is_empty() {
                quote! { __nodes.__append(__slot); }
            } else {
                quote! { if __slot.is_empty() { #body } else { __nodes.__append(__slot); } }
            };
            quote_spanned! {field.span()=> {
                let __slot: ::rui::Children = props.#field;
                #insert
            }}
        }
        Node::Call(child) => {
            let elem = call(child, quote!(child), plan);
            quote! { __nodes.push(#elem); }
        }
        Node::If { condition, yes, no } => {
            let yes = children(yes, None);
            let alternate = (!no.is_empty()).then(|| {
                let body = children(no, None);
                quote!(else { #body })
            });
            // Siblings are independent statements. Inside a component's props
            // macro the formatter may otherwise emit `} if` on a single line.
            quote! { if #condition { #yes } #alternate ; }
        }
        Node::Presence { site, binding, show, policy, body } => {
            let body = children(body, None);
            let policy = policy.as_ref().map_or_else(|| quote!(::rui::motion::default_presence()), |p| quote!(#p));
            quote_spanned! {show.span()=> {
                let #binding = __scope.presence(#site, #show, #policy);
                if #binding.should_render() { #body }
            }}
        }
        Node::Provide { comparable, value, body } => {
            let body = children(body, plan);
            if *comparable {
                quote_spanned! {value.span()=> ::rui::provide_eq(#value, || { #body }); }
            } else {
                quote_spanned! {value.span()=> ::rui::provide(#value, || { #body }); }
            }
        }
        Node::Key { site, key, body } => {
            let body = children(body, None);
            quote_spanned! {key.span()=> {
                use ::rui::__private::EncodeRowKey as _;
                #[allow(clippy::borrow_deref_ref)]
                let __encoded = ::rui::__private::RowKey(&(#key)).encode();
                __scope.with_key(#site, __encoded.as_ref(), |__scope| { #body });
            }}
        }
        Node::Each { site, iterable, item, key, body } => {
            let body = children(body, None);
            quote_spanned! {iterable.span()=> __nodes.__append(__scope.rows(#site,
                ::core::iter::IntoIterator::into_iter(#iterable).map(|#item| {
                    use ::rui::__private::EncodeRowKey as _;
                    ({
                        // The key can dereference a borrowed item or access a
                        // field of an owned one. Never move it out of the row.
                        #[allow(clippy::borrow_deref_ref)]
                        let __encoded = ::rui::__private::RowKey(&(#key)).encode();
                        __encoded
                    }, #item)
                }),
                |__scope, #item, __nodes| { #body }
            )); }
        }
    }).collect()
}
