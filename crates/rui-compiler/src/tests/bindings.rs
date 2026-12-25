use super::*;

const FIXED: &str = "w-[200px] h-[32px] shrink-0";

fn source(body: &str) -> String {
    format!(
        r#"
        #[derive(Default)]
        struct State {{ n: u32, m: u32, flag: bool, status: String }}
        impl State {{ fn tick(&mut self) {{ self.n += 1; }} }}
        fn App() -> View {{ return (
            <div class="w-[240px] flex flex-col">{body}</div>
        ); }}"#
    )
}

fn label(expr: &str) -> String {
    format!(r#"<text class="{FIXED}">{{{expr}}}</text>"#)
}

#[test]
fn fixed_sites_share_computations_not_views() {
    let mut compiler = Compiler::default();
    let branch = label("if state.flag { state.n } else { state.m }");
    let src = source(&format!(
        "{branch}{branch}{}{}<button onClick={{State::tick}}>+</button>",
        label("state.status"),
        label("state.flag && state.n > 0")
    ));
    let code = rust(&compiler, &src);
    assert!(code.contains("with_bindings"), "{code}");
    assert_eq!(code.matches("TextBinding :: new (0usize").count(), 2);
    assert_eq!(code.matches("TextBinding :: new (2usize").count(), 1);
    for i in 0..4 {
        assert!(code.contains(&format!("__rui_frame . leaf ({i}usize")));
    }
    assert!(code.contains("FieldRef :: string"));
    assert!(code.contains("downcast_ref"));
    assert!(code.contains("&&"));
    assert!(code.contains("bind (& __owner , State :: tick"));
    let component = compiler.analyze(&src).unwrap();
    assert_eq!(
        compiler
            .generate_shared(&component, 2)
            .unwrap()
            .into_token_stream()
            .to_string(),
        code
    );
    compiler.automatic_bindings(false);
    let control = rust(&compiler, &src);
    assert!(!control.contains("with_bindings"));
    assert!(control.contains("with_state"));
    assert!(control.contains("(state . status) . to_string"));
}

#[test]
fn value_only_text_preserves_rust_fallback_and_does_not_take_over_notifications() {
    let compiler = Compiler::default();
    let mut off = Compiler::default();
    off.automatic_bindings(false);
    let src = source(
        r#"{#provide 42}
        <Panel><text>{state.status}</text><text>{state.status}</text></Panel>
        <Widget value={state.status.clone()} onClick={State::tick}/>
        {/provide}"#,
    );
    let ir = compiler.analyze(&src).unwrap();
    let (_, plan) = compiler.generate_shared_explained(&ir, 1).unwrap();
    assert_eq!((plan.automatic_texts, plan.text_values), (0, 2));
    let code = rust(&compiler, &src);
    assert!(code.contains("with_text_values"));
    assert!(!code.contains("with_bindings"));
    for i in 0..2 {
        assert!(code.contains(&format!("__rui_values . text ({i}usize")));
    }
    assert_eq!(code.matches("(state . status) . to_string").count(), 2);
    assert!(!rust(&off, &src).contains("with_text_values"));
    for body in [
        "<text>{state.status.clone()}</text>",
        "{#each 0..state.n as i (i)}<text>{state.status}</text>{/each}",
        "{#key state.n}<text>{state.status}</text>{/key}",
        "{#if let Some(state) = other()}<text>{state.status}</text>{/if}",
        "<text>{state.status.as_str()}</text>",
    ] {
        let src = source(body);
        assert_eq!(rust(&compiler, &src), rust(&off, &src), "{body}");
    }
}

#[test]
fn fallback_preserves_the_entire_old_render() {
    let compiler = Compiler::default();
    let mut off = Compiler::default();
    off.automatic_bindings(false);
    let good = label("state.n");
    let base = source(&good);
    let mut cases = vec![
        format!("use other::*; {base}"),
        format!("trait Format {{}} {base}"),
        format!("struct Props {{}} {base}"),
        base.replace("n: u32", "n: Value"),
        base.replace("flag: bool", "flag: Cell<bool>"),
        base.replace("flag: bool", "#[cfg(any())] flag: bool"),
        base.replace("return (", "let x = 1; return ("),
        base.replace("<text ", "<text onClick={State::tick} "),
    ];
    for extra in [
        "{state.m}",
        "<Custom/>",
        "<text>{state.m}</text>",
        "<button disabled={state.flag}>OK</button>",
        "<button onClick={State::step(state.m)}>OK</button>",
        "{#if state.flag}Hello{/if}",
        "{#each 0..state.n as i (i)}{i}{/each}",
    ] {
        cases.push(source(&format!("{good}{extra}")));
    }
    for expr in [
        "crate::quote(state)",
        "state.total()",
        "state.m / state.n",
        "foo!(state.n)",
    ] {
        cases.push(source(&format!("{good}{}", label(expr))));
    }
    for case in cases {
        assert_eq!(rust(&compiler, &case), rust(&off, &case), "{case}");
    }
}

#[test]
fn layout_proof_uses_resolved_rules_and_original_targets() {
    let mut c = Compiler::default();
    c.class("line", "shrink-0 w-full h-[32px]").unwrap();
    let px = source(&label("state.n"));
    let full = px.replace(FIXED, "line");
    let code = rust(&c, &full);
    assert!(
        code.contains("with_bindings") && code.contains("Option :: None , 32f32"),
        "{code}"
    );
    assert!(!rust(&c, &full.replace("w-[240px]", "w-full")).contains("with_bindings"));
    for style in [
        "w-full",
        "w-[20px] h-[10px]",
        "line h-[10px]",
        "line p-1",
        "line animate-pulse",
        "shrink-0 w-auto h-[10px]",
        "w-full h-8 shrink-0",
    ] {
        assert!(
            !rust(&c, &px.replace(FIXED, style)).contains("with_bindings"),
            "{style}"
        );
    }
    let mut component = c.analyze(&px).unwrap();
    component.root.target = syn::parse_quote!(::other::container);
    assert!(
        !c.generate(&component)
            .unwrap()
            .into_token_stream()
            .to_string()
            .contains("with_bindings")
    );
    let direct_root = format!(
        "struct State {{ n:u32 }} fn App()->View {{return ({});}}",
        label("state.n")
    );
    assert!(!rust(&c, &direct_root).contains("with_bindings"));
    let mut custom = Compiler::empty();
    for tag in ["div", "text"] {
        custom
            .register(
                tag,
                ElementSpec::new("::rui::elements::container")
                    .styled()
                    .children(),
            )
            .unwrap();
    }
    assert!(!rust(&custom, &px).contains("with_bindings"));
}

#[test]
fn field_limit_does_not_truncate_or_alias_bits() {
    let compiler = Compiler::default();
    for count in [64, 65] {
        let fields = (0..count).map(|n| format!("n{n}:u32,")).collect::<String>();
        let src = format!(
            "struct State {{{fields}}} fn App()->View {{return (<div>{}</div>);}}",
            label("state.n63")
        );
        let code = rust(&compiler, &src);
        assert_eq!(code.contains("with_bindings"), count == 64);
        assert_eq!(code.contains("9223372036854775808u64"), count == 64);
    }
}

#[test]
fn selectors_record_the_chosen_branch_and_keep_the_real_call() {
    let compiler = Compiler::default();
    let item = "fn chosen(&self) -> u32 { if self.flag { self.m } else { self.n } }";
    let text = label("state.chosen()");
    let src = source(&format!("{text}{text}")).replace("fn tick", &format!("{item} fn tick"));
    let code = rust(&compiler, &src);
    assert_eq!(code.matches("TextBinding :: new (0usize").count(), 2);
    assert!(
        code.contains("if state . flag { 6u64 } else { 5u64 } , state . chosen ()"),
        "{code}"
    );
    assert!(code.contains("if self . flag { self . m } else { self . n }"));
    for (old, new) in [
        ("fn chosen", "#[cfg(any())] fn chosen"),
        ("fn chosen", "unsafe fn chosen"),
        ("fn chosen", "async fn chosen"),
        ("chosen(&self)", "chosen(&mut self)"),
        ("chosen(&self)", "chosen(&self, x: bool)"),
        ("chosen(&self)", "chosen(self: &Self)"),
        ("chosen(&self)", "chosen<T>(&self)"),
        ("-> u32", "-> u64"),
        ("if self.flag", "trace!(); if self.flag"),
        ("if self.flag", "if !self.flag"),
        ("self.m", "self.m + 1"),
        ("self.m", "crate::external(self)"),
        ("self.m", "self.nested.m"),
        ("self.m", "self.status"),
        ("self.m", "#[cfg(any())] self.m"),
        ("state.chosen()", "state.chosen(1)"),
    ] {
        let unsupported = src.replace(old, new);
        assert!(
            !rust(&compiler, &unsupported).contains("with_bindings"),
            "{new}"
        );
    }
}

#[test]
fn baseline_and_motion_ancestors_do_not_get_cached_descendants() {
    let compiler = Compiler::default();
    let inner = format!("<div>{}</div>", label("state.n"));
    for class in ["items-baseline", "animate-pulse", "translate-x-[8px]"] {
        let src = source(&inner).replace("flex-col", class);
        assert!(!rust(&compiler, &src).contains("with_bindings"), "{class}");
    }
}
