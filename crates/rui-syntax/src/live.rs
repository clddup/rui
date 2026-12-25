//! A single source-order walk for live code generation and edit validation.
//! Eligibility of a class belongs to the caller, not the syntax vocabulary.
use crate::{Component, Element, Node, Value};
use syn::{Expr, ExprLit, Ident, Lit, LitStr};

#[derive(Debug, PartialEq)]
enum Kind {
    Text,
    Class,
}

#[derive(Debug, PartialEq)]
pub struct Layout {
    fixed: Vec<String>,
    kinds: Vec<Kind>,
}

pub struct Template {
    pub template_range: std::ops::Range<usize>,
    pub layout: Layout,
    pub values: Vec<String>,
}

pub fn template(
    source: &str,
    allow_class: impl Fn(&Ident, &str) -> bool,
    mut replace: impl FnMut(usize, &LitStr) -> Option<Expr>,
) -> syn::Result<(Component, Template)> {
    let mut component = crate::parse(source)?;
    let mut fixed = Vec::new();
    let mut kinds = Vec::new();
    let mut values = Vec::new();
    let mut offset = 0;
    element(&mut component.root, &mut |tag, literal| {
        let value = literal.value();
        let kind = match tag {
            Some(tag) if allow_class(tag, &value) => Kind::Class,
            Some(_) => return None,
            None => Kind::Text,
        };
        // The span of bare text joins all its tokens. Preserve every byte
        // outside the slots, including whitespace, comments, module items and render locals.
        let range = literal.span().byte_range();
        fixed.push(source[offset..range.start].to_owned());
        offset = range.end;
        kinds.push(kind);
        values.push(value);
        replace(values.len() - 1, literal)
    });
    fixed.push(source[offset..].to_owned());
    let template_range = component.template_span.byte_range();
    Ok((
        component,
        Template {
            template_range,
            layout: Layout { fixed, kinds },
            values,
        },
    ))
}

type Visit<'a> = dyn FnMut(Option<&Ident>, &LitStr) -> Option<Expr> + 'a;

fn element(element: &mut Element, visit: &mut Visit<'_>) {
    for (key, value) in &mut element.attrs {
        if key == "class"
            && let Value::Expr(Expr::Lit(ExprLit {
                lit: Lit::Str(text),
                attrs,
            })) = value
            && attrs.is_empty()
            && let Some(expr) = visit(Some(&element.tag), text)
        {
            *value = Value::Expr(expr);
        }
    }
    nodes(&mut element.children, visit);
}

fn nodes(children: &mut [Node], visit: &mut Visit<'_>) {
    for node in children {
        match node {
            Node::Text(text) => {
                if let Some(expr) = visit(None, text) {
                    *node = Node::Expression(Box::new(expr));
                }
            }
            Node::Element(child) => element(child, visit),
            Node::If { yes, no, .. } => {
                nodes(yes, visit);
                nodes(no, visit);
            }
            Node::Key { body, .. }
            | Node::Each { body, .. }
            | Node::Presence { body, .. }
            | Node::Provide { body, .. } => nodes(body, visit),
            Node::Expression(_) => {}
        }
    }
}
