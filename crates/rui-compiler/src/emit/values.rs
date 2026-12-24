//! Ordinary renders can reuse string *values*, even when the component
//! cannot delegate notification or layout to independently cached leaves.
use super::{Plan, plan::field};
use crate::{Compiler, ir::Component};
use std::cell::Cell;
use syn::{Expr, Ident, Item, Pat, Stmt, Type};

pub(super) struct Text<'a> {
    pub leaves: Option<&'a Plan>,
    strings: Vec<&'a Ident>,
    count: Cell<usize>,
}

impl<'a> Text<'a> {
    pub fn new(c: &'a Component, compiler: &Compiler, leaves: Option<&'a Plan>) -> Self {
        let mut text = Self {
            leaves,
            strings: Vec::new(),
            count: Cell::new(0),
        };
        if leaves.is_some()
            || !compiler.bindings
            || !compiler.builtins
            || c.state.is_none()
            || c.project.is_some()
            // A macro statement/pattern could introduce another "state".
            // validate_locals already checks plain identifier bindings.
            || !c.locals.iter().all(|s| matches!(s, Stmt::Local(l)
                if l.attrs.is_empty() && matches!(&l.pat, Pat::Ident(i) if i.subpat.is_none())))
        {
            return text;
        }
        for item in c.before.iter().chain(&c.after) {
            if let Item::Struct(s) = item
                && s.ident == "State"
                && s.attrs
                    .iter()
                    .all(|a| a.path().is_ident("derive") || a.path().is_ident("doc"))
            {
                for f in &s.fields {
                    if f.attrs.is_empty()
                        && let Some(name) = &f.ident
                        && matches!(&f.ty, Type::Path(t) if t.qself.is_none() && t.path.is_ident("String"))
                    {
                        text.strings.push(name);
                    }
                }
            }
        }
        text
    }

    // Allocate only for emitted expressions. Do not look through method
    // calls, even clone(). The runtime verifies the concrete String type.
    pub fn value(&self, expr: &Expr) -> Option<usize> {
        if !self.strings.contains(&field(expr, "state")?) {
            return None;
        }
        let index = self.count.get();
        self.count.set(index + 1);
        Some(index)
    }

    pub fn count(&self) -> usize {
        self.count.get()
    }
}
