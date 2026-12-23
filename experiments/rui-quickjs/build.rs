use quote::quote;
use rui_compiler::{
    Compiler,
    ir::{Binding, Call, Field, Handler, Node},
};
use std::{collections::BTreeMap, env, fs, path::PathBuf};
use syn::{
    Expr, Item, Member, parse_quote,
    visit::{self, Visit},
};

// Only prove direct self.field accesses. Passing &State elsewhere, opaque
// macros and nested method calls all subscribe to the whole component.
struct Reads<'a> {
    fields: &'a BTreeMap<String, u32>,
    mask: u32,
    all: u32,
}
fn named(expr: &Expr, name: &str) -> bool {
    matches!(expr,Expr::Path(path) if path.path.is_ident(name))
}
impl<'ast> Visit<'ast> for Reads<'_> {
    fn visit_expr_field(&mut self, f: &'ast syn::ExprField) {
        if named(&f.base, "self")
            && let Member::Named(name) = &f.member
        {
            self.mask |= self
                .fields
                .get(&name.to_string())
                .copied()
                .unwrap_or(self.all);
        } else {
            visit::visit_expr_field(self, f);
        }
    }
    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if path.path.is_ident("self") {
            self.mask = self.all;
        }
        visit::visit_expr_path(self, path);
    }
    fn visit_macro(&mut self, _: &'ast syn::Macro) {
        self.mask = self.all;
    }
}

struct Plan {
    fields: BTreeMap<String, u32>,
    methods: BTreeMap<String, u32>,
    reads: Vec<(Expr, String, bool, u32)>,
    actions: Vec<(Expr, String)>,
    all: u32,
}
#[path = "view/compiler.rs"]
mod view;
fn slots(call: &mut Call, reads: &mut Vec<Expr>, actions: &mut Vec<(Expr, String)>) {
    for field in &mut call.fields {
        match &mut field.value {
            Some(Binding::Children(nodes)) => {
                for node in nodes {
                    match node {
                        Node::Call(n) => slots(n, reads, actions),
                        Node::Expression(expr) => {
                            let i = reads.len();
                            reads.push((**expr).clone());
                            *node = Node::Call(Call {
                                tag: parse_quote!(ProxyText),
                                target: parse_quote!(crate::ui::label),
                                site: 1_000_000 + i,
                                imported: false,
                                fields: vec![Field {
                                    name: parse_quote!(data),
                                    optional: false,
                                    value: Some(Binding::Value(
                                        parse_quote!(props.0.labels[#i].clone()),
                                    )),
                                }],
                            });
                        }
                        Node::Text(_) => (),
                        _ => panic!("probe requires a static tree"),
                    }
                }
            }
            Some(Binding::Event(event)) => {
                let Handler::Method(Expr::Path(method)) = event else {
                    panic!("expected State::action")
                };
                assert!(
                    method.path.segments.len() == 2 && method.path.segments[0].ident == "State"
                );
                let i = actions.len();
                actions.push((
                    Expr::Path(method.clone()),
                    method.path.segments[1].ident.to_string(),
                ));
                *event = Handler::Forward(parse_quote!(props.0.callback(#i)));
            }
            _ => (),
        }
    }
}

impl Plan {
    fn record(&mut self, expr: Expr) {
        let (name, method, mask) = match &expr {
            Expr::Field(f) if named(&f.base, "state") => {
                let Member::Named(id) = &f.member else {
                    panic!("expected field")
                };
                (id.to_string(), false, self.fields[&id.to_string()])
            }
            Expr::MethodCall(m)
                if named(&m.receiver, "state") && m.args.is_empty() && m.turbofish.is_none() =>
            {
                let key = m.method.to_string();
                let deps = self.methods.get(&key).copied().unwrap_or(self.all);
                (key, true, deps)
            }
            _ => panic!("probe accepts state.field or state.method() text only"),
        };

        self.reads.push((expr, name, method, mask));
    }
    fn javascript(&self) -> String {
        let mut members = BTreeMap::new();
        let mut getters = vec![];
        for (i, (_, name, method, mask)) in self.reads.iter().enumerate() {
            let read = format!("() => {{ deps[current] |= {mask}; return read({i}); }}");
            let desc = if *method { "value" } else { "get" };
            let code = format!("Object.defineProperty(state, {name:?}, {{ {desc}: {read} }});");
            let call = if *method { "()" } else { "" };
            if !getters.contains(&format!("() => state[{name:?}]{call}")) {
                assert!(
                    members.insert(name, code).is_none(),
                    "field/method collision"
                );
            }
            getters.push(format!("() => state[{name:?}]{call}"));
        }
        let mut actions = vec![];
        for (i, (_, name)) in self.actions.iter().enumerate() {
            let code =
                format!("Object.defineProperty(state, {name:?}, {{ value: () => invoke({i}) }});");
            let action = format!("() => state[{name:?}]()");
            if !actions.contains(&action) {
                assert!(
                    members.insert(name, code).is_none(),
                    "read/action collision"
                );
            }
            actions.push(action);
        }
        include_str!("src/factory.js")
            .replace(
                "/* ACCESSORS */",
                &members.into_values().collect::<Vec<_>>().join("\n"),
            )
            .replace(
                "/* MASKS */",
                &self
                    .reads
                    .iter()
                    .map(|r| r.3.to_string())
                    .collect::<Vec<_>>()
                    .join(", "),
            )
            .replace("/* BINDINGS */", &getters.join(", "))
            .replace("/* ACTIONS */", &actions.join(", "))
    }
}

fn main() {
    println!("cargo:rerun-if-changed=src/Cart.rui");
    println!("cargo:rerun-if-changed=src/factory.js");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let compiler = Compiler::default();
    let mut view = compiler.analyze(include_str!("src/Cart.rui")).unwrap();
    assert!(view.implicit_props && view.init.is_none() && view.locals.is_empty());
    assert!(view.state.take().is_some());
    let items = view.before.iter().chain(&view.after);
    let fields = items
        .clone()
        .find_map(|i| match i {
            Item::Struct(s) if s.ident == "State" => Some(&s.fields),
            _ => None,
        })
        .unwrap();
    let n = fields.len();
    assert!((1..=30).contains(&n));
    let names = fields
        .iter()
        .map(|f| f.ident.clone().unwrap())
        .collect::<Vec<_>>();
    let keys = fields
        .iter()
        .zip(&names)
        .map(|(field, name)| match &field.ty {
            syn::Type::Path(p) if p.path.is_ident("u32") => quote!(self.#name),
            syn::Type::Path(p) if p.path.is_ident("bool") => quote!(u32::from(self.#name)),
            _ => panic!("probe supports only u32 and bool fields"),
        });
    let keys: Vec<_> = keys.collect();
    let mut plan = Plan {
        fields: names
            .iter()
            .enumerate()
            .map(|(i, k)| (k.to_string(), 1u32 << i))
            .collect(),
        methods: BTreeMap::new(),
        reads: vec![],
        actions: vec![],
        all: (1 << n) - 1,
    };
    for item in items {
        if let Item::Impl(imp) = item
            && imp.trait_.is_none()
            && matches!(&*imp.self_ty,syn::Type::Path(p) if p.path.is_ident("State"))
        {
            for f in &imp.items {
                if let syn::ImplItem::Fn(m) = f {
                    let mut r = Reads {
                        fields: &plan.fields,
                        mask: 0,
                        all: plan.all,
                    };
                    r.visit_block(&m.block);
                    plan.methods.insert(
                        m.sig.ident.to_string(),
                        if r.mask == 0 { plan.all } else { r.mask },
                    );
                }
            }
        }
    }
    let mut expressions = vec![];
    slots(&mut view.root, &mut expressions, &mut plan.actions);
    for expr in expressions {
        plan.record(expr);
    }
    assert!((1..=30).contains(&plan.reads.len()));
    view.implicit_props = false;
    view.before.push(parse_quote!(
        #[derive(Clone)]
        pub struct Props(pub std::rc::Rc<crate::ui::Model>);
    ));
    let masks = plan.reads.iter().map(|r| r.3);
    let reads = plan
        .reads
        .iter()
        .enumerate()
        .map(|(i, (expr, ..))| quote!(#i=>(#expr).to_string(),));
    let actions = plan
        .actions
        .iter()
        .enumerate()
        .map(|(i, (action, _))| quote!(#i=>#action(self),));
    let file = compiler.generate(&view).unwrap();
    let generated = quote! {
        #file
        pub const MASKS:&[u32]=&[#(#masks),*];
        impl State {
            pub fn keys(&self)->[u32;#n]{ [#(#keys),*] }
            pub fn read(&self,index:usize)->String {
                let state=self;
                match index {#(#reads)* _=>unreachable!()}
            }
            pub fn invoke(&mut self,event:usize){
                match event {#(#actions)* _=>unreachable!()}
            }
        }
    };
    fs::write(
        out.join("cart.rs"),
        prettyplease::unparse(&syn::parse2(generated).unwrap()),
    )
    .unwrap();
    fs::write(out.join("cart.js"), plan.javascript()).unwrap();
    view::compile(&out);
}
