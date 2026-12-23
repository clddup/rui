use crate::{
    Compiler,
    ir::*,
    schema::{Kind, Property, Schema, field_name},
    styles::Plan,
};
use rui_syntax::{self as ast, Value};
use std::collections::HashSet;
use syn::{Error, Expr, Ident, Item, Result, spanned::Spanned};

pub fn resolve(compiler: &Compiler, mut source: ast::Component) -> Result<Component> {
    validate_locals(&source.locals)?;
    let declaration = |name: &str| {
        source.items.iter().find_map(|item| match item {
            Item::Struct(s) if s.ident == name => Some(s.ident.clone()),
            _ => None,
        })
    };
    let state = declaration("State");
    let implicit_props = declaration("Props").is_none();
    let init = crate::init::extract(&mut source.items, state.is_some())?;
    crate::props::lower_defaults(&mut source.items)?;
    let mut binder = Binder {
        compiler,
        stateful: state.is_some(),
        next: 0,
        used_slots: HashSet::new(),
        dynamic_styles: false,
    };
    let root = binder.call(source.root, false)?;
    Ok(Component {
        root,
        source_path: format!("{}.rui", source.name),
        name: source.name,
        locals: source.locals,
        after: source.items.split_off(source.item_index),
        before: source.items,
        state,
        init,
        implicit_props,
        dynamic_styles: binder.dynamic_styles,
    })
}

// Only bindings in the render block itself can shadow the generated names
// used to construct the view. Nested closures and blocks own their scopes.
fn validate_locals(stmts: &[syn::Stmt]) -> Result<()> {
    use syn::visit::Visit;
    struct Bindings(Option<Error>);
    impl<'ast> Visit<'ast> for Bindings {
        fn visit_pat_ident(&mut self, pat: &'ast syn::PatIdent) {
            let raw = pat.ident.to_string();
            let name = raw.trim_start_matches("r#");
            if matches!(name, "props" | "state") || name.starts_with("__") {
                self.0 = Some(Error::new(pat.ident.span(), "reserved render binding"));
            }
            syn::visit::visit_pat_ident(self, pat);
        }
    }
    for stmt in stmts {
        if let syn::Stmt::Local(local) = stmt {
            let mut bindings = Bindings(None);
            bindings.visit_pat(&local.pat);
            if let Some(error) = bindings.0 {
                return Err(error);
            }
        }
    }
    Ok(())
}

struct Binder<'a> {
    compiler: &'a Compiler,
    stateful: bool,
    next: usize,
    used_slots: HashSet<String>,
    dynamic_styles: bool,
}

impl Binder<'_> {
    fn site(&mut self) -> usize {
        let id = self.next;
        self.next += 1;
        id
    }

    fn handler(&self, expr: Expr) -> Result<Handler> {
        match expr {
            Expr::Field(ref f) if matches!(&*f.base, Expr::Path(p) if p.path.is_ident("props")) => {
                Ok(Handler::Forward(expr))
            }
            Expr::Path(_) if self.stateful => Ok(Handler::Method(expr)),
            Expr::Call(call) if self.stateful && matches!(&*call.func, Expr::Path(_)) => {
                if call.args.len() > 8 {
                    return Err(Error::new(
                        call.span(),
                        "events accept at most 8 captured arguments; group additional values in a struct",
                    ));
                }
                Ok(Handler::Capture(call))
            }
            _ => Err(Error::new(
                expr.span(),
                "event expects a State method or a props callback",
            )),
        }
    }

    fn call(&mut self, element: ast::Element, repeated: bool) -> Result<Call> {
        let ast::Element {
            tag,
            attrs,
            children,
        } = element;
        let site = self.site();
        let schema = self.compiler.tags.get(&tag.to_string());
        let target = match schema {
            Some(spec) => spec.target.clone(),
            None if tag.to_string().starts_with(char::is_uppercase) => tag.clone().into(),
            None => return Err(Error::new(tag.span(), format!("unknown element <{tag}>"))),
        };
        let mut fields = self.attributes(&tag, schema, attrs)?;
        if schema.is_some_and(|s| !s.children) && !children.is_empty() {
            return Err(Error::new(
                tag.span(),
                format!("<{tag}> does not accept children"),
            ));
        }
        let children = if schema.is_none() && !children.is_empty() {
            // Named fills are ordinary typed fields. Do not infer an empty
            // `children` property for a component receiving only named content.
            let mut body = Vec::new();
            for node in children {
                match node {
                    ast::Node::Element(fill) if fill.tag == "fill" => {
                        let name = slot_field(&fill)?;
                        if fields.iter().any(|f| f.name == name) {
                            return Err(Error::new(
                                name.span(),
                                format!("duplicate binding for slot `{name}`"),
                            ));
                        }
                        fields.push(Field {
                            name,
                            optional: false,
                            value: Some(Binding::Children(self.nodes(fill.children, repeated)?)),
                        });
                    }
                    other => body.push(other),
                }
            }
            body
        } else {
            children
        };
        if !children.is_empty() || schema.is_some_and(|s| s.children) {
            if fields.iter().any(|f| f.name == "children") {
                return Err(Error::new(
                    tag.span(),
                    "children supplied both as attribute and content",
                ));
            }
            let nodes = self.nodes(children, repeated)?;
            fields.push(Field {
                name: Ident::new("children", tag.span()),
                optional: false,
                value: Some(Binding::Children(nodes)),
            });
        }
        Ok(Call {
            tag,
            target,
            imported: schema.is_none(),
            site,
            fields,
        })
    }

    fn attributes(
        &mut self,
        tag: &Ident,
        schema: Option<&Schema>,
        attrs: Vec<(Ident, Value)>,
    ) -> Result<Vec<Field>> {
        let mut seen = HashSet::new();
        let mut fields = Vec::new();
        let mut styles = Plan::default();
        let styled = schema.is_some_and(|s| s.styled);
        for (attr, value) in attrs {
            let key = attribute_key(&attr, &mut seen)?;
            match (styled, key.as_str(), value) {
                (true, "style", Value::Object(fields)) => styles.inline(fields)?,
                (true, "style", _) => {
                    return Err(Error::new(
                        attr.span(),
                        "expected style={{ property: expression }}",
                    ));
                }
                (true, "class", Value::Expr(expr)) => styles.class(self.compiler, tag, expr)?,
                (_, _, Value::Object(_)) => {
                    return Err(Error::new(
                        attr.span(),
                        "expected a Rust value, not an attribute object",
                    ));
                }
                (_, _, Value::Expr(expr)) => {
                    fields.push(self.field(tag, schema, attr, &key, expr)?)
                }
            }
        }
        if let Some(schema) = schema {
            complete_fields(tag, schema, &seen, &mut fields)?;
        }
        if styled {
            let plan = styles.finish()?;
            self.dynamic_styles |= plan.iter().any(|op| matches!(op, StyleOp::Dynamic(_)));
            fields.push(Field {
                name: Ident::new("style", tag.span()),
                optional: false,
                value: Some(Binding::Styles(plan)),
            });
        }
        Ok(fields)
    }

    fn field(
        &self,
        tag: &Ident,
        schema: Option<&Schema>,
        attr: Ident,
        key: &str,
        expr: Expr,
    ) -> Result<Field> {
        let property = match schema {
            Some(spec) => *spec.fields.get(key).ok_or_else(|| {
                Error::new(
                    attr.span(),
                    format!("unknown attribute `{attr}` on <{tag}>"),
                )
            })?,
            None => Property {
                optional: false,
                kind: if attr != key {
                    Kind::Event
                } else {
                    Kind::Value
                },
            },
        };
        let binding = match property.kind {
            Kind::Value => Binding::Value(expr),
            Kind::Text => Binding::Text(expr),
            Kind::Event => Binding::Event(self.handler(expr)?),
        };
        Ok(Field {
            name: if attr == key {
                attr
            } else {
                Ident::new(key, attr.span())
            },
            optional: property.optional,
            value: Some(binding),
        })
    }

    fn consume_slot(&mut self, slot: ast::Element, repeated: bool) -> Result<Node> {
        let field = slot_field(&slot)?;
        if repeated {
            return Err(Error::new(field.span(), "consume slots outside loops"));
        }
        if !self.used_slots.insert(field.to_string()) {
            return Err(Error::new(
                field.span(),
                format!("slot `{field}` already consumed"),
            ));
        }
        Ok(Node::Slot {
            field,
            fallback: self.nodes(slot.children, false)?,
        })
    }

    fn nodes(&mut self, nodes: Vec<ast::Node>, repeated: bool) -> Result<Vec<Node>> {
        nodes
            .into_iter()
            .map(|node| {
                Ok(match node {
                    ast::Node::Text(text) => Node::Text(text),
                    ast::Node::Expression(expr) => Node::Expression(expr),
                    ast::Node::Element(e) if e.tag == "slot" => self.consume_slot(e, repeated)?,
                    ast::Node::Element(e) if e.tag == "fill" => {
                        return Err(Error::new(
                            e.tag.span(),
                            "<fill> must be a direct child of an imported component",
                        ));
                    }
                    ast::Node::Element(e) => Node::Call(self.call(e, repeated)?),
                    ast::Node::If { condition, yes, no } => Node::If {
                        condition,
                        yes: self.nodes(yes, repeated)?,
                        no: self.nodes(no, repeated)?,
                    },
                    ast::Node::Presence {
                        binding,
                        show,
                        policy,
                        body,
                    } => {
                        validate_binding(&binding, "presence")?;
                        Node::Presence {
                            site: self.site(),
                            binding,
                            show,
                            policy,
                            body: self.nodes(body, repeated)?,
                        }
                    }
                    ast::Node::Provide { value, body } => Node::Provide {
                        value,
                        body: self.nodes(body, repeated)?,
                    },
                    ast::Node::Each {
                        iterable,
                        item,
                        key,
                        body,
                    } => {
                        validate_binding(&item, "loop")?;
                        Node::Each {
                            site: self.site(),
                            iterable,
                            item,
                            key,
                            body: self.nodes(body, true)?,
                        }
                    }
                })
            })
            .collect()
    }
}

fn validate_binding(item: &Ident, kind: &str) -> Result<()> {
    let name = item.to_string();
    if matches!(name.as_str(), "state" | "props")
        || name.starts_with("__")
        || name.starts_with("r#")
    {
        return Err(Error::new(item.span(), format!("reserved {kind} binding")));
    }
    Ok(())
}

fn slot_field(element: &ast::Element) -> Result<Ident> {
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

fn complete_fields(
    tag: &Ident,
    schema: &Schema,
    seen: &HashSet<String>,
    fields: &mut Vec<Field>,
) -> Result<()> {
    for (key, property) in &schema.fields {
        if seen.contains(key) {
            continue;
        }
        if !property.optional {
            return Err(Error::new(
                tag.span(),
                format!("missing required `{key}` on <{tag}>"),
            ));
        }
        fields.push(Field {
            name: Ident::new(key, tag.span()),
            optional: true,
            value: None,
        });
    }
    Ok(())
}

fn attribute_key(attr: &Ident, seen: &mut HashSet<String>) -> Result<String> {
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
    Ok(key)
}
