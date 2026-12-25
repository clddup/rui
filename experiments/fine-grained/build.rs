//! Run the real compiler frontend; extract only the Rust model from two
//! reviewed fixtures. No GPUI events are simulated by the compiler.
#[path = "src/roots.rs"]
mod roots;

use quote::quote;
use rui_compiler::ir::{Call, Node};
use std::{env, fs, path::PathBuf};
use syn::Item;

// Deliberately accept exactly "if state.x { state.y } else { state.z }".
// Generate the evaluator from the fixture IR, independently of the test oracle.
fn conditional(root: &Call) -> syn::File {
    fn only(c: &Call) -> &[Node] {
        c.fields.iter().find_map(|field| field.children()).unwrap()
    }
    fn member(e: &syn::Expr) -> &syn::Member {
        let syn::Expr::Field(field) = e else {
            panic!("expected direct field")
        };
        assert!(matches!(&*field.base,syn::Expr::Path(p) if p.path.is_ident("state")));
        &field.member
    }
    fn tail(b: &syn::Block) -> &syn::Member {
        let [syn::Stmt::Expr(e, None)] = &b.stmts[..] else {
            panic!("expected one expression")
        };
        member(e)
    }
    let Node::Call(text) = &only(root)[0] else {
        panic!("expected text")
    };
    let [Node::Expression(expr)] = only(text) else {
        panic!("expected expression")
    };
    let syn::Expr::If(branch) = &**expr else {
        panic!("expected if")
    };
    let syn::Expr::Block(no) = &*branch.else_branch.as_ref().unwrap().1 else {
        panic!("expected else")
    };
    let (flag, yes, no) = (
        member(&branch.cond),
        tail(&branch.then_branch),
        tail(&no.block),
    );
    syn::parse_quote! {
        fn tracked(s:&State)->(i32,u64){
            let reads=bit(stringify!(#flag));
            if s.#flag {(s.#yes,reads|bit(stringify!(#yes)))}
            else {(s.#no,reads|bit(stringify!(#no)))}
        }
        fn dispatch(s:&mut State,active:u64,mask:Option<u64>,action:impl FnOnce(&mut State))->bool{
            let Some(mask)=mask else { action(s); return true; };
            let watch=mask & active;
            let flag=if watch & bit(stringify!(#flag))!=0 {Some(s.#flag)}else{None};
            let yes=if watch & bit(stringify!(#yes))!=0 {Some(s.#yes)}else{None};
            let no=if watch & bit(stringify!(#no))!=0 {Some(s.#no)}else{None};
            action(s);
            flag.is_some_and(|old|old!=s.#flag) ||
            yes.is_some_and(|old|old!=s.#yes) ||
            no.is_some_and(|old|old!=s.#no)
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=src/roots.rs");
    println!("cargo:rerun-if-changed=build.rs");
    for (name, path) in [
        ("starter", "../../examples/starter/src/App.rui"),
        ("probe", "tests/Probe.rui"),
    ] {
        println!("cargo:rerun-if-changed={path}");
        let source = fs::read_to_string(path).unwrap();
        let c = rui_compiler::Compiler::default().analyze(&source).unwrap();
        let evaluator = (name == "probe").then(|| conditional(&c.root));
        let items = c
            .before
            .into_iter()
            .chain(c.after)
            .filter(|i| !matches!(i, Item::Use(_)))
            .collect::<Vec<_>>();
        let fields = items
            .iter()
            .find_map(|i| match i {
                Item::Struct(s) if s.ident == "State" => Some(
                    s.fields
                        .iter()
                        .map(|f| f.ident.clone().unwrap())
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .unwrap();
        assert!(fields.len() <= 64);
        let local = roots::Local::new(roots::methods(&items));
        let cases = roots::methods(&items).map(|m| {
            let name = m.sig.ident.to_string();
            let r = local.expand(roots::Roots::analyze(m));
            if !r.fallback.is_empty() {
                return quote!(#name=>None,);
            }
            let bits = r.names.iter().fold(0u64, |mask, n| {
                let bit = fields.iter().position(|field| field == n.as_str()).unwrap();
                mask | (1 << bit)
            });
            quote!(#name => Some(#bits),)
        });
        let bits = (0..fields.len()).map(|i| 1u64 << i);
        let bits2 = bits.clone();
        let names = fields.iter().map(ToString::to_string);
        let out = quote! {
            #(#items)*
            #evaluator
            fn candidate(method:&str)->Option<u64>{match method{#(#cases)* _=>None}}
            fn bit(field:&str)->u64{match field{#(#names=>#bits2,)* _=>panic!("unknown field")}}
            fn changed(a:&State,b:&State)->u64{
                let mut delta=0;
                #(if a.#fields!=b.#fields{delta|=#bits;};)*
                delta
            }
        };
        let outdir = PathBuf::from(env::var_os("OUT_DIR").unwrap());
        fs::write(outdir.join(format!("{name}.rs")), out.to_string()).unwrap();
    }
}
