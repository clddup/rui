//! Consume component-level attributes before emitting Rust. Only the signature
//! shape is inspected here; rustc checks output types and trait bounds.
use crate::ir::RetainedHeight;
use syn::ext::IdentExt;
use syn::{
    Attribute, Error, FnArg, Ident, Item, Meta, Result, ReturnType, Signature, Type, visit::Visit,
};

fn marker(attr: &Attribute) -> Option<Ident> {
    hook_path(attr.path())
}

fn hook_path(path: &syn::Path) -> Option<Ident> {
    if path.segments.len() != 2 || path.segments[0].ident.unraw() != "rui" {
        return None;
    }
    let name = path.segments[1].ident.unraw();
    (name == "init" || name == "project" || name == "retained").then_some(name)
}

fn conditional_hook(meta: &Meta) -> bool {
    if !meta
        .path()
        .get_ident()
        .is_some_and(|id| id.unraw() == "cfg_attr")
    {
        return false;
    }
    let Meta::List(args) = meta else {
        return false;
    };
    // The first argument is a cfg predicate, not an attribute (e.g. true,
    // false). Do not try to parse or evaluate it as syn::Meta on the host.
    args.parse_args_with(|input: syn::parse::ParseStream| {
        while !input.peek(syn::Token![,]) {
            input.parse::<proc_macro2::TokenTree>()?;
        }
        input.parse::<syn::Token![,]>()?;
        syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated(input)
    })
    .is_ok_and(|attrs| {
        attrs
            .iter()
            .any(|field| hook_path(field.path()).is_some() || conditional_hook(field))
    })
}

fn unconditional(attrs: &[Attribute]) -> Result<()> {
    if attrs.iter().any(|attr| marker(attr).is_some())
        && let Some(attr) = attrs.iter().find(|a| {
            a.path().get_ident().is_some_and(|id| {
                let id = id.unraw();
                id == "cfg" || id == "cfg_attr"
            })
        })
    {
        return Err(Error::new_spanned(
            attr,
            "Rui hooks cannot share an item with cfg or cfg_attr",
        ));
    }
    Ok(())
}

#[derive(Default)]
pub struct Hooks {
    pub init: Option<Ident>,
    pub project: Option<Ident>,
    pub retained_height: Option<RetainedHeight>,
}

pub fn extract(items: &mut [Item], stateful: bool) -> Result<Hooks> {
    let mut hooks = Hooks::default();
    for item in items {
        if let Item::Struct(props) = item
            && props.ident.unraw() == "Props"
        {
            unconditional(&props.attrs)?;
            while let Some(index) = props
                .attrs
                .iter()
                .position(|attr| marker(attr).is_some_and(|name| name == "retained"))
            {
                let attr = props.attrs.remove(index);
                if hooks.retained_height.is_some() {
                    return Err(Error::new_spanned(attr, "duplicate #[rui::retained]"));
                }
                hooks.retained_height = Some(retained_height(&attr, &props.fields)?);
            }
        }
        if let Item::Fn(function) = item {
            unconditional(&function.attrs)?;
            let mut seen = None;
            while let Some(index) = function.attrs.iter().position(|attr| {
                matches!(attr.style, syn::AttrStyle::Outer)
                    && marker(attr).is_some_and(|name| name != "retained")
            }) {
                let attr = function.attrs.remove(index);
                let name = marker(&attr).unwrap();
                let fail = |message| Error::new_spanned(&attr, message);
                if !matches!(attr.meta, Meta::Path(_)) {
                    return Err(fail(format!("expected bare #[rui::{name}]")));
                }
                if !stateful {
                    return Err(fail(format!("#[rui::{name}] requires struct State")));
                }
                let entry = if name == "init" {
                    &mut hooks.init
                } else {
                    &mut hooks.project
                };
                if entry.replace(function.sig.ident.clone()).is_some() {
                    return Err(fail(format!("duplicate #[rui::{name}]")));
                }
                if seen.replace(name == "project").is_some() {
                    return Err(fail(
                        "#[rui::init] and #[rui::project] require different functions".into(),
                    ));
                }
            }
            if seen == Some(true) {
                check_projection(&function.sig)?;
            } else if seen == Some(false) {
                check_initializer(&function.sig)?;
            }
        }
        let mut misplaced = Misplaced(None);
        misplaced.visit_item(item);
        if let Some(error) = misplaced.0 {
            return Err(error);
        }
    }
    Ok(hooks)
}

fn retained_height(attr: &Attribute, fields: &syn::Fields) -> Result<RetainedHeight> {
    const EXPECTED: &str = "expected a positive integer pixel height or props.<NonZeroU16 field> in #[rui::retained(height = ...)]";
    let mut height = None;
    if !matches!(attr.meta, Meta::List(_)) {
        return Err(Error::new_spanned(attr, EXPECTED));
    }
    attr.parse_nested_meta(|arg| {
        if !arg.path.is_ident("height") || height.is_some() {
            return Err(arg.error(EXPECTED));
        }
        let input = arg.value()?;
        if input.peek(syn::Ident) {
            let base = input.parse::<Ident>()?;
            if base != "props" {
                return Err(Error::new_spanned(base, EXPECTED));
            }
            input.parse::<syn::Token![.]>()?;
            let name = input.parse::<Ident>()?;
            let field = fields
                .iter()
                .find(|f| {
                    f.ident
                        .as_ref()
                        .is_some_and(|id| id.unraw() == name.unraw())
                })
                .ok_or_else(|| {
                    Error::new_spanned(&name, "unknown retained height field on Props")
                })?;
            if field.attrs.iter().any(|attr| {
                attr.path()
                    .get_ident()
                    .is_some_and(|id| matches!(id.unraw().to_string().as_str(), "cfg" | "cfg_attr"))
            }) {
                return Err(Error::new_spanned(
                    name,
                    "retained height field must be unconditional",
                ));
            }
            height = Some(RetainedHeight::Prop(name));
            return Ok(());
        }
        let value = input
            .parse::<syn::LitInt>()
            .map_err(|_| arg.error(EXPECTED))?;
        // GPUI px uses f32. Never silently round a requested box height.
        let pixels = value.base10_parse::<u32>()?;
        if !value.suffix().is_empty()
            || pixels == 0
            || f64::from(pixels as f32) != f64::from(pixels)
        {
            return Err(Error::new_spanned(value, EXPECTED));
        }
        height = Some(RetainedHeight::Pixels(pixels));
        Ok(())
    })?;
    height.ok_or_else(|| Error::new_spanned(attr, EXPECTED))
}

fn hook_signature(sig: &Signature, input: &str) -> bool {
    sig.asyncness.is_none()
        && sig.unsafety.is_none()
        && sig.abi.is_none()
        && sig.variadic.is_none()
        && sig.generics.lt_token.is_none()
        && sig.generics.where_clause.is_none()
        && sig.inputs.len() == 1
        && matches!(sig.inputs.first(), Some(FnArg::Typed(arg))
        if matches!(arg.ty.as_ref(), Type::Reference(r) if r.mutability.is_none()
            && r.lifetime.as_ref().is_none_or(|l| l.ident == "_")
            && matches!(r.elem.as_ref(), Type::Path(p) if p.qself.is_none() && p.path.is_ident(input))))
}

fn check_initializer(sig: &Signature) -> Result<()> {
    if !hook_signature(sig, "Props")
        || !matches!(&sig.output, ReturnType::Type(_, ty)
        if matches!(ty.as_ref(), Type::Path(p) if p.qself.is_none() && p.path.is_ident("State")))
    {
        return Err(Error::new_spanned(
            sig,
            "#[rui::init] expects a synchronous fn(&Props) -> State",
        ));
    }
    Ok(())
}

fn check_projection(sig: &Signature) -> Result<()> {
    // A reference returned with lifetime elision borrows the model. Do not
    // reject shared &'static constants. rustc checks aliases and nested types.
    let output = match &sig.output {
        ReturnType::Default => false,
        ReturnType::Type(_, ty) => match ty.as_ref() {
            Type::Reference(r) => {
                r.mutability.is_none() && r.lifetime.as_ref().is_some_and(|l| l.ident == "static")
            }
            _ => true,
        },
    };
    if !hook_signature(sig, "State") || !output {
        return Err(Error::new_spanned(
            sig,
            "#[rui::project] expects a synchronous fn(&State) -> Output where Output: PartialEq + 'static",
        ));
    }
    Ok(())
}

#[derive(Default)]
pub struct Misplaced(pub Option<Error>);

impl<'ast> Visit<'ast> for Misplaced {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        if self.0.is_none() && conditional_hook(&attr.meta) {
            self.0 = Some(Error::new_spanned(
                attr,
                "Rui hooks cannot appear inside cfg_attr",
            ));
        }
        if self.0.is_none()
            && let Some(name) = marker(attr)
        {
            let target = if name == "retained" {
                "the top-level Props struct"
            } else {
                "a top-level function"
            };
            self.0 = Some(Error::new_spanned(
                attr,
                format!("#[rui::{name}] requires {target}"),
            ));
        }
    }
}
