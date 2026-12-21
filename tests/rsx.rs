#[path = "../src/colors.rs"]
mod colors;
#[path = "../compiler.rs"]
mod compiler;

fn lower(body: &str) -> syn::Result<String> {
    let source = format!("fn test(s: &State) -> View {{ {body} }}");
    let tokens = compiler::compile(&source)?;
    syn::parse2::<syn::ItemFn>(tokens.clone())?;
    Ok(tokens.to_string())
}

#[test]
fn imports_and_rust_items_survive_alongside_views() {
    let source = r#"
        use crate::theme::{PALETTES as COLORS, label};
        use crate::brand::Brand;
        #[derive(Default)] pub struct Model { index: usize }
        impl Model { fn color(&self) -> u32 { COLORS[self.index] } }
        pub fn page(s: &Model) -> View {
            <div><Brand/><text>{label(s.color())}</text></div>
        }
        fn helper() -> usize { 42 }
    "#;
    let tokens = compiler::compile(source).unwrap();
    let file = syn::parse2::<syn::File>(tokens.clone()).unwrap();
    assert_eq!(file.items.len(), 6);
    assert!(tokens.to_string().contains("Brand ()"));
    assert!(tokens.to_string().contains("PALETTES as COLORS"));
}

#[test]
fn stateless_components_are_plain_functions() {
    let tokens = compiler::compile("pub fn Brand() -> View { <text>Rui</text> }").unwrap();
    let item = syn::parse2::<syn::ItemFn>(tokens).unwrap();
    assert!(item.sig.inputs.is_empty());
    assert!(matches!(item.vis, syn::Visibility::Public(_)));
    assert!(lower("<Brand name={s.name}/>").is_err());
    assert!(compiler::compile("fn Brand() -> View { <button onClick={go}/> }").is_err());
}

#[test]
fn static_classes_are_not_runtime_strings() {
    let rust = lower(r#"<div class="flex bg-[#00ff00]"><text>Hello, Rust!</text></div>"#).unwrap();
    assert!(rust.contains(". flex ()"));
    assert!(rust.contains("65280u32"));
    assert!(rust.contains("Hello, Rust!"));
    assert!(!rust.contains("apply_colors"));
}

#[test]
fn mixes_static_dynamic_and_inline_without_reordering() {
    let rust = lower(
        r#"<div style={{ width: s.w * 2, }} class={["w-16", s.colors, "text-[#ff0000]"]} />"#,
    )
    .unwrap();
    assert_eq!(rust.matches("apply_colors").count(), 1);
    assert!(rust.contains("w_16"));
    assert!(rust.contains("s . w * 2"));
    assert!(rust.find("text_color").unwrap() < rust.find(". w (").unwrap());
}

#[test]
fn rust_lets_generics_and_comparisons_pass_through() {
    let rust = lower("let v = Vec::<u8>::new(); let small = v.len() < 2; <text>{if small { 1 } else { 2 }}</text>").unwrap();
    assert!(rust.contains("if small"));
}

#[test]
fn each_click_has_its_own_identity_and_notifies() {
    let rust =
        lower("<div><button onClick={State::a}/><button onClick={State::b}/></div>").unwrap();
    assert!(rust.contains("rsx-0") && rust.contains("rsx-1"));
    assert_eq!(rust.matches("notify").count(), 2);
}

#[test]
fn rejects_invalid_markup_and_unknown_styles() {
    for (source, reason) in [
        ("<div></text>", "expected </div>"),
        ("<div>", "missing </div>"),
        ("<div/><div/>", "single root"),
        ("<label/>", "expected div"),
        ("<div typo={true}/>", "attribute"),
        (r#"<div class="fex"/>"#, "unsupported class: fex"),
        ("<div style={{ typo: 2 }}/>", "unsupported style property"),
    ] {
        let error = lower(source).unwrap_err().to_string();
        assert!(error.contains(reason), "{source}: {error}");
    }
}
