//! Lower declaration-side defaults without inspecting imports or loading another crate.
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
    /// A possible spelling for completion, not a type or replay guarantee.
    pub event: Option<String>,
}

pub struct PropDefault<'a> {
    pub marker: &'a Attribute,
    /// None means the bare marker, not an absent default.
    pub value: Option<Expr>,
    index: usize,
}

/// Read one field of an original Props declaration, without evaluating a default.
pub fn describe_prop(field: &Field) -> Result<PropField<'_>> {
    let mut default = None;
    for (index, attr) in field.attrs.iter().enumerate().filter(|(_, a)| marker(a)) {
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
            index,
        });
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
        event,
    })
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
        && path.segments[1].ident.unraw() == "default"
}

pub fn lower_defaults(items: &mut Vec<Item>) -> Result<()> {
    let mut enabled = false;
    for item in items.iter_mut() {
        if let Item::Struct(props) = item
            && props.ident.unraw() == "Props"
        {
            let mut has_defaults = false;
            for field in &mut props.fields {
                if let Some(PropDefault { index, value, .. }) = describe_prop(field)?.default {
                    field.attrs[index] = match value {
                        None => parse_quote!(#[builder(default)]),
                        Some(value) => parse_quote!(#[builder(default = #value)]),
                    };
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
    if enabled {
        items.push(parse_quote!(
            #[doc(hidden)]
            pub use ::rui::__private::builder_props as Props;
        ));
    }
    Ok(())
}

struct Misplaced(Option<Error>);
impl<'ast> Visit<'ast> for Misplaced {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        if self.0.is_none() && marker(attr) {
            self.0 = Some(Error::new_spanned(
                attr,
                "#[rui::default] requires a named field of the top-level Props struct",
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
