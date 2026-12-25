//! Shared component rules. Styles and media attributes depend on the vocabulary.
use crate::schema::field_name;
use rui_syntax::{self as ast, Value};
use std::collections::HashSet;
use syn::ext::IdentExt;
use syn::{Error, Expr, Ident, Item, Result, spanned::Spanned};

/// Check a complete parsed document, preserving attributes for editor queries.
/// Recognize the built-in style syntax; custom contracts and style resolution
/// require the caller's actual Compiler.
pub fn validate_component(source: &ast::Component) -> Result<()> {
    check(
        &mut source.items.clone(),
        &source.locals,
        &source.root,
        true,
        &crate::live::builtin_style,
    )
    .map(|_| ())
}

pub(super) struct Checked {
    pub text_fields: Vec<Ident>,
    pub model_visible: bool,
    pub state: Option<Ident>,
    pub implicit_props: bool,
    pub hooks: crate::hooks::Hooks,
}

pub(super) fn check(
    items: &mut Vec<Item>,
    locals: &[syn::Stmt],
    root: &ast::Element,
    builtins: bool,
    styled: &dyn Fn(&Ident) -> bool,
) -> Result<Checked> {
    let declaration = |name: &str| {
        items.iter().find_map(|item| match item {
            Item::Struct(s) if s.ident.unraw() == name => Some(s.ident.clone()),
            _ => None,
        })
    };
    let state = declaration("State");
    let implicit_props = declaration("Props").is_none()
        && !items
            .iter()
            .any(|item| matches!(item, Item::Type(t) if t.ident.unraw() == "Props"));
    let hooks = crate::hooks::extract(items, state.is_some())?;
    let model_visible = validate_locals(locals, hooks.project.is_some())?;
    let text_fields = crate::props::lower_defaults(items)?;
    if root.tag == "slot" || root.tag == "fill" {
        return Err(Error::new(
            root.tag.span(),
            format!("unknown element <{}>", root.tag),
        ));
    }

    Rules {
        builtins,
        styled,
        shadowed_props: None,
        projected: hooks.project.is_some(),
        retained: hooks.retained_height.is_some(),
        used_slots: HashSet::new(),
    }
    .element(root, false)?;
    Ok(Checked {
        model_visible,
        text_fields,
        state,
        implicit_props,
        hooks,
    })
}

struct Rules<'a> {
    builtins: bool,
    styled: &'a dyn Fn(&Ident) -> bool,
    shadowed_props: Option<proc_macro2::Span>,
    projected: bool,
    retained: bool,
    used_slots: HashSet<String>,
}

// Asset existence is checked by rui::asset! when requested. Literal keys
// can also name resources contributed by separately compiled packages.
fn media_literal(tag: &Ident, name: &Ident, value: &Value) -> Result<()> {
    let Value::Expr(Expr::Lit(lit)) = value else {
        return Ok(());
    };
    let syn::Lit::Str(s) = &lit.lit else {
        return Ok(());
    };
    let image = tag == "image";
    if image && name == "fit" {
        if !rui_contract::IMAGE_FITS.contains(&s.value().as_str()) {
            return Err(Error::new(
                s.span(),
                format!(
                    "image fit must be one of: {}",
                    rui_contract::IMAGE_FITS.join(", ")
                ),
            ));
        }
    } else if (image && name == "src") || (tag == "icon" && name == "path") {
        let key = s.value();
        if !rui_contract::valid_asset_key(&key)
            || !rui_contract::AssetKind::from_path(key.as_ref())
                .is_some_and(|kind| kind.is_image() == image)
        {
            let formats = if image { "PNG, JPEG or WebP" } else { "SVG" };
            return Err(Error::new(
                s.span(),
                format!("<{tag}> expects a relative {formats} asset key"),
            ));
        }
    }
    Ok(())
}

impl Rules<'_> {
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
        if let Some(span) = self.shadowed_props {
            return Err(Error::new(
                span,
                "binding hides component `props` used by <slot>",
            ));
        }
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
            if self.builtins
                && (element.tag == "input" || element.tag == "textarea")
                && fields.contains("ownedValue")
                && fields.contains("value")
            {
                return Err(Error::new(
                    name.span(),
                    "use either value or ownedValue, not both",
                ));
            }
            if self.builtins && (element.tag == "image" || element.tag == "icon") {
                media_literal(&element.tag, name, value)?;
            }
            if (name == "class" || name == "style") && (self.styled)(&element.tag) {
                crate::styles::check_attributes(name, value)?;
            }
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
                    let outer = self.shadowed_props;
                    let mut bindings = Bindings::default();
                    bindings.condition(condition)?;
                    self.shadowed_props = bindings.props.or(outer);
                    self.nodes(yes, repeated, false)?;
                    self.shadowed_props = outer;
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
                Key { key: value, body } | Provide { value, body, .. } => {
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

// All backend temporaries use this namespace, including indexed slot buffers.
fn reserved(name: &str, render: Option<bool>) -> bool {
    name.starts_with("__")
        || render.is_some_and(|projected| {
            matches!(name, "state" | "props") || (projected && name == "view")
        })
}

#[derive(Default)]
struct Bindings {
    // None in a conditional: state/view can be lexically shadowed; only
    // generated slot reads depend on the implicit props parameter.
    render: Option<bool>,
    props: Option<proc_macro2::Span>,
    model: Option<&'static str>,
    shadows_model: bool,
    error: Option<Error>,
}

impl Bindings {
    fn pattern(&mut self, pat: &syn::Pat) -> Result<()> {
        use syn::visit::Visit;
        self.visit_pat(pat);
        self.error.take().map_or(Ok(()), Err)
    }

    // Only a top-level let or let chain exports bindings into the yes branch.
    fn condition(&mut self, expr: &Expr) -> Result<()> {
        match expr {
            Expr::Let(binding) => self.pattern(&binding.pat),
            Expr::Binary(binary) if matches!(binary.op, syn::BinOp::And(_)) => {
                self.condition(&binary.left)?;
                self.condition(&binary.right)
            }
            Expr::Group(group) => self.condition(&group.expr),
            Expr::Paren(paren) => self.condition(&paren.expr),
            _ => Ok(()),
        }
    }
}

impl syn::visit::Visit<'_> for Bindings {
    fn visit_block(&mut self, _: &syn::Block) {}
    fn visit_expr(&mut self, _: &Expr) {}
    fn visit_type(&mut self, _: &syn::Type) {}

    fn visit_pat_ident(&mut self, pat: &syn::PatIdent) {
        let raw = pat.ident.to_string();
        let name = raw.trim_start_matches("r#");
        if self.error.is_none() && reserved(name, self.render) {
            self.error = Some(Error::new(pat.ident.span(), "reserved render binding"));
        }
        if name == "props" {
            self.props = Some(pat.ident.span());
        }
        self.shadows_model |= self.model == Some(name);
        syn::visit::visit_pat_ident(self, pat);
    }

    fn visit_macro(&mut self, _: &syn::Macro) {
        self.shadows_model = true;
    }
}

pub(super) fn shadows_model(condition: &Expr, model: &'static str) -> bool {
    let mut names = Bindings {
        model: Some(model),
        ..Default::default()
    };
    names.condition(condition).is_err() || names.shadows_model
}

fn validate_locals(stmts: &[syn::Stmt], projected: bool) -> Result<bool> {
    // A statement or pattern macro may introduce bindings we cannot inspect.
    let mut visible = true;
    use syn::visit::Visit;
    let mut misplaced = crate::hooks::Misplaced::default();
    for stmt in stmts {
        misplaced.visit_stmt(stmt);
        if let Some(error) = misplaced.0 {
            return Err(error);
        }
        if let syn::Stmt::Local(local) = stmt {
            let mut names = Bindings {
                render: Some(projected),
                ..Default::default()
            };
            names.pattern(&local.pat)?;
            visible &= !names.shadows_model;
        } else if matches!(
            stmt,
            syn::Stmt::Macro(_) | syn::Stmt::Expr(Expr::Macro(_), _)
        ) {
            visible = false;
        }
        if projected {
            let mut reads = StateRead::default();
            reads.visit_stmt(stmt);
            reads.check()?;
        }
    }
    Ok(visible)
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
    if reserved(&name, Some(projected)) || name.starts_with("r#") {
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
