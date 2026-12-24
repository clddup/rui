//! Vocabulary-independent component rules. No default registry or style lookup.
use crate::schema::field_name;
use rui_syntax::{self as ast, Value};
use std::collections::HashSet;
use syn::{Error, Expr, Ident, Item, Result, spanned::Spanned};

/// Check a complete parsed document, preserving attributes for editor queries.
/// Element contracts and styles require the caller's actual Compiler.
pub fn validate_component(source: &ast::Component) -> Result<()> {
    check(&mut source.items.clone(), &source.locals, &source.root).map(|_| ())
}

pub(super) struct Checked {
    pub state: Option<Ident>,
    pub implicit_props: bool,
    pub hooks: crate::hooks::Hooks,
}

pub(super) fn check(
    items: &mut Vec<Item>,
    locals: &[syn::Stmt],
    root: &ast::Element,
) -> Result<Checked> {
    let declaration = |name: &str| {
        items.iter().find_map(|item| match item {
            Item::Struct(s) if s.ident == name => Some(s.ident.clone()),
            _ => None,
        })
    };
    let state = declaration("State");
    let implicit_props = declaration("Props").is_none();
    let hooks = crate::hooks::extract(items, state.is_some())?;
    validate_locals(locals, hooks.project.is_some())?;
    crate::props::lower_defaults(items)?;
    if root.tag == "slot" || root.tag == "fill" {
        return Err(Error::new(
            root.tag.span(),
            format!("unknown element <{}>", root.tag),
        ));
    }

    Rules {
        projected: hooks.project.is_some(),
        retained: hooks.retained_height.is_some(),
        used_slots: HashSet::new(),
    }
    .element(root, false)?;
    Ok(Checked {
        state,
        implicit_props,
        hooks,
    })
}

struct Rules {
    projected: bool,
    retained: bool,
    used_slots: HashSet<String>,
}

impl Rules {
    fn check_expr(&self, expr: &Expr) -> Result<()> {
        use syn::visit::Visit;
        let mut misplaced = crate::hooks::Misplaced::default();
        misplaced.visit_expr(expr);
        if let Some(error) = misplaced.0 {
            return Err(error);
        }
        if self.projected {
            let mut reads = StateRead::default();
            reads.visit_expr(expr);
            reads.check()?;
        }
        Ok(())
    }

    fn consume_slot(&mut self, slot: &ast::Element, repeated: bool) -> Result<()> {
        if self.retained {
            return Err(Error::new(
                slot.tag.span(),
                "#[rui::retained] cannot consume one-shot slot content; pass reusable data via Props",
            ));
        }
        let field = slot_field(slot)?;
        if repeated {
            return Err(Error::new(field.span(), "consume slots outside loops"));
        }
        if !self.used_slots.insert(field.to_string()) {
            return Err(Error::new(
                field.span(),
                format!("slot `{field}` already consumed"),
            ));
        }

        Ok(())
    }

    fn element(&mut self, element: &ast::Element, repeated: bool) -> Result<()> {
        let mut fields = HashSet::new();
        for (name, value) in &element.attrs {
            attribute_key(name, &mut fields)?;
            match value {
                Value::Expr(expr) => self.check_expr(expr)?,
                Value::Object(fields) => {
                    for (_, expr) in fields {
                        self.check_expr(expr)?;
                    }
                }
            }
        }
        let imported = element.tag.to_string().starts_with(char::is_uppercase);
        let mut ordinary = false;
        for child in &element.children {
            if let ast::Node::Element(fill) = child
                && fill.tag == "fill"
                && imported
            {
                let field = slot_field(fill)?;
                if !fields.insert(field.to_string()) {
                    return Err(Error::new(
                        field.span(),
                        format!("duplicate binding for slot `{field}`"),
                    ));
                }
            } else {
                ordinary = true;
            }
        }
        if ordinary && fields.contains("children") {
            return Err(Error::new(
                element.tag.span(),
                "children supplied both as attribute and content",
            ));
        }
        self.nodes(&element.children, repeated, imported)
    }

    fn nodes(&mut self, nodes: &[ast::Node], repeated: bool, direct: bool) -> Result<()> {
        use ast::Node::*;
        for node in nodes {
            match node {
                Text(_) => (),
                Expression(e) => self.check_expr(e)?,
                Element(e) => {
                    if e.tag == "slot" {
                        self.consume_slot(e, repeated)?;
                    } else if e.tag == "fill" && !direct {
                        return Err(Error::new(
                            e.tag.span(),
                            "<fill> must be a direct child of an imported component",
                        ));
                    }
                    self.element(e, repeated)?;
                }
                If { condition, yes, no } => {
                    self.check_expr(condition)?;
                    self.nodes(yes, repeated, false)?;
                    self.nodes(no, repeated, false)?;
                }
                Presence {
                    binding,
                    show,
                    policy,
                    body,
                } => {
                    validate_binding(binding, "presence", self.projected)?;
                    self.check_expr(show)?;
                    if let Some(p) = policy {
                        self.check_expr(p)?;
                    }
                    self.nodes(body, repeated, false)?;
                }
                Provide { value, body, .. } => {
                    self.check_expr(value)?;
                    self.nodes(body, repeated, false)?;
                }
                Each {
                    iterable,
                    item,
                    key,
                    body,
                } => {
                    validate_binding(item, "loop", self.projected)?;
                    self.check_expr(iterable)?;
                    self.check_expr(key)?;
                    self.nodes(body, true, false)?;
                }
            }
        }
        Ok(())
    }
}

// Only bindings in the render block itself can shadow the generated names
// used to construct the view. Nested closures and blocks own their scopes.
fn validate_locals(stmts: &[syn::Stmt], projected: bool) -> Result<()> {
    use syn::visit::Visit;
    struct Bindings {
        projected: bool,
        error: Option<Error>,
    }
    impl<'ast> Visit<'ast> for Bindings {
        fn visit_pat_ident(&mut self, pat: &'ast syn::PatIdent) {
            let raw = pat.ident.to_string();
            let name = raw.trim_start_matches("r#");
            if matches!(name, "props" | "state")
                || name.starts_with("__")
                || (self.projected && name == "view")
            {
                self.error = Some(Error::new(pat.ident.span(), "reserved render binding"));
            }
            syn::visit::visit_pat_ident(self, pat);
        }
    }
    let mut misplaced = crate::hooks::Misplaced::default();
    for stmt in stmts {
        misplaced.visit_stmt(stmt);
        if let Some(error) = misplaced.0 {
            return Err(error);
        }
        if let syn::Stmt::Local(local) = stmt {
            let mut bindings = Bindings {
                projected,
                error: None,
            };
            bindings.visit_pat(&local.pat);
            if let Some(error) = bindings.error {
                return Err(error);
            }
        }
        if projected {
            let mut reads = StateRead::default();
            reads.visit_stmt(stmt);
            reads.check()?;
        }
    }
    Ok(())
}

// Improve errors for ordinary accidental model reads. If the expression has
// its own binding of that name, leave lexical resolution (and macros) to
// rustc. The actual boundary is enforced by *not* emitting a state parameter.
#[derive(Default)]
struct StateRead {
    path: Option<proc_macro2::Span>,
    shadowed: bool,
}

impl syn::visit::Visit<'_> for StateRead {
    fn visit_item(&mut self, _: &Item) {}

    fn visit_pat_ident(&mut self, pat: &syn::PatIdent) {
        self.shadowed |= pat.ident == "state" || pat.ident == "r#state";
        syn::visit::visit_pat_ident(self, pat);
    }

    fn visit_expr_path(&mut self, expr: &syn::ExprPath) {
        if expr.qself.is_none() && (expr.path.is_ident("state") || expr.path.is_ident("r#state")) {
            self.path.get_or_insert(expr.span());
        }
        syn::visit::visit_expr_path(self, expr);
    }
}

impl StateRead {
    fn check(self) -> Result<()> {
        if !self.shadowed
            && let Some(span) = self.path
        {
            return Err(Error::new(
                span,
                "#[rui::project] exposes `view`, not `state`; include this input in the projection",
            ));
        }
        Ok(())
    }
}

fn validate_binding(item: &Ident, kind: &str, projected: bool) -> Result<()> {
    let name = item.to_string();
    if matches!(name.as_str(), "state" | "props")
        || (projected && name == "view")
        || name.starts_with("__")
        || name.starts_with("r#")
    {
        return Err(Error::new(item.span(), format!("reserved {kind} binding")));
    }
    Ok(())
}

pub(super) fn slot_field(element: &ast::Element) -> Result<Ident> {
    if element.tag == "slot" && element.attrs.is_empty() {
        return Ok(Ident::new("children", element.tag.span()));
    }
    if let [(attr, Value::Expr(Expr::Lit(lit)))] = element.attrs.as_slice()
        && attr == "name"
        && let syn::Lit::Str(name) = &lit.lit
    {
        let raw = name.value();
        if crate::schema::valid_ident(&raw) && field_name(&raw) == raw && raw != "children" {
            return Ok(Ident::new(&raw, name.span()));
        }
        return Err(Error::new(
            name.span(),
            "expected a Rust slot field name other than `children` or an event shorthand",
        ));
    }
    Err(Error::new(
        element.tag.span(),
        "expected a single literal slot name, e.g. name=\"actions\"",
    ))
}

fn attribute_key(attr: &Ident, seen: &mut HashSet<String>) -> Result<()> {
    let raw = attr.to_string();
    if raw.starts_with("r#") {
        return Err(Error::new(
            attr.span(),
            "raw attribute names are not supported",
        ));
    }
    let key = field_name(&raw);
    if !seen.insert(key.clone()) {
        return Err(Error::new(
            attr.span(),
            format!("duplicate attribute for `{key}`"),
        ));
    }
    Ok(())
}
