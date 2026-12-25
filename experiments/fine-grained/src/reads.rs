//! Syntactic opportunities, never used to suppress a UI update.
//! Count once per expression site that mentions a visible state root.
use rui_compiler::ir::*;
use syn::{
    Expr,
    visit::{self, Visit},
};

#[derive(Default)]
struct Mentions(bool);
impl<'a> Visit<'a> for Mentions {
    fn visit_expr_path(&mut self, path: &'a syn::ExprPath) {
        self.0 |= path.path.is_ident("state");
        visit::visit_expr_path(self, path);
    }
}
fn direct(e: &Expr) -> bool {
    match e {
        Expr::Paren(x) => direct(&x.expr),
        Expr::Reference(x) if x.mutability.is_none() => direct(&x.expr),
        Expr::Field(x) => matches!(&*x.base,Expr::Path(p) if p.path.is_ident("state")),
        _ => false,
    }
}
pub fn count(component: &Component) -> [usize; 2] {
    let mut out = [0, 0];
    let mut record = |e: &Expr| {
        let mut read = Mentions::default();
        read.visit_expr(e);
        if read.0 {
            out[0] += 1;
            out[1] += usize::from(direct(e));
        }
    };
    for s in &component.locals {
        match s {
            syn::Stmt::Local(l) => {
                if let Some(i) = &l.init {
                    record(&i.expr);
                    if let Some((_, d)) = &i.diverge {
                        record(d)
                    }
                }
            }
            syn::Stmt::Expr(e, _) => record(e),
            _ => {}
        }
    }
    call(&component.root, &mut record);
    out
}
fn call(c: &Call, f: &mut impl FnMut(&Expr)) {
    use Binding::*;
    for field in &c.fields {
        let Some(b) = &field.value else { continue };
        match b {
            Text(e) | Value(e) | TextCandidate(e) | OwnedValue(e) | Borrowed(e) => f(e),
            Event(Handler::Method(e) | Handler::Forward(e) | Handler::Adapt(e)) => f(e),
            Event(Handler::Capture(c)) => {
                for e in &c.args {
                    f(e)
                }
            }
            Styles(styles) => {
                for style in styles {
                    match style {
                        StyleOp::Inline(_, _, e)
                        | StyleOp::Color(_, _, e)
                        | StyleOp::Dynamic(e) => f(e),
                        StyleOp::Static(..) | StyleOp::Native(..) => {}
                    }
                }
            }
            Children(body) => nodes(body, f),
        }
    }
}
fn nodes(body: &[Node], f: &mut impl FnMut(&Expr)) {
    for node in body {
        match node {
            Node::Call(c) => call(c, f),
            Node::Text(_) => {}
            Node::Slot { fallback, .. } => nodes(fallback, f),
            Node::Expression(e) => f(e),
            Node::If { condition, yes, no } => {
                f(condition);
                nodes(yes, f);
                nodes(no, f);
            }
            Node::Presence {
                show, policy, body, ..
            } => {
                f(show);
                if let Some(e) = policy {
                    f(e)
                }
                nodes(body, f);
            }
            Node::Provide { value, body, .. } => {
                f(value);
                nodes(body, f);
            }
            Node::Key { key, body, .. } => {
                f(key);
                nodes(body, f);
            }
            Node::Each {
                iterable,
                key,
                body,
                ..
            } => {
                f(iterable);
                f(key);
                nodes(body, f);
            }
        }
    }
}
