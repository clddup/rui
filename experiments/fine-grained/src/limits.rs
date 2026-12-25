use crate::roots::{Local, Roots, methods};
use std::{cell::Cell, rc::Rc};
use syn::parse_quote;

#[test]
fn syntactic_roots_cannot_prove_independent_storage() {
    struct Pair {
        a: Rc<Cell<i32>>,
        b: Rc<Cell<i32>>,
    }
    let a = Rc::new(Cell::new(0));
    let pair = Pair { b: a.clone(), a };
    let roots = Roots::analyze(&parse_quote! {fn set(&mut self){self.a.set(1);}});
    assert!(roots.fallback.is_empty());
    assert!(!roots.names.contains("b"));
    let before = pair.b.get();
    pair.a.set(1);
    assert_ne!(
        before,
        pair.b.get(),
        "b changed despite being absent from the root set"
    );
}

#[test]
fn unknown_effects_survive_recursive_method_summaries() {
    let file: syn::File = parse_quote! {
        impl State {
            fn first(&mut self){self.second();}
            fn second(&mut self){
                if self.stop {return}
                self.first();
                external!(self);
            }
            fn third(&mut self){self.unresolved();}
        }
    };
    let local = Local::new(methods(&file.items));
    let mut summaries = methods(&file.items).map(|m| local.expand(Roots::analyze(m)));
    for summary in summaries.by_ref().take(2) {
        assert!(summary.names.contains("stop"));
        assert!(summary.fallback.contains("macro"));
    }
    assert!(summaries.next().unwrap().fallback.contains("unresolved"));
}

#[test]
fn mutable_arguments_are_candidates_even_with_an_early_return() {
    let r = Roots::analyze(&parse_quote! {
        fn apply(&mut self){
            if self.locked {return;}
            std::mem::swap(&mut self.left,&mut self.right);
            self.users[self.selected].name = fetch();
        }
    });
    assert!(r.fallback.is_empty());
    assert!(r.calls.is_empty());
    assert_eq!(
        r.names,
        ["left", "right", "locked", "users", "selected"]
            .map(String::from)
            .into()
    );
}
