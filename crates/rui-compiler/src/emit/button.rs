//! A retained component can forward a click without treating an arbitrary
//! Callback as comparable. Prove the callback cannot escape into user code.
use crate::ir::*;
use syn::{Expr, Ident, Item, Path, Type};

use super::plan::{absolute_builtin, field};

pub(super) fn inputs(c: &Component, compiler: &crate::Compiler) -> Option<Vec<Ident>> {
    if !compiler.builtins
        || !matches!(c.retained_height, Some(RetainedHeight::Pixels(_)))
        || c.state.is_some()
        || !c.locals.is_empty()
        || c.root.imported
        || c.root.tag != "button"
        || !absolute_builtin(&c.root.target, "button")
    {
        return None;
    }
    // No custom Clone, Drop, macros, imports or aliases that could inspect
    // the forwarded handle, change its type, or introduce hidden inputs.
    let mut items = c.before.iter().chain(&c.after);
    let Item::Struct(props) = items.next()? else {
        return None;
    };
    if items.next().is_some()
        || props.ident != "Props"
        || !props.generics.params.is_empty()
        || props.generics.where_clause.is_some()
    {
        return None;
    }
    let mut clone = false;
    for attr in &props.attrs {
        if attr.path().is_ident("doc") {
            continue;
        }
        if !attr.path().is_ident("derive") {
            return None;
        }
        let derives = attr
            .parse_args_with(syn::punctuated::Punctuated::<Ident, syn::Token![,]>::parse_terminated)
            .ok()?;
        for derive in derives {
            if derive == "Clone" {
                clone = true;
            } else if derive != "Default" {
                return None;
            }
        }
    }
    if !clone {
        return None;
    }
    let mut names = Vec::new();
    let mut callback = false;
    for f in &props.fields {
        if !matches!(f.vis, syn::Visibility::Public(_)) || !f.attrs.is_empty() {
            return None;
        }
        let name = f.ident.as_ref()?;
        let Type::Path(ty) = &f.ty else {
            return None;
        };
        if ty.qself.is_some() {
            return None;
        }
        if name == "on_click" {
            if callback || !click_type(&ty.path) {
                return None;
            }
            callback = true;
        } else {
            let ty = ty.path.get_ident()?;
            if !super::plan::scalar(ty) {
                return None;
            }
            names.push(name.clone());
        }
    }
    let mut forwards = false;
    for binding in &c.root.fields {
        match &binding.value {
            None if binding.optional => (),
            Some(Binding::Event(Handler::Forward(expr)))
                if binding.name == "on_click"
                    && !forwards
                    && field(expr, "props").is_some_and(|name| name == "on_click") =>
            {
                forwards = true;
            }
            Some(Binding::Text(e) | Binding::Value(e))
                if binding.name == "label" || binding.name == "disabled" =>
            {
                if !matches!(e,Expr::Lit(l) if l.attrs.is_empty())
                    && !field(e, "props").is_some_and(|name| names.contains(name))
                {
                    return None;
                }
            }
            Some(Binding::Styles(ops))
                if ops.iter().all(|op| {
                    matches!(op, StyleOp::Static(..))
                        || matches!(op,StyleOp::Dynamic(e) if live_literal(e))
                }) => {}
            Some(Binding::Children(nodes))
                if nodes.iter().all(|node| {
                    matches!(node, Node::Text(_))
                        || matches!(node,Node::Expression(e) if live_literal(e))
                }) => {}
            _ => return None,
        }
    }
    (callback && forwards).then_some(names)
}

fn click_type(path: &Path) -> bool {
    fn direct(path: &Path) -> bool {
        path.segments.len() == 2
            && path.segments[0].ident == "rui"
            && path.segments[1].ident == "Callback"
            && path.segments.iter().all(|s| s.arguments.is_empty())
    }
    if direct(path) {
        return true;
    }
    if path.leading_colon.is_some()
        || path.segments.len() != 1
        || path.segments[0].ident != "Option"
    {
        return false;
    }
    let syn::PathArguments::AngleBracketed(args) = &path.segments[0].arguments else {
        return false;
    };
    args.args.len() == 1
        && matches!(&args.args[0],syn::GenericArgument::Type(Type::Path(t)) if t.qself.is_none() && direct(&t.path))
}

// Live rewrites literals into this exact call with three literal arguments.
// It never reads Props and Live disables replay, but its generated module
// must still accept the same non-PartialEq callback as the normal build.
fn live_literal(expr: &Expr) -> bool {
    let Expr::Call(call) = expr else {
        return false;
    };
    let Expr::Path(f) = &*call.func else {
        return false;
    };
    call.attrs.is_empty()
        && f.attrs.is_empty()
        && f.qself.is_none()
        && f.path.leading_colon.is_some()
        && f.path.segments.len() == 3
        && f.path
            .segments
            .iter()
            .zip(["rui", "__private", "live"])
            .all(|(s, name)| s.ident == name && s.arguments.is_empty())
        && call.args.len() == 3
        && call
            .args
            .iter()
            .all(|e| matches!(e,Expr::Lit(l) if l.attrs.is_empty()))
}
