//! Lower declaration-side field policies without inspecting imports or loading another crate.
use syn::ext::IdentExt;
use syn::{
    Attribute, Error, Expr, Field, GenericArgument, Ident, Item, Meta, PathArguments, Result, Type,
    parse_quote, visit::Visit,
};

/// Declaration syntax before builder lowering. The identifier (without r#),
/// type and marker retain their source spans. No imports or macros are resolved.
pub struct PropField<'a> {
    pub name: Option<Ident>,
    pub ty: &'a Type,
    pub default: Option<PropDefault<'a>>,
    pub text: Option<&'a Attribute>,
    pub optional: Option<&'a Attribute>,
    /// A possible spelling for completion, not a type or replay guarantee.
    pub event: Option<String>,
}

pub struct PropDefault<'a> {
    pub marker: &'a Attribute,
    /// None means the bare marker, not an absent default.
    pub value: Option<Expr>,
}

/// Read one field of an original Props declaration, without evaluating a default.
pub fn describe_prop(field: &Field) -> Result<PropField<'_>> {
    let mut default = None;
    let mut text = None;
    let mut optional = None;
    for attr in field.attrs.iter().filter(|a| marker(a)) {
        let name = attr.path().segments[1].ident.unraw();
        if name != "default" {
            if field.ident.is_none() || !matches!(attr.meta, Meta::Path(_)) {
                return Err(Error::new_spanned(
                    attr,
                    format!("expected #[rui::{name}] on a named Props field"),
                ));
            }
            let slot = if name == "text" {
                &mut text
            } else {
                &mut optional
            };
            if slot.replace(attr).is_some() {
                return Err(Error::new_spanned(
                    attr,
                    format!("duplicate #[rui::{name}]"),
                ));
            }
            continue;
        }
        if field.ident.is_none() || default.is_some() {
            return Err(Error::new_spanned(
                attr,
                "expected one #[rui::default] per named Props field",
            ));
        }
        let value = match &attr.meta {
            Meta::Path(_) => None,
            Meta::List(_) => Some(attr.parse_args::<Expr>()?),
            _ => {
                return Err(Error::new_spanned(
                    attr,
                    "expected #[rui::default] or #[rui::default(expression)]",
                ));
            }
        };
        default = Some(PropDefault {
            marker: attr,
            value,
        });
    }
    if let Some(attr) = optional {
        if default.is_some() || text.is_some() {
            return Err(Error::new_spanned(
                attr,
                "#[rui::optional] cannot be combined with default or text",
            ));
        }
        if optional_callback(&field.ty).is_none() {
            return Err(Error::new_spanned(
                &field.ty,
                "#[rui::optional] requires Option<Callback> or Option<Callback<T>>",
            ));
        }
    }
    if text.is_some()
        && !matches!(&field.ty, Type::Path(p) if p.qself.is_none()
        && (p.path.is_ident("String") || p.path.segments.iter().map(|s| &s.ident).eq(["std","string","String"])))
    {
        return Err(Error::new_spanned(
            &field.ty,
            "#[rui::text] requires String",
        ));
    }
    if (text.is_some() || optional.is_some())
        && let Some(attr) = field.attrs.iter().find(|a| a.path().is_ident("builder"))
    {
        return Err(Error::new_spanned(
            attr,
            "use the Rui field marker without an additional builder attribute",
        ));
    }
    let name = field.ident.as_ref().map(IdentExt::unraw);
    let event = name
        .as_ref()
        .filter(|_| callback(&field.ty))
        .and_then(|ident| event_name(&ident.to_string()));
    Ok(PropField {
        name,
        ty: &field.ty,
        default,
        text,
        optional,
        event,
    })
}

// Rust verifies the actual type in the declaring crate, including shadowed names.
fn optional_callback(ty: &Type) -> Option<&PathArguments> {
    let Type::Path(outer) = ty else { return None };
    let option = outer.path.segments.last()?;
    let PathArguments::AngleBracketed(args) = &option.arguments else {
        return None;
    };
    if outer.qself.is_some() || option.ident != "Option" || args.args.len() != 1 {
        return None;
    }
    let GenericArgument::Type(Type::Path(inner)) = args.args.first()? else {
        return None;
    };
    let cb = inner.path.segments.last()?;
    if inner.qself.is_some() || cb.ident != "Callback" {
        return None;
    }
    match &cb.arguments {
        PathArguments::None => Some(&cb.arguments),
        PathArguments::AngleBracketed(a)
            if a.args.len() == 1 && matches!(a.args.first(), Some(GenericArgument::Type(_))) =>
        {
            Some(&cb.arguments)
        }
        _ => None,
    }
}

fn callback(ty: &Type) -> bool {
    let Type::Path(path) = ty else { return false };
    let Some(last) = path.path.segments.last() else {
        return false;
    };
    if last.ident.unraw() == "Option"
        && let PathArguments::AngleBracketed(args) = &last.arguments
        && let Some(GenericArgument::Type(inner)) = args.args.first()
    {
        return callback(inner);
    }
    last.ident.unraw() == "Callback"
}

/// Offer event sugar only when the compiler maps it back to this exact field.
pub fn event_name(name: &str) -> Option<String> {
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
    (crate::attribute_field(&label) == name).then_some(label)
}

fn marker(attr: &Attribute) -> bool {
    let path = attr.path();
    path.segments.len() == 2
        && path.segments[0].ident.unraw() == "rui"
        && matches!(
            path.segments[1].ident.unraw().to_string().as_str(),
            "default" | "text" | "optional"
        )
}

pub fn lower_defaults(items: &mut Vec<Item>) -> Result<Vec<Ident>> {
    let mut enabled = false;
    let mut text_fields = Vec::new();
    let mut checks = Vec::<Item>::new();
    for item in items.iter_mut() {
        if let Item::Struct(props) = item
            && props.ident.unraw() == "Props"
        {
            let mut has_defaults = false;
            for field in &mut props.fields {
                let prop = describe_prop(field)?;
                let ty = &field.ty;
                let expected: Option<Type> = if prop.text.is_some() {
                    text_fields.push(prop.name.expect("named text field"));
                    Some(parse_quote!(::std::string::String))
                } else if prop.optional.is_some() {
                    let args = optional_callback(ty).unwrap();
                    Some(parse_quote!(::core::option::Option<::rui::Callback #args>))
                } else {
                    None
                };
                if let Some(expected) = expected {
                    checks.push(parse_quote!(const _: fn(#ty) -> #expected = |value| value;));
                    has_defaults = true;
                }
                let optional = prop.optional.is_some();
                let default = prop.default.map(|d| d.value);
                field.attrs.retain(|attr| !marker(attr));
                if optional {
                    field
                        .attrs
                        .push(parse_quote!(#[builder(default, setter(into))]));
                }
                if let Some(value) = default {
                    field.attrs.push(match value {
                        None => parse_quote!(#[builder(default)]),
                        Some(value) => parse_quote!(#[builder(default = #value)]),
                    });
                    has_defaults = true;
                }
            }
            if has_defaults {
                enabled = true;
                if let Some(field) = props.fields.iter().find(|f| {
                    f.ident
                        .as_ref()
                        .is_some_and(|i| i.unraw() == "finish_props")
                }) {
                    return Err(Error::new_spanned(
                        &field.ident,
                        "finish_props is reserved for defaultable Props",
                    ));
                }
                props
                    .attrs
                    .push(parse_quote!(#[derive(::rui::__private::typed_builder::TypedBuilder)]));
                props.attrs.push(parse_quote!(#[builder(crate_module_path = ::rui::__private::typed_builder, build_method(name = finish_props))]));
            }
        }
        let mut check = Misplaced(None);
        check.visit_item(item);
        if let Some(error) = check.0 {
            return Err(error);
        }
    }
    items.extend(checks);
    if enabled && text_fields.is_empty() {
        items.push(parse_quote!(
            #[doc(hidden)]
            pub use ::rui::__private::builder_props as Props;
        ));
    }
    Ok(text_fields)
}

struct Misplaced(Option<Error>);

/// `macro_export` uses the crate's root namespace. Distinguish components
/// with the same filename under different module paths.
pub(super) fn text_macro(component: &crate::ir::Component) -> proc_macro2::TokenStream {
    use quote::{format_ident, quote};
    use std::hash::{DefaultHasher, Hash, Hasher};
    let fields = &component.text_fields;
    if fields.is_empty() {
        return quote!();
    }
    let mut hash = DefaultHasher::new();
    component.source_path.hash(&mut hash);
    let name = format_ident!("__rui_text_props_{:016x}", hash.finish());
    quote! {
        #[doc(hidden)]
        #[macro_export]
        macro_rules! #name {
            (__RuiTextProps { $($field:ident: $value:expr),* $(,)? }) => {{
                #[allow(unused_macros)]
                macro_rules! __rui_convert {
                    #((#fields, $expr:expr) => { __rui_read_text!(#fields, $expr) };)*
                    ($other:ident, $expr:expr) => { $expr };
                }
                __RuiTextProps::builder()$(.$field(__rui_convert!($field, $value)))*.finish_props()
            }};
            ($ty:ident { $($field:ident: $value:expr),* $(,)? }) => {
                $ty::builder()$(.$field($value))*.finish_props()
            };
        }
        #[doc(hidden)]
        pub use #name as Props;
    }
}
impl<'ast> Visit<'ast> for Misplaced {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        if self.0.is_none() && marker(attr) {
            self.0 = Some(Error::new_spanned(
                attr,
                format!(
                    "#[rui::{}] requires a named field of the top-level Props struct",
                    attr.path().segments[1].ident
                ),
            ));
        }
    }
}

#[test]
fn description_preserves_raw_spans_and_matches_lowering_without_evaluation() {
    use syn::spanned::Spanned;
    let source = "pub struct r#Props {
        #[::r#rui::r#default(make!())] pub r#on_save: ::rui::r#Callback<u32>,
        pub other: Option<String>,
    } fn Panel() -> View { return (<div/>); }";
    let parsed = rui_syntax::parse(source).unwrap();
    let Item::Struct(props) = &parsed.items[0] else {
        panic!()
    };
    let mut fields = props.fields.iter().map(describe_prop);
    let field = fields.next().unwrap().unwrap();
    let name = field.name.unwrap();
    assert_eq!(name, "on_save");
    assert_eq!(&source[name.span().byte_range()], "r#on_save");
    assert_eq!(field.event.as_deref(), Some("onSave"));
    assert_eq!(
        &source[field.ty.span().byte_range()],
        "::rui::r#Callback<u32>"
    );
    let marker = field.default.unwrap();
    assert_eq!(
        &source[marker.marker.span().byte_range()],
        "#[::r#rui::r#default(make!())]"
    );
    assert!(matches!(marker.value, Some(Expr::Macro(_))));
    assert!(fields.next().unwrap().unwrap().default.is_none());
    let compiler = crate::Compiler::default();
    assert!(!compiler.analyze(source).unwrap().implicit_props);
    let duplicate = source.replace("pub r#on_save", "#[rui::default] pub r#on_save");
    let error = compiler.analyze(&duplicate).err().unwrap();
    assert_eq!(
        error.span().byte_range().start,
        duplicate.find("#[rui::default]").unwrap()
    );
}
