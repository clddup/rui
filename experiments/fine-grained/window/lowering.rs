use rui_compiler::ir::*;
use rui_style::{Absolute::Px, Declaration as D, Length};
use syn::{Expr, Stmt, parse_quote};

// Restrict projection to scalar fields or a conditional of scalar fields.
// The generated array and condition are checked by rustc for usize/bool.
// Only the fixture's State uses this path; no inference about user-defined Deref.
fn direct(e: &Expr) -> bool {
    matches!(e,Expr::Field(f) if f.attrs.is_empty() && matches!(f.base.as_ref(),Expr::Path(p) if p.path.is_ident("state") && p.attrs.is_empty()))
}
fn tail(b: &syn::Block) -> bool {
    matches!(&b.stmts[..],[Stmt::Expr(e,None)] if direct(e))
}
fn simple(e: &Expr) -> bool {
    direct(e)
        || matches!(e,Expr::If(i) if i.attrs.is_empty() && direct(&i.cond)
        && tail(&i.then_branch) && matches!(&i.else_branch,Some((_,b)) if matches!(b.as_ref(),Expr::Block(b) if b.attrs.is_empty() && tail(&b.block))))
}

fn extract(c: &mut Call, values: &mut Vec<Expr>) -> Option<()> {
    let add = |e: &mut Expr, values: &mut Vec<Expr>| {
        if !simple(e) {
            return None;
        }
        let i = values.len();
        values.push(std::mem::replace(e, parse_quote!(view[#i])));
        Some(())
    };
    for field in &mut c.fields {
        let Some(binding) = &mut field.value else {
            continue;
        };
        match binding {
            Binding::Value(e) | Binding::TextCandidate(e) => {
                add(e, values)?;
                *binding = Binding::Value(e.clone());
            }
            Binding::Event(Handler::Capture(c)) if matches!(&*c.func, Expr::Path(_)) => {
                for arg in &mut c.args {
                    add(arg, values)?;
                }
            }
            Binding::Styles(s) if s.iter().all(|o| matches!(o, StyleOp::Static(..))) => {}
            Binding::Children(nodes) => {
                for node in nodes {
                    let Node::Call(child) = node else { return None };
                    extract(child, values)?;
                }
            }
            _ => return None,
        }
    }
    Some(())
}

// Work on a fresh IR. Discard it on refusal; never publish a partial read set.
pub fn project(c: &mut Component) -> Option<()> {
    if !c.locals.is_empty() || c.project.is_some() || c.dynamic_styles || !c.implicit_props {
        return None;
    }
    let mut fields = vec![];
    extract(&mut c.root, &mut fields)?;
    let n = fields.len();
    if n == 0 {
        return None;
    }
    c.before.push(parse_quote! {
        fn __probe_read(state:&State)->[usize;#n]{[#(#fields),*]}
    });
    c.project = Some(parse_quote!(__probe_read));
    Some(())
}

// Only the reviewed, stateless Rows child has this layout and value contract.
// Reject any change to its outer geometry instead of guessing dimensions.
pub fn height(c: &Component) -> Option<u32> {
    if c.state.is_some() || c.root.tag != "div" || c.dynamic_styles {
        return None;
    }
    let mut rules = vec![];
    for f in &c.root.fields {
        match f.value.as_ref() {
            Some(Binding::Styles(ops)) => {
                for op in ops {
                    let StyleOp::Static(v, _) = op else {
                        return None;
                    };
                    rules.extend(v.iter().copied());
                }
            }
            Some(Binding::Children(_)) | None => (),
            _ => return None,
        }
    }
    match rules.as_slice() {
        [
            D::Width(Length::Relative(1.0)),
            D::Height(Length::Absolute(Px(h))),
            D::Shrink(0.),
        ] if *h > 0. && *h < 65536. && h.fract() == 0. => Some(*h as u32),
        _ => None,
    }
}
