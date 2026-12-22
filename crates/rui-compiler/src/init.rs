use syn::{Attribute, Error, Ident, Item, Meta, Result, visit::Visit};

fn marker(attr: &Attribute) -> bool {
    let path = attr.path();
    path.leading_colon.is_none()
        && path.segments.len() == 2
        && path.segments[0].ident == "rui"
        && path.segments[1].ident == "init"
}

/// Consume only the top-level marker. Rust checks the function against
/// `fn(&Props) -> State`, including type aliases and visibility.
pub fn extract(script: &mut [Item], stateful: bool) -> Result<Option<Ident>> {
    let mut init = None;
    for item in script {
        if let Item::Fn(function) = item {
            while let Some(index) = function
                .attrs
                .iter()
                .position(|attr| matches!(attr.style, syn::AttrStyle::Outer) && marker(attr))
            {
                let attr = function.attrs.remove(index);
                if !matches!(attr.meta, Meta::Path(_)) {
                    return Err(Error::new_spanned(attr, "expected bare #[rui::init]"));
                }
                if !stateful {
                    return Err(Error::new_spanned(
                        attr,
                        "#[rui::init] requires struct State",
                    ));
                }
                if init.replace(function.sig.ident.clone()).is_some() {
                    return Err(Error::new_spanned(attr, "duplicate #[rui::init]"));
                }
            }
        }
        let mut misplaced = Misplaced(None);
        misplaced.visit_item(item);
        if let Some(error) = misplaced.0 {
            return Err(error);
        }
    }
    Ok(init)
}

struct Misplaced(Option<Error>);

impl<'ast> Visit<'ast> for Misplaced {
    fn visit_attribute(&mut self, attr: &'ast Attribute) {
        if self.0.is_none() && marker(attr) {
            self.0 = Some(Error::new_spanned(
                attr,
                "#[rui::init] requires a top-level function",
            ));
        }
    }
}
