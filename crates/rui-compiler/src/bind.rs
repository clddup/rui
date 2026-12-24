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
        state,
        implicit_props,
        hooks:
            crate::hooks::Hooks {
                init,
                project,
                retained_height,
            },
    } = crate::validate::check(&mut source.items, &source.locals, &source.root)?;
    let mut binder = Binder {
        compiler,
        stateful: state.is_some(),
        next: 0,
        dynamic_styles: false,
    };
    let root = binder.call(source.root)?;
    Ok(Component {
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
    stateful: bool,
    next: usize,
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
                        fields.push(Field {
                            name,
                            optional: false,
                            value: Some(Binding::Children(self.nodes(fill.children)?)),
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
            let nodes = self.nodes(children)?;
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

    fn consume_slot(&mut self, slot: ast::Element) -> Result<Node> {
        let field = slot_field(&slot)?;
        Ok(Node::Slot {
            field,
            fallback: self.nodes(slot.children)?,
        })
    }

    fn nodes(&mut self, nodes: Vec<ast::Node>) -> Result<Vec<Node>> {
        nodes
            .into_iter()
            .map(|node| {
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
                    ast::Node::If { condition, yes, no } => Node::If {
                        condition,
                        yes: self.nodes(yes)?,
                        no: self.nodes(no)?,
                    },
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
            })
            .collect()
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
