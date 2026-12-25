//! Candidate roots for owned, non-aliasing data. A syntax audit, not a type proof.
//! Treat even a *read* of self.field as a possible write, so &mut, iter_mut,
//! nested indexing, aliasing via locals and opaque methods on a field are covered.
use std::collections::{BTreeMap, BTreeSet};
use syn::{
    Expr, ImplItem, ImplItemFn, Item, Member,
    visit::{self, Visit},
};

#[derive(Default, Debug, Clone)]
pub struct Roots {
    pub names: BTreeSet<String>,
    pub fallback: BTreeSet<&'static str>,
    pub calls: BTreeSet<String>,
}

impl Roots {
    pub fn analyze(m: &ImplItemFn) -> Self {
        let mut out = Self::default();
        if m.sig.asyncness.is_some() || m.sig.unsafety.is_some() || !m.attrs.is_empty() {
            out.fallback.insert("signature");
        }
        out.visit_block(&m.block);
        out
    }
}

impl<'ast> Visit<'ast> for Roots {
    fn visit_macro(&mut self, _: &'ast syn::Macro) {
        self.fallback.insert("macro");
    }
    fn visit_attribute(&mut self, _: &'ast syn::Attribute) {
        self.fallback.insert("attribute");
    }
    fn visit_expr(&mut self, expr: &'ast Expr) {
        match expr {
            Expr::MethodCall(m)
                if matches!(&*m.receiver,Expr::Path(p) if p.path.is_ident("self") && p.attrs.is_empty())
                    && m.attrs.is_empty()
                    && m.turbofish.is_none() =>
            {
                self.calls.insert(m.method.to_string());
                for arg in &m.args {
                    self.visit_expr(arg);
                }
                return;
            }
            Expr::Field(f)
                if matches!(f.base.as_ref(), Expr::Path(p) if p.path.is_ident("self") && p.attrs.is_empty())
                    && f.attrs.is_empty() =>
            {
                if let Member::Named(field) = &f.member {
                    self.names.insert(field.to_string());
                } else {
                    self.fallback.insert("tuple");
                }
                return;
            }
            Expr::Path(p) if p.path.is_ident("self") => {
                self.fallback.insert("whole-self");
            }
            Expr::Unsafe(_) | Expr::Verbatim(_) | Expr::RawAddr(_) => {
                self.fallback.insert("opaque");
            }
            _ => {}
        }
        visit::visit_expr(self, expr);
    }
}

pub fn methods(items: &[Item]) -> impl Iterator<Item = &ImplItemFn> {
    items
        .iter()
        .filter_map(|item| match item {
            Item::Impl(i)
                if i.trait_.is_none()
                    && matches!(&*i.self_ty, syn::Type::Path(t) if t.path.is_ident("State")) =>
            {
                Some(i)
            }
            _ => None,
        })
        .flat_map(|i| &i.items)
        .filter_map(|node| match node {
            ImplItem::Fn(m) if m.sig.receiver().is_some_and(|r| r.reference.is_some()) => Some(m),
            _ => None,
        })
}

// Second estimate only. A unique spelling in this file is not proof of
// rustc's receiver resolution (traits, cfg, deref, generated impls).
pub struct Local(BTreeMap<String, Roots>);
impl Local {
    pub fn new<'a>(methods: impl Iterator<Item = &'a ImplItemFn>) -> Self {
        let mut map = BTreeMap::new();
        for m in methods {
            let name = m.sig.ident.to_string();
            let mut local = Roots::analyze(m);
            if map.contains_key(&name) {
                local.fallback.insert("duplicate");
            }
            map.insert(name, local);
        }
        Self(map)
    }
    pub fn expand(&self, mut roots: Roots) -> Roots {
        let mut seen = BTreeSet::new();
        while let Some(next) = roots.calls.pop_first() {
            if !seen.insert(next.clone()) {
                continue;
            }
            if let Some(child) = self.0.get(&next) {
                roots.names.extend(child.names.iter().cloned());
                roots.calls.extend(child.calls.iter().cloned());
                roots.fallback.extend(&child.fallback);
            } else {
                roots.fallback.insert("unresolved");
            }
        }
        roots
    }
}
