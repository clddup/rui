use crate::validate::slot_field;
use crate::{
    Compiler,
    ir::*,
    schema::{Kind, Property, Schema, field_name},
    styles::Plan,
};
use rui_syntax::{self as ast, Value};
use std::collections::HashSet;
use syn::{Error, Expr, Ident, Result, spanned::Spanned};

pub fn resolve(compiler: &Compiler, mut source: ast::Component) -> Result<Component> {
    let crate::validate::Checked {
        text_fields,
        model_visible,
        state,
        implicit_props,
        hooks:
            crate::hooks::Hooks {
                init,
                project,
                retained_height,
            },
    } = crate::validate::check(
        &mut source.items,
        &source.locals,
        &source.root,
        compiler.builtins,
        &|tag| {
            compiler
                .tags
                .get(&tag.to_string())
                .is_some_and(|s| s.styled)
        },
    )?;
    let mut binder = Binder {
        compiler,
        stateful: state.is_some(),
        model: state
            .as_ref()
            .filter(|_| model_visible)
            .map(|_| if project.is_some() { "view" } else { "state" }),
        next: 0,
        dynamic_styles: false,
    };
    let root = binder.call(source.root)?;
    Ok(Component {
        text_fields,
        root,
        source_path: format!("{}.rui", source.name),
        name: source.name,
        locals: source.locals,
        after: source.items.split_off(source.item_index),
        before: source.items,
        state,
        init,
        project,
        retained_height,
        implicit_props,
        dynamic_styles: binder.dynamic_styles,
    })
}

struct Binder<'a> {
    compiler: &'a Compiler,
    model: Option<&'static str>,
    stateful: bool,
    next: usize,
    dynamic_styles: bool,
}

fn text_candidate(mut expr: &Expr, model: Option<&str>) -> bool {
    let mut borrowed = false;
    let mut field = false;
    loop {
        match expr {
            Expr::Paren(p) => expr = &p.expr,
            Expr::Group(g) => expr = &g.expr,
            Expr::Reference(r) if !field && !borrowed && r.mutability.is_none() => {
                borrowed = true;
                expr = &r.expr;
            }
            Expr::Field(f) => {
                field = true;
                expr = &f.base;
            }
            Expr::Path(p) if p.qself.is_none() && p.path.get_ident().is_some() => {
                return borrowed || (field && model.is_some_and(|m| p.path.is_ident(m)));
            }
            _ => return false,
        }
    }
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
            // Calls on a value produce a callback expression. A call to a
            // path still denotes a State method with captured arguments.
            Expr::MethodCall(_) => Ok(Handler::Adapt(expr)),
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
                "event expects a State method, a props callback or a callback adapter",
            )),
        }
    }

    fn call(&mut self, element: ast::Element) -> Result<Call> {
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
        let fields = self.attributes(&tag, schema, attrs)?;
        if schema.is_some_and(|s| !s.children) && !children.is_empty() {
            return Err(Error::new(
                tag.span(),
                format!("<{tag}> does not accept children"),
            ));
        }
        let mut call = Call::new(tag, target, schema.is_none(), site, fields);
        if call.imported
            && children
                .iter()
                .any(|node| matches!(node, ast::Node::Element(e) if e.tag == "fill"))
        {
            call.content_order = self.slots(&call.tag, children, &mut call.fields)?;
        } else if !children.is_empty() || schema.is_some_and(|s| s.children) {
            if call.fields.iter().any(|f| f.name == "children") {
                return Err(Error::new(
                    call.tag.span(),
                    "children supplied both as attribute and content",
                ));
            }
            let nodes = self.nodes(children)?;
            call.fields.push(Field {
                name: Ident::new("children", call.tag.span()),
                optional: false,
                value: Some(Binding::Children(nodes)),
            });
        }
        Ok(call)
    }

    // Bind each node immediately: assigning sites after grouping by slot
    // would move side effects and site identities across a named fill.
    fn slots(
        &mut self,
        tag: &Ident,
        children: Vec<ast::Node>,
        fields: &mut Vec<Field>,
    ) -> Result<Vec<ContentSegment>> {
        let mut slots: Vec<(Ident, Vec<Node>)> = Vec::new();
        let mut order: Vec<ContentSegment> = Vec::new();
        let mut default = None;
        for node in children {
            let (index, range) = match node {
                ast::Node::Element(fill) if fill.tag == "fill" => {
                    let name = slot_field(&fill)?;
                    let nodes = self.nodes(fill.children)?;
                    let range = 0..nodes.len();
                    slots.push((name, nodes));
                    (slots.len() - 1, range)
                }
                other => {
                    let index = *default.get_or_insert_with(|| {
                        slots.push((Ident::new("children", tag.span()), Vec::new()));
                        slots.len() - 1
                    });
                    let body = &mut slots[index].1;
                    body.push(self.node(other)?);
                    (index, body.len() - 1..body.len())
                }
            };
            let field = fields.len() + index;
            if let Some(last) = order.last_mut()
                && last.field == field
            {
                last.nodes.end = range.end;
            } else {
                order.push(ContentSegment {
                    field,
                    nodes: range,
                });
            }
        }
        // Each field's first appearance already determines field order.
        // Only a non-contiguous default slot needs the split assembly path.
        if order.len() == slots.len() {
            order = Vec::new();
        }
        fields.extend(slots.into_iter().map(|(name, nodes)| Field {
            name,
            optional: false,
            value: Some(Binding::Children(nodes)),
        }));
        Ok(order)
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
            if self.compiler.builtins
                && (tag == "input" || tag == "textarea")
                && attr == "ownedValue"
            {
                let Value::Expr(expr) = value else {
                    return Err(Error::new(
                        attr.span(),
                        "ownedValue expects a String expression",
                    ));
                };
                seen.insert("value".into());
                fields.push(Field {
                    name: Ident::new("value", attr.span()),
                    optional: false,
                    value: Some(Binding::OwnedValue(expr)),
                });
                continue;
            }
            let key = field_name(&attr.to_string());
            seen.insert(key.clone());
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
            Kind::Value if schema.is_none() && text_candidate(&expr, self.model) => {
                Binding::TextCandidate(expr)
            }
            Kind::Value => Binding::Value(expr),
            Kind::Borrowed => Binding::Borrowed(expr),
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

    fn consume_slot(&mut self, slot: ast::Element) -> Result<Node> {
        let field = slot_field(&slot)?;
        Ok(Node::Slot {
            field,
            fallback: self.nodes(slot.children)?,
        })
    }

    fn nodes(&mut self, nodes: Vec<ast::Node>) -> Result<Vec<Node>> {
        nodes.into_iter().map(|node| self.node(node)).collect()
    }

    fn node(&mut self, node: ast::Node) -> Result<Node> {
        Ok(match node {
            ast::Node::Text(text) => Node::Text(text),
            ast::Node::Expression(expr) => Node::Expression(expr),
            ast::Node::Element(e) if e.tag == "slot" => self.consume_slot(e)?,
            ast::Node::Element(e) if e.tag == "fill" => {
                return Err(Error::new(
                    e.tag.span(),
                    "<fill> must be a direct child of an imported component",
                ));
            }
            ast::Node::Element(e) => Node::Call(self.call(e)?),
            ast::Node::If { condition, yes, no } => {
                let model = self.model;
                if model.is_some_and(|name| crate::validate::shadows_model(&condition, name)) {
                    self.model = None;
                }
                let yes = self.nodes(yes)?;
                self.model = model;
                Node::If {
                    condition,
                    yes,
                    no: self.nodes(no)?,
                }
            }
            ast::Node::Presence {
                binding,
                show,
                policy,
                body,
            } => Node::Presence {
                site: self.site(),
                binding,
                show,
                policy,
                body: self.nodes(body)?,
            },
            ast::Node::Provide {
                comparable,
                value,
                body,
            } => Node::Provide {
                comparable,
                value,
                body: self.nodes(body)?,
            },
            ast::Node::Key { key, body } => Node::Key {
                site: self.site(),
                key,
                body: self.nodes(body)?,
            },
            ast::Node::Each {
                iterable,
                item,
                key,
                body,
            } => Node::Each {
                site: self.site(),
                iterable,
                item,
                key,
                body: self.nodes(body)?,
            },
        })
    }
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
