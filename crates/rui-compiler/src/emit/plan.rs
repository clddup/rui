//! Prove a whole component before changing its notification policy. Never
//! skip an unknown subtree merely because a sibling has a safe text binding.
use crate::ir::*;
use proc_macro2::TokenStream;
use quote::{quote, quote_spanned};
use rui_style::{Absolute::Px, Declaration as D, Length};
use std::collections::HashMap;
use syn::{Expr, Ident, Item, Lit, Stmt, Type, spanned::Spanned};

#[derive(Default)]
pub(super) struct Plan {
    fields: Vec<(Ident, Ident)>,
    selectors: HashMap<Ident, TokenStream>,
    // A template call site and a dense text slot are different namespaces.
    sites: HashMap<usize, Option<usize>>,
    groups: HashMap<String, usize>,
    leaves: Vec<TokenStream>,
}

type Refusal = (proc_macro2::Span, &'static str);

impl Plan {
    pub fn len(&self) -> usize {
        self.leaves.len()
    }

    pub fn analyze(c: &Component, compiler: &crate::Compiler) -> Result<Self, Refusal> {
        if c.state.as_ref().is_none_or(|s| s != "State") {
            return Err((c.name.span(), "stateless component"));
        }
        if let Some(project) = &c.project {
            return Err((project.span(), "explicit projection"));
        }
        if !compiler.bindings {
            return Err((c.name.span(), "automatic bindings disabled"));
        }
        if !compiler.builtins {
            return Err((c.name.span(), "not the built-in vocabulary"));
        }
        // Keep an ordinary layout root at the component boundary. A caller
        // may depend on its content metrics (e.g. alignment to the baseline).
        if c.root.tag != "div" {
            return Err((c.root.tag.span(), "expected div layout root"));
        }
        if !c.implicit_props {
            let span = c
                .before
                .iter()
                .chain(&c.after)
                .find_map(|item| match item {
                    Item::Struct(props) if props.ident == "Props" => Some(props.ident.span()),
                    _ => None,
                })
                .unwrap_or(c.name.span());
            return Err((span, "explicit Props"));
        }
        if let Some(stmt) = c.locals.first() {
            return Err((stmt.span(), "render locals"));
        }
        if c.dynamic_styles {
            return Err((c.root.tag.span(), "component has dynamic styles"));
        }
        let mut plan = Self::default();
        let mut methods = Vec::new();
        for item in c.before.iter().chain(&c.after) {
            match item {
                Item::Struct(s)
                    if s.ident == "State"
                        && s.generics.params.is_empty()
                        && plan.fields.is_empty()
                        && !s.fields.is_empty()
                        && s.fields.len() <= u64::BITS as usize
                        && s.attrs
                            .iter()
                            .all(|a| a.path().is_ident("derive") || a.path().is_ident("doc")) =>
                {
                    for field in &s.fields {
                        let Type::Path(path) = &field.ty else {
                            return Err((field.ty.span(), "non-scalar State field"));
                        };
                        let ty = path
                            .path
                            .get_ident()
                            .ok_or((field.ty.span(), "qualified State field type"))?;
                        if !field.attrs.is_empty() || path.qself.is_some() || !scalar(ty) {
                            return Err((
                                field.span(),
                                "unsupported State field type or attributes",
                            ));
                        }
                        plan.fields.push((
                            field
                                .ident
                                .clone()
                                .ok_or((field.span(), "unnamed State field"))?,
                            ty.clone(),
                        ));
                    }
                }
                // Event bodies are not rewritten: all writes go through the
                // same instance commit, including accepted async completions.
                Item::Impl(i)
                    if i.trait_.is_none()
                        && i.attrs.is_empty()
                        && i.generics.params.is_empty()
                        && i.generics.where_clause.is_none()
                        && matches!(&*i.self_ty, Type::Path(t) if t.qself.is_none() && t.path.is_ident("State")) =>
                {
                    for item in &i.items {
                        if let syn::ImplItem::Fn(method) = item {
                            methods.push(method);
                        }
                    }
                }
                Item::Fn(f) if f.attrs.is_empty() => {}
                // Imports, type aliases, local traits and item macros can
                // change name resolution, including the formatting method.
                _ => return Err((item.span(), "unsupported module item or State shape")),
            }
        }
        for method in methods {
            if let Some(bits) = plan.selector(method) {
                plan.selectors.insert(method.sig.ident.clone(), bits);
            }
        }
        plan.visit(&c.root, false)?;
        if plan.leaves.is_empty() {
            return Err((c.root.tag.span(), "no dynamic text"));
        }
        Ok(plan)
    }

    pub fn leaf(&self, site: usize) -> Option<usize> {
        self.sites[&site]
    }

    fn visit(&mut self, call: &Call, parent_width: bool) -> Result<(), Refusal> {
        let module = match call.tag.to_string().as_str() {
            "div" | "text" => "container",
            "button" => "button",
            _ => return Err((call.tag.span(), "unsupported element")),
        };
        if call.imported
            || !absolute_builtin(&call.target, module)
            || self.sites.insert(call.site, None).is_some()
        {
            return Err((call.tag.span(), "not a unique built-in site"));
        }
        let mut style = None;
        let mut children = None;
        let mut bare = true;
        for field in &call.fields {
            match &field.value {
                None if field.optional => (),
                Some(Binding::Styles(ops)) if field.name == "style" && style.is_none() => {
                    let mut rules = Vec::new();
                    for op in ops {
                        let StyleOp::Static(declarations, _) = op else {
                            return Err((field.name.span(), "non-static style"));
                        };
                        rules.extend_from_slice(declarations);
                    }
                    style = Some(rules);
                }
                Some(Binding::Children(nodes))
                    if field.name == "children" && children.is_none() =>
                {
                    children = Some(nodes.as_slice());
                }
                Some(Binding::Event(Handler::Method(Expr::Path(p))))
                    if p.attrs.is_empty()
                        && p.qself.is_none()
                        && p.path.leading_colon.is_none()
                        && p.path.segments.len() == 2
                        && p.path.segments[0].ident == "State"
                        && p.path.segments.iter().all(|s| s.arguments.is_empty()) =>
                {
                    bare = false
                }
                Some(Binding::Value(Expr::Lit(v)) | Binding::Text(Expr::Lit(v)))
                    if v.attrs.is_empty() =>
                {
                    bare = false
                }
                _ => return Err((field.name.span(), "unsupported attribute or event")),
            }
        }
        let rules = style.ok_or((call.tag.span(), "missing style binding"))?;
        let nodes = children.ok_or((call.tag.span(), "missing children binding"))?;
        if bare
            && call.tag == "text"
            && let [Node::Expression(expr)] = nodes
            && !literal_string(expr)
        {
            let (width, height) = layout(&rules, parent_width)
                .ok_or((call.tag.span(), "text layout not independently reusable"))?;
            let value = self
                .borrowed(expr)
                .ok_or((expr.span(), "unsupported text expression"))?;
            let index = self.leaves.len();
            let group = *self.groups.entry(value.to_string()).or_insert(index);
            self.sites.insert(call.site, Some(index));
            let width = match width {
                Some(px) => quote!(::core::option::Option::Some(#px)),
                None => quote!(::core::option::Option::None),
            };
            self.leaves.push(quote_spanned! {expr.span()=>
                ::rui::__private::TextBinding::new(#group, #width, #height,
                    |state: &State, __rui_reads: &mut ::core::primitive::u64| {
                        ::std::string::ToString::to_string(#value)
                    })
            });
            return Ok(());
        }
        let width = definite_width(&rules, parent_width);
        let start = self.leaves.len();
        for node in nodes {
            match node {
                Node::Text(_) => (),
                Node::Expression(e) if literal_string(e) => (),
                Node::Call(child) => self.visit(child, width)?,
                Node::Expression(e) => {
                    return Err((e.span(), "expression outside a single text leaf"));
                }
                Node::If { condition, .. } => {
                    return Err((condition.span(), "conditional subtree"));
                }
                Node::Each { iterable, .. } => return Err((iterable.span(), "repeated subtree")),
                Node::Key { key, .. } => return Err((key.span(), "keyed subtree")),
                Node::Provide { value, .. } => return Err((value.span(), "context provider")),
                Node::Presence { show, .. } => return Err((show.span(), "presence subtree")),
                Node::Slot { field, .. } => return Err((field.span(), "slot content")),
            }
        }
        // A cached GPUI view is measured without its descendants. Its
        // placeholder cannot report the original text baseline. Animated
        // ancestors also retain their original presentation path.
        if self.leaves.len() != start
            && rules
                .iter()
                .any(|r| matches!(r, D::ItemsBaseline | D::Motion(_)))
        {
            return Err((call.tag.span(), "ancestor uses baseline or motion"));
        }
        Ok(())
    }

    // Prove precisely one method shape. Keep the real call (including
    // rustc's receiver resolution, return type checks and use tracking).
    // Only the branch-dependent read mask is generated alongside it.
    fn selector(&self, method: &syn::ImplItemFn) -> Option<TokenStream> {
        let sig = &method.sig;
        let recv = sig.receiver()?;
        if !method.attrs.is_empty()
            || method.defaultness.is_some()
            || sig.constness.is_some()
            || sig.asyncness.is_some()
            || sig.unsafety.is_some()
            || sig.abi.is_some()
            || sig.variadic.is_some()
            || !sig.generics.params.is_empty()
            || sig.generics.where_clause.is_some()
            || sig.inputs.len() != 1
            || !recv.attrs.is_empty()
            || recv.colon_token.is_some()
            || !matches!(recv.reference, Some((_, None)))
            || recv.mutability.is_some()
        {
            return None;
        }
        let syn::ReturnType::Type(_, output) = &sig.output else {
            return None;
        };
        let Type::Path(result) = &**output else {
            return None;
        };
        let ty = result.path.get_ident()?;
        if result.qself.is_some() || ty == "String" {
            return None;
        }
        let [Stmt::Expr(Expr::If(i), None)] = method.block.stmts.as_slice() else {
            return None;
        };
        let (yes, no) = branches(i)?;
        let test = field(&i.cond, "self")?;
        let input = |id: &Ident| {
            let index = self.fields.iter().position(|(name, _)| name == id)?;
            Some((1u64 << index, &self.fields[index].1))
        };
        let (cond, flag) = input(test)?;
        let (a, left) = input(field(yes, "self")?)?;
        let (b, right) = input(field(no, "self")?)?;
        if flag != "bool" || left != ty || right != ty {
            return None;
        }
        let (a, b) = (a | cond, b | cond);
        Some(quote!(if state.#test { #a } else { #b }))
    }

    pub fn setup(&self) -> TokenStream {
        let count = self.fields.len();
        let cases = self.fields.iter().enumerate().map(|(i, (name, ty))| {
            if ty == "String" {
                quote!(#i => ::rui::__private::FieldRef::string(&state.#name))
            } else {
                quote!(#i => {
                    match (&state.#name as &dyn ::core::any::Any).downcast_ref::<::core::primitive::#ty>() {
                        ::core::option::Option::Some(value) => ::rui::__private::FieldRef::Scalar(*value as ::core::primitive::u128),
                        ::core::option::Option::None => ::rui::__private::FieldRef::Opaque,
                    }
                })
            }
        });
        let leaves = &self.leaves;
        quote!(::rui::__private::BindingPlan::new(#count,
            |state: &State, field| match field { #(#cases,)* _ => ::core::unreachable!() },
            const { &[#(#leaves),*] }))
    }

    fn field_ref(&self, expr: &Expr) -> Option<TokenStream> {
        let name = field(expr, "state")?;
        let i = self.fields.iter().position(|(n, _)| n == name)?;
        let bit = 1u64 << i;
        Some(
            quote_spanned!(expr.span()=> ::rui::__private::record_read(__rui_reads, #bit, &state.#name)),
        )
    }

    fn borrowed(&self, expr: &Expr) -> Option<TokenStream> {
        match expr {
            Expr::Field(_) => self.field_ref(expr),
            Expr::Paren(p) if p.attrs.is_empty() => self.borrowed(&p.expr),
            _ => {
                let value = self.lower(expr)?;
                Some(quote!(&(#value)))
            }
        }
    }

    // Record reads in place to preserve short-circuit evaluation. In
    // particular do not move potentially panicking arithmetic to dispatch.
    fn lower(&self, expr: &Expr) -> Option<TokenStream> {
        match expr {
            Expr::Field(_) => {
                let input = self.field_ref(expr)?;
                Some(quote!(*#input))
            }
            Expr::MethodCall(m)
                if m.attrs.is_empty()
                    && m.turbofish.is_none()
                    && m.args.is_empty()
                    && is_name(&m.receiver, "state") =>
            {
                let bits = self.selectors.get(&m.method)?;
                Some(
                    quote_spanned!(m.span()=> ::rui::__private::record_read(__rui_reads, #bits, #m)),
                )
            }
            Expr::Lit(l) if l.attrs.is_empty() && matches!(l.lit, Lit::Int(_) | Lit::Bool(_)) => {
                Some(quote!(#l))
            }
            Expr::Paren(p) if p.attrs.is_empty() => {
                let inner = self.lower(&p.expr)?;
                Some(quote!((#inner)))
            }
            Expr::Binary(b)
                if b.attrs.is_empty()
                    && matches!(
                        b.op,
                        syn::BinOp::And(_)
                            | syn::BinOp::Or(_)
                            | syn::BinOp::Eq(_)
                            | syn::BinOp::Ne(_)
                            | syn::BinOp::Lt(_)
                            | syn::BinOp::Le(_)
                            | syn::BinOp::Ge(_)
                            | syn::BinOp::Gt(_)
                    ) =>
            {
                let lhs = self.lower(&b.left)?;
                let rhs = self.lower(&b.right)?;
                let op = &b.op;
                Some(quote!(#lhs #op #rhs))
            }
            Expr::If(i) => {
                let cond = self.lower(&i.cond)?;
                let (yes, no) = branches(i)?;
                let yes = self.lower(yes)?;
                let no = self.lower(no)?;
                Some(quote!(if #cond { #yes } else { #no }))
            }
            _ => None,
        }
    }
}

pub(super) fn scalar(ty: &Ident) -> bool {
    matches!(
        ty.to_string().as_str(),
        "String"
            | "bool"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "usize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "isize"
    )
}

fn is_name(expr: &Expr, name: &str) -> bool {
    matches!(expr, Expr::Path(p) if p.path.is_ident(name) && p.attrs.is_empty() && p.qself.is_none())
}

pub(super) fn field<'a>(expr: &'a Expr, base: &str) -> Option<&'a Ident> {
    let Expr::Field(f) = expr else {
        return None;
    };
    let syn::Member::Named(name) = &f.member else {
        return None;
    };
    (f.attrs.is_empty() && is_name(&f.base, base)).then_some(name)
}

fn branches(i: &syn::ExprIf) -> Option<(&Expr, &Expr)> {
    let Expr::Block(no) = i.else_branch.as_ref()?.1.as_ref() else {
        return None;
    };
    if !i.attrs.is_empty() || !no.attrs.is_empty() || no.label.is_some() {
        return None;
    }
    let [Stmt::Expr(yes, None)] = i.then_branch.stmts.as_slice() else {
        return None;
    };
    let [Stmt::Expr(no, None)] = no.block.stmts.as_slice() else {
        return None;
    };
    Some((yes, no))
}

fn literal_string(e: &Expr) -> bool {
    matches!(e, Expr::Lit(l) if l.attrs.is_empty() && matches!(l.lit, Lit::Str(_)))
}

pub(super) fn absolute_builtin(target: &syn::Path, module: &str) -> bool {
    target.leading_colon.is_some()
        && target.segments.len() == 3
        && target
            .segments
            .iter()
            .zip(["rui", "elements", module])
            .all(|(s, name)| s.ident == name && s.arguments.is_empty())
}

fn definite_width(rules: &[D], parent_width: bool) -> bool {
    let mut widths = rules.iter().filter_map(|rule| match rule {
        D::Width(length) | D::Size(length) => Some(length),
        _ => None,
    });
    let definite = match widths.next() {
        Some(Length::Absolute(Px(w))) => w.is_finite() && *w > 0.,
        Some(Length::Relative(1.)) => parent_width,
        _ => false,
    };
    definite && widths.next().is_none()
}

fn layout(rules: &[D], parent_width: bool) -> Option<(Option<f32>, f32)> {
    let (mut width, mut height, mut shrink) = (None, None, false);
    for &rule in rules {
        match rule {
            D::Width(Length::Absolute(Px(w))) if width.is_none() && w.is_finite() && w > 0. => {
                width = Some(Some(w))
            }
            D::Width(Length::Relative(1.)) if width.is_none() && parent_width => width = Some(None),
            D::Height(Length::Absolute(Px(h))) if height.is_none() && h.is_finite() && h > 0. => {
                height = Some(h)
            }
            D::Shrink(0.) if !shrink => shrink = true,
            _ => return None,
        }
    }
    shrink.then_some((width?, height?))
}
