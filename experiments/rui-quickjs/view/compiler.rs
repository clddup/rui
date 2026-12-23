use super::{named, slots};
use quote::quote;
use rui_compiler::Compiler;
use std::{collections::BTreeMap, fs, path::Path};
use syn::{BinOp, Block, Expr, Item, Lit, Member, Pat, Stmt, parse_quote};

fn only(block: &Block) -> Option<&Expr> {
    match block.stmts.as_slice() {
        [Stmt::Expr(e, None)] => Some(e),
        _ => None,
    }
}

// Opt-in instrumentation. Only rewrite pure expression trees where every
// load is accounted for. Never infer an empty dependency set for escapes.
fn instrument(e: &Expr, bits: &BTreeMap<String, u32>) -> Option<Expr> {
    Some(match e {
        Expr::Field(f) if named(&f.base, "self") => {
            let Member::Named(field) = &f.member else {
                return None;
            };
            let bit = bits.get(&field.to_string())?;
            parse_quote!({ __read |= #bit; #e })
        }
        Expr::Binary(b) if matches!(b.op, BinOp::Mul(_)) => {
            let l = instrument(&b.left, bits)?;
            let r = instrument(&b.right, bits)?;
            parse_quote!((#l) * (#r))
        }
        Expr::Block(b) => instrument(only(&b.block)?, bits)?,
        Expr::If(i) => {
            let cond = instrument(&i.cond, bits)?;
            let yes = instrument(only(&i.then_branch)?, bits)?;
            let no = instrument(&i.else_branch.as_ref()?.1, bits)?;
            parse_quote!({ let condition = #cond; if condition { #yes } else { #no } })
        }
        _ => return None,
    })
}

// Generate JS expressions, NOT getters that ask Rust to evaluate a slot.
// Lazy let bindings retain the actual branch's reads, even through locals.
fn js(e: &Expr, locals: &BTreeMap<String, String>) -> String {
    match e {
        Expr::Field(f) if named(&f.base, "state") => {
            let Member::Named(id) = &f.member else {
                panic!("expected field")
            };
            format!("state[{id:?}]", id = id.to_string())
        }
        Expr::MethodCall(m)
            if named(&m.receiver, "state") && m.args.is_empty() && m.turbofish.is_none() =>
        {
            format!("state[{id:?}]()", id = m.method.to_string())
        }
        Expr::Path(p) => locals[&p.path.get_ident().expect("simple local").to_string()].clone(),
        Expr::Binary(b) if matches!(b.op, BinOp::Mul(_)) => {
            format!(
                "(Math.imul({}, {}) >>> 0)",
                js(&b.left, locals),
                js(&b.right, locals)
            )
        }
        Expr::If(i) => format!(
            "({} ? {} : {})",
            js(&i.cond, locals),
            js(only(&i.then_branch).unwrap(), locals),
            js(&i.else_branch.as_ref().unwrap().1, locals)
        ),
        Expr::Block(b) => js(only(&b.block).unwrap(), locals),
        Expr::Paren(p) => js(&p.expr, locals),
        Expr::Lit(l) if let Lit::Str(s) = &l.lit => serde_json::to_string(&s.value()).unwrap(),
        _ => panic!("unsupported View expression: {}", quote!(#e)),
    }
}

pub fn compile(out: &Path) {
    for file in ["Quote.rui", "pricing.rs", "factory.js"] {
        println!("cargo:rerun-if-changed=view/{file}");
    }
    let compiler = Compiler::default();
    let mut view = compiler.analyze(include_str!("Quote.rui")).unwrap();
    assert!(view.implicit_props && view.init.is_none() && view.state.take().is_some());
    let mut accessors = String::new();
    let mut fields = vec![];
    let mut bits = BTreeMap::new();
    for item in view.before.iter().chain(&view.after) {
        if let Item::Struct(s) = item
            && s.ident == "State"
        {
            for f in &s.fields {
                let field = f.ident.as_ref().unwrap();
                let name = field.to_string();
                let i = fields.len();
                assert!(i < 30);
                let syn::Type::Path(p) = &f.ty else {
                    panic!("scalar required")
                };
                let convert = if p.path.is_ident("bool") {
                    fields.push(quote!(u32::from(self.#field)));
                    "!!"
                } else {
                    assert!(p.path.is_ident("u32"));
                    fields.push(quote!(self.#field));
                    ""
                };
                bits.insert(name.clone(), 1u32 << i);
                accessors += &format!(
                    "Object.defineProperty(state,{name:?},{{get:()=>{convert}value({i})}});\n  "
                );
            }
        }
    }
    let n = fields.len();
    let all = (1u32 << n) - 1;
    let mut methods = vec![];
    let external = syn::parse_file(include_str!("pricing.rs")).unwrap();
    for item in external.items {
        let Item::Impl(imp) = item else { continue };
        assert!(
            imp.trait_.is_none()
                && matches!(imp.self_ty.as_ref(),syn::Type::Path(p) if p.path.is_ident("State"))
        );
        for member in imp.items {
            let syn::ImplItem::Fn(f) = member else {
                panic!("expected method")
            };
            let ident = &f.sig.ident;
            let id = methods.len();
            let name = ident.to_string();
            let fallback = quote!([self.#ident(),#all]);
            let code = match only(&f.block).and_then(|e| instrument(e, &bits)) {
                Some(body) => quote!({
                    if tracked {
                        let mut __read=0u32;
                        let result=#body;
                        [result,__read]
                    } else {#fallback}
                }),
                None => fallback,
            };
            methods.push(quote!(#id=>#code,));
            accessors +=
                &format!("Object.defineProperty(state,{name:?},{{value:()=>call({id})}});\n  ");
        }
    }
    let mut local_code = String::new();
    let mut names = BTreeMap::new();
    let locals = std::mem::take(&mut view.locals);
    for (i, stmt) in locals.iter().enumerate() {
        let Stmt::Local(local) = stmt else {
            panic!("let required")
        };
        let Pat::Ident(pat) = &local.pat else {
            panic!("expected simple local")
        };
        assert!(pat.mutability.is_none() && pat.by_ref.is_none());
        let rhs = js(&local.init.as_ref().unwrap().expr, &names);
        local_code += &format!("const local{i} = () => {rhs};\n  ");
        names.insert(pat.ident.to_string(), format!("local{i}()"));
    }
    let (mut reads, mut events) = (vec![], vec![]);
    slots(&mut view.root, &mut reads, &mut events);
    let count = reads.len();
    let bindings = reads
        .iter()
        .map(|e| format!("() => {}", js(e, &names)))
        .collect::<Vec<_>>();
    let program = include_str!("factory.js")
        .replace("/* ACCESSORS */", &accessors)
        .replace("/* LOCALS */", &local_code)
        .replace("/* BINDINGS */", &bindings.join(",\n    "));
    fs::write(out.join("view.js"), program).unwrap();

    let handlers = events
        .iter()
        .enumerate()
        .map(|(i, (e, _))| quote!(#i=>#e(self),));
    let get = fields.iter().enumerate().map(|(i, e)| quote!(#i=>#e,));
    view.implicit_props = false;
    view.before.push(parse_quote!(
        #[derive(Clone)]
        pub struct Props(pub std::rc::Rc<crate::ui::Model>);
    ));
    let module = compiler.generate(&view).unwrap();
    let source = quote! {
        #module
        pub const SLOTS:usize=#count;
        pub const ALL:u32=#all;
        impl State{
            pub fn keys(&self)->[u32;#n]{ [#(#fields),*] }
            pub fn field(&self,index:usize)->u32{match index {#(#get)* _=>unreachable!()}}
            pub fn method(&self,index:usize,tracked:bool)->[u32;2]{match index {#(#methods)* _=>unreachable!()}}
            pub fn invoke(&mut self,id:usize){ match id {#(#handlers)* _=>unreachable!()} }
            // Independent Rust oracle, used only by tests. This also type checks the input.
            #[allow(dead_code)]
            pub fn reference(&self)->Vec<String>{
                let state=self;
                #(#locals)*
                vec![#((#reads).to_string()),*]
            }
        }
    };
    fs::write(
        out.join("view.rs"),
        prettyplease::unparse(&syn::parse2(source).unwrap()),
    )
    .unwrap();
}
