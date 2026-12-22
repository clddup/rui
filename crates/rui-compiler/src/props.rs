//! Lower declaration-side defaults without inspecting imports or loading another crate.
use syn::{Attribute, Error, Expr, Item, Meta, Result, parse_quote, visit::Visit};

fn marker(attr: &Attribute) -> bool {
    let path = attr.path();
    path.leading_colon.is_none()
        && path.segments.len() == 2
        && path.segments[0].ident == "rui"
        && path.segments[1].ident == "default"
}

pub fn lower_defaults(script: &mut Vec<Item>) -> Result<()> {
    let mut enabled = false;
    for item in script.iter_mut() {
        if let Item::Struct(props) = item
            && props.ident == "Props"
        {
            for field in &mut props.fields {
                let mut found = false;
                for attr in field.attrs.iter_mut().filter(|attr| marker(attr)) {
                    if field.ident.is_none() || found {
                        return Err(Error::new_spanned(
                            attr,
                            "expected one #[rui::default] per named Props field",
                        ));
                    }
                    *attr = match &attr.meta {
                        Meta::Path(_) => parse_quote!(#[builder(default)]),
                        Meta::List(_) => {
                            let value = attr.parse_args::<Expr>()?;
                            parse_quote!(#[builder(default = #value)])
                        }
                        _ => {
                            return Err(Error::new_spanned(
                                attr,
                                "expected #[rui::default] or #[rui::default(expression)]",
                            ));
                        }
                    };
                    found = true;
                    enabled = true;
                }
            }
            if enabled {
                if let Some(field) = props
                    .fields
                    .iter()
                    .find(|f| f.ident.as_ref().is_some_and(|i| i == "finish_props"))
                {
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
        script.push(parse_quote!(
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
