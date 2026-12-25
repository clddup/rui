//! Keep the application sources identical across the two builds.
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use rui_compiler::{Compiler, ir::*};
use sha2::{Digest, Sha256};
use std::{env, fs, path::PathBuf};
use syn::parse_quote;
mod split;

fn read(dir: &str, name: &str) -> String {
    let path = format!("../../../examples/{dir}/src/{name}.rui");
    println!("cargo:rerun-if-changed={path}");
    fs::read_to_string(path).unwrap().replace("\r\n", "\n")
}

fn main() {
    println!("cargo:rerun-if-changed=split.rs");
    println!("cargo:rerun-if-changed=build.rs");
    let compiler = Compiler::default();
    let mut out = TokenStream::new();
    for name in ["DataDesk", "History", "Schedule", "GridDesk", "FileDesk"] {
        let code = compiler.compile(&read("workbench", name)).unwrap();
        let id = format_ident!("{name}");
        out.extend(quote!(#[allow(non_snake_case)] mod #id{#code}));
    }
    // These are closed audits. A changed application requires rechecking the
    // input set and the enclosing layout before it can count as a success.
    for (dir, name, digest) in [
        (
            "starter",
            "App",
            "f2dc618b99dfed03c99db71319fb259ce7f9a3d527be576b013d03d97e6de738",
        ),
        (
            "notes",
            "Notes",
            "c527c06513f4e5d14ec37a68760ae2502266acb91393522f49eed4fe7eaef112",
        ),
        (
            "workbench",
            "Workbench",
            "d6117ea7610f80907cfb28ae4f06f40cfce5ee2f99b8dfdfbc20da841f470b9b",
        ),
    ] {
        let source = read(dir, name);
        assert_eq!(
            Sha256::digest(source.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>(),
            digest,
            "review {name} again"
        );
        for keep in [false, true] {
            let mut c = compiler.analyze(&source).unwrap();
            let id = format_ident!("{}_{}", dir, if keep { "split" } else { "plain" });
            let helpers = split::extract(&compiler, &mut c, dir, keep);
            let probe = instrument(&mut c, dir);
            let code = compiler.generate(&c).unwrap();
            out.extend(quote!(mod #id{#code #helpers #probe}));
        }
    }
    let dest = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("apps.rs");
    fs::write(dest, prettyplease::unparse(&syn::parse2(out).unwrap())).unwrap();
}

fn instrument(c: &mut Component, dir: &str) -> TokenStream {
    // Exercise original methods via Rui dispatch. Only fixture setup is batched.
    let (setup, edit, change, visible) = match dir {
        "starter" => (
            quote! {for i in 0..96 { self.edit(format!("清单 {i}")); self.add(); }},
            quote!(self.edit(text)),
            quote! {match n {
                0=>self.check(0,true),1=>self.theme(true),2=>self.clear(),
                3=>self.add(),4=>self.check_all(true),5=>self.check_all(false),
                6=>self.theme(false),7=>self.check(96,true),_=>unreachable!()
            }},
            quote! {format!("{}|{}|{}|{}|{}",state.draft,state.items.len(),completed,state.dark,state.items.last().map_or(0,|i|i.id))},
        ),
        "notes" => (
            quote! {for i in 0..96 { self.add(); self.rename(self.session,i,format!("片段 {i}")); }},
            quote!(self.write(self.session, self.selected.unwrap(), text)),
            quote! {match n {
                0=>self.select(0),1=>self.rename(self.session,0,"新标题".into()),
                2=>self.search("新标题".into()),3=>self.search("不存在".into()),
                4=>self.search(String::new()),5=>self.remove(self.session,0),
                6=>self.add(),7=>self.write(0,0,"过期回调".into()),
                8=>self.search("命中".into()),9=>self.write(self.session,96,"命中".into()),
                10=>self.write(self.session,96,"移除".into()),11=>self.search(String::new()),_=>unreachable!()
            }},
            quote! {format!("{}|{}|{}|{}|{}",state.active().map_or("",|n|&n.body),positions.len(),state.selected.unwrap_or(999),state.query,state.active().map_or("",|n|&n.title))},
        ),
        "workbench" => (
            quote! {},
            quote!(self.edit(text)),
            quote! {match n {
                0=>self.dark(true),1=>self.accent("ocean".into()),2=>self.page("compare".into()),
                3=>self.readonly(true),4=>self.cycle_size(),5=>self.page("form".into()),
                6=>self.disabled(true),7=>self.reset(),_=>unreachable!()
            }},
            quote! {format!("{}|{}|{}|{}|{}|{}|{:?}",state.name,state.page,state.dark,state.accent,state.readonly,state.disabled,state.preview_size)},
        ),
        _ => unreachable!(),
    };
    c.locals.push(
        parse_quote! {crate::record(::rui::__private::bind(&__owner,State::__drive,()),#visible);},
    );
    let churn = match dir {
        "starter" => quote!(self.check(1, i % 2 == 0)),
        "notes" => quote!(self.rename(self.session, 96, format!("改名 {i}"))),
        "workbench" => quote!(self.disabled(i % 2 == 0)),
        _ => unreachable!(),
    };
    quote! {
        impl State {
            fn __drive(&mut self, action:crate::Action){
                match action{
                    crate::Action::Churn(i)=>{#churn}
                    crate::Action::Setup=>{#setup}
                    crate::Action::Edit(text)=>{#edit}
                    crate::Action::Change(n)=>{#change}
                }
            }
        }
    }
}
