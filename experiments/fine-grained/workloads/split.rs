//! Extract a scroll region at a known stable site, preserving the original
//! loop, row key, callback captures and control templates.
use super::*;
use rui_style::Declaration;
use syn::{ImplItem, Item};

fn scroll(call: &mut Call) -> Option<&mut Call> {
    if call.tag == "scroll" {
        return Some(call);
    }
    call.fields
        .iter_mut()
        .find_map(|f| match f.value.as_mut()? {
            Binding::Children(nodes) => find(nodes),
            _ => None,
        })
}
fn find(nodes: &mut [Node]) -> Option<&mut Call> {
    nodes.iter_mut().find_map(|n| match n {
        Node::Call(call) if !call.imported => scroll(call),
        Node::Provide {
            body,
            comparable: true,
            ..
        } => find(body),
        _ => None,
    })
}

pub fn extract(compiler: &Compiler, c: &mut Component, dir: &str, keep: bool) -> TokenStream {
    let call = scroll(&mut c.root).expect("audited unconditional scroll");
    let site = call.site;
    let mut loops = 0;
    for f in &mut call.fields {
        if let Some(Binding::Children(nodes)) = &mut f.value {
            for node in nodes {
                if let Node::Each { key, iterable, .. } = node {
                    let expr = &**key;
                    **key = parse_quote!({crate::row();#expr});
                    loops += 1;
                    if keep && dir == "notes" {
                        **iterable = parse_quote!(state.rows.iter());
                    }
                }
            }
        }
    }
    assert_eq!(loops, usize::from(dir != "workbench"));
    if dir == "workbench" {
        for item in &mut c.before {
            if let Item::Impl(i) = item {
                for method in &mut i.items {
                    if let ImplItem::Fn(f) = method
                        && f.sig.ident == "colors"
                    {
                        f.block.stmts.insert(0, parse_quote!(crate::row();));
                    }
                }
            }
        }
    }
    if !keep {
        return quote!();
    }
    let call = scroll(&mut c.root).unwrap();
    let replacement = Call::new(
        parse_quote!(__Region),
        parse_quote!(__region),
        false,
        site,
        vec![
            Field {
                name: parse_quote!(owner),
                optional: false,
                value: Some(Binding::Value(parse_quote!(__owner.clone()))),
            },
            Field {
                name: parse_quote!(data),
                optional: false,
                value: Some(Binding::Value(parse_quote!(__data))),
            },
        ],
    );
    let mut inner = std::mem::replace(call, replacement);
    let mut height = -1f32;
    if dir == "workbench" {
        height = -2.;
        // The new outer box owns the fixed width, inner scroll fills its height.
        let ops = inner
            .fields
            .iter_mut()
            .find_map(|f| match &mut f.value {
                Some(Binding::Styles(ops)) => Some(ops),
                _ => None,
            })
            .unwrap();
        ops.push(StyleOp::Static(
            vec![Declaration::FlexFactor(1.)],
            inner.tag.span(),
        ));
    }
    let mut child = compiler
        .analyze("fn Region() -> View { return (<div/>); }")
        .unwrap();
    child.implicit_props = false;
    child.root = inner;
    let code = compiler.generate(&child).unwrap();
    let mut reads = std::collections::BTreeSet::new();
    direct_reads(quote!(#code), &mut reads);
    let (inputs, prepare) = projection(c, dir, reads);
    // Each site holds one immutable snapshot. Compare borrowed values first.
    // The retained view owns only an Rc and a weak event owner.
    c.locals.push(parse_quote! {
        let __data=__scope.native_slot(#site,|_,_|None::<std::rc::Rc<__region::Data>>,|last|{
            #prepare
        }).1;
    });
    child.locals.push(parse_quote!(let __owner=props.owner;));
    child.locals.push(parse_quote!(let state=&*props.data;));
    if dir == "notes" {
        child.locals.push(parse_quote!(let positions=&state.rows;));
    }
    let generated = compiler.generate(&child).unwrap();
    quote! {
        mod __region{
            use super::*;
            #inputs
            #[derive(Clone)]
            pub(super) struct Props{
                pub(super) owner:gpui::WeakEntity<rui::__private::Instance<State>>,
                pub(super) data:std::rc::Rc<Data>,
            }
            impl PartialEq for Props{
                fn eq(&self,other:&Self)->bool{
                    self.owner.entity_id()==other.owner.entity_id()
                        && std::rc::Rc::ptr_eq(&self.data,&other.data)
                }
            }
            pub(super) fn render(scope:&mut rui::native::Scope<'_>,props:Props)->rui::native::View{
                scope.retained_component(#height,inner::render,props)
            }
            mod inner{use super::*; #generated}
        }
    }
}

// Examine tokens recursively, including imported Rui Kit builder arguments.
// Reject a bare state, a dynamic path, or an unreviewed method. This lexical
// walk is limited to the hash-pinned examples, not arbitrary user macros.
fn direct_reads(tokens: TokenStream, out: &mut std::collections::BTreeSet<String>) {
    use proc_macro2::TokenTree::*;
    let tokens: Vec<_> = tokens.into_iter().collect();
    for (i, t) in tokens.iter().enumerate() {
        match t {
            Group(g) => direct_reads(g.stream(), out),
            Ident(id) if id == "state" => {
                let [Punct(dot), Ident(name), ..] = &tokens[i + 1..] else {
                    panic!("state escapes")
                };
                assert_eq!(dot.as_char(), '.');
                out.insert(name.to_string());
            }
            _ => (),
        }
    }
}
fn projection(
    c: &mut Component,
    dir: &str,
    mut reads: std::collections::BTreeSet<String>,
) -> (TokenStream, TokenStream) {
    if dir == "notes" {
        assert_eq!(
            reads.into_iter().collect::<Vec<_>>(),
            ["editing_locked", "rows", "selected"]
        );
        // Source-pinned proof: label reads title only. Keep the original
        // function body but compile it against a narrower row type.
        let index = c
            .before
            .iter()
            .position(|i| matches!(i,Item::Fn(f) if f.sig.ident=="label"))
            .unwrap();
        let label = c.before.remove(index);
        return (
            quote! {
                pub(super) struct Note{pub(super) id:usize,pub(super) title:String}
                #label
                pub(super) struct Data{
                    pub(super) selected:Option<usize>,pub(super) locked:bool,pub(super) rows:Vec<Note>
                }
                impl Data{fn editing_locked(&self)->bool{self.locked}}
            },
            quote! {
                let locked=state.editing_locked();
                let rows=||positions.iter().map(|&i| &state.draft.snippets[i]);
                if let Some(old)=last.as_ref() && old.selected==state.selected && old.locked==locked
                    && old.rows.len()==positions.len()
                    && old.rows.iter().zip(rows()).all(|(a,b)|a.id==b.id && a.title==b.title){
                    return old.clone()
                }
                let next=std::rc::Rc::new(__region::Data{
                    selected:state.selected,locked,
                    rows:rows().map(|row|__region::Note{id:row.id,title:row.title.clone()}).collect()
                });
                *last=Some(next.clone());
                next
            },
        );
    }
    let mut functions = quote!();
    if dir == "starter" {
        let item = c
            .before
            .iter_mut()
            .find_map(|i| match i {
                Item::Struct(s) if s.ident == "Item" => Some(s),
                _ => None,
            })
            .unwrap();
        item.attrs.push(parse_quote!(#[derive(Clone,PartialEq)]));
        assert!(reads.contains("items"));
    } else {
        let colors = c
            .before
            .iter_mut()
            .find_map(|i| {
                let Item::Impl(i) = i else { return None };
                let index = i
                    .items
                    .iter()
                    .position(|f| matches!(f,ImplItem::Fn(f) if f.sig.ident=="colors"))?;
                // The original theme contrast test still calls State::colors.
                let copy = i.items[index].clone();
                if let ImplItem::Fn(f) = &mut i.items[index] {
                    f.attrs.push(parse_quote!(#[allow(dead_code)]));
                }
                Some(copy)
            })
            .unwrap();
        functions = quote!(impl Data{#colors});
        assert!(reads.remove("colors"));
    }
    let state = c
        .before
        .iter()
        .find_map(|i| match i {
            Item::Struct(s) if s.ident == "State" => Some(s),
            _ => None,
        })
        .unwrap();
    let fields = reads
        .iter()
        .map(|n| format_ident!("{n}"))
        .collect::<Vec<_>>();
    let ty = fields.iter().map(|n| {
        &state
            .fields
            .iter()
            .find(|f| f.ident.as_ref() == Some(n))
            .unwrap()
            .ty
    });
    (
        quote! {
            pub(super) struct Data{#(pub(super) #fields:#ty,)*}
            #functions
        },
        quote! {
            if let Some(old)=last.as_ref() && true #(&& old.#fields==state.#fields)*{
                return old.clone()
            }
            let next=std::rc::Rc::new(__region::Data{#(#fields:state.#fields.clone(),)*});
            *last=Some(next.clone());
            next
        },
    )
}
