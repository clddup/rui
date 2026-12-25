use crate::{Compiler, ElementSpec, ir::*};
use quote::ToTokens;

mod bindings;
mod hooks;
mod semantics;
mod text_props;

fn rust(compiler: &Compiler, source: &str) -> String {
    compiler
        .compile(source)
        .unwrap()
        .into_token_stream()
        .to_string()
}

fn field<'a>(call: &'a Call, name: &str) -> &'a Field {
    call.fields.iter().find(|f| f.name == name).unwrap()
}

fn binding<'a>(call: &'a Call, name: &str) -> &'a Binding {
    field(call, name).value.as_ref().unwrap()
}

#[test]
fn imported_matching_names_keep_the_builder_protocol_and_scope_the_literal_lint() {
    let code = rust(
        &Compiler::default(),
        "use crate::Grid; fn App() -> View {
            let rows = data();
            return (<div><Grid rows={rows}/><Grid rows={other}/></div>);
        }",
    );
    assert_eq!(code.matches("redundant_field_names").count(), 1);
    assert!(code.contains("rows : rows"));
    assert!(code.contains("rows : other"));
}

#[test]
fn literal_text_expressions_remain_static_and_calls_are_not_duplicated() {
    let code = rust(
        &Compiler::default(),
        r#"fn App() -> View {
        return (<div><text>{"static"}</text><text>{caption()}</text></div>);
    }"#,
    );
    assert_eq!(code.matches("caption ()").count(), 1);
    assert_eq!(code.matches("to_string").count(), 1);
    assert!(code.contains("text (\"static\")"));
}

#[test]
fn slots_and_loops_transfer_children_without_collecting_an_iterator() {
    let code = rust(
        &Compiler::default(),
        "pub struct Props { pub children: rui::Children, pub header: rui::Children }
        fn App() -> View { return (<div>
            <slot name=\"header\">fallback</slot>
            <slot/>
            {#each rows() as item (item)}{item}{/each}
        </div>); }",
    );
    assert_eq!(code.matches("__append (__slot)").count(), 2);
    assert!(code.contains("__append (__scope . rows"));
    assert_eq!(code.matches("rows ()").count(), 1);
}

#[test]
fn single_key_borrows_once_without_a_list_and_preserves_slot_rules() {
    let compiler = Compiler::default();
    let code = rust(
        &compiler,
        "fn App() -> View { return (<div>{#key derive_key()}<A/><B/>{/key}</div>); }",
    );
    assert_eq!(code.matches("derive_key").count(), 1);
    assert_eq!(code.matches("__scope . with_key").count(), 1);
    assert!(!code.contains(". rows") && !code.contains("into_iter"));
    assert_eq!(code.matches("__scope . child").count(), 2);
    let slots = "pub struct Props {pub children: rui::Children} fn App() -> View {return (<div>{#key id}<slot/>{/key}</div>);}";
    compiler.compile(slots).unwrap();
    assert!(
        compiler
            .compile(&slots.replace("{/key}", "{/key}<slot/>"))
            .is_err()
    );
    assert!(
        compiler
            .compile(
                &slots
                    .replace("{#key id}", "{#each xs as x (x)}{#key x}")
                    .replace("{/key}", "{/key}{/each}")
            )
            .is_err()
    );
}

#[test]
fn each_borrows_the_key_expression_once_before_moving_the_item() {
    let code = rust(
        &Compiler::default(),
        "fn App() -> View { return (<div>{#each items as row (derive_key(&row))}<Row value={row}/>{/each}</div>); }",
    );
    assert_eq!(code.matches("derive_key").count(), 1);
    assert!(code.contains("RowKey (& (derive_key"));
    assert!(code.contains("EncodeRowKey as _"));
}

#[test]
fn module_items_and_component_declarations_survive_lowering() {
    let source = r#"
        use crate::theme::{PALETTES as COLORS, label};
        use crate::Brand;
        pub struct Props { pub index: usize }
        #[derive(Default)] struct State { count: usize }
        fn helper<T>(v: &[T]) -> bool { v.len() < 2 && "</fake>".is_empty() }
        fn App() -> View { return (
        <div><Brand/><text>{label(COLORS[props.index], state.count)}</text></div>); }"#;
    let compiler = Compiler::default();
    let component = compiler.analyze(source).unwrap();
    assert!(component.state.is_some() && !component.implicit_props);
    let code = rust(&compiler, source);
    assert!(code.contains("PALETTES as COLORS"));
    assert_eq!(code.matches("struct Props").count(), 1);
    assert!(code.contains("Brand :: render") && code.contains("with_state"));
    assert_eq!(code.matches("__scope . returned").count(), 1);
    assert!(code.contains("__scope . returned (0"));
    assert_eq!(code.matches("__scope . child").count(), 2);
}

#[test]
fn providers_preserve_slot_restrictions_and_nested_calls() {
    let compiler = Compiler::default();
    let source = "fn App() -> View { return (<div>{#provide palette}<Pane><slot/></Pane>{/provide}</div>); }";
    let code = rust(&compiler, source);
    assert!(code.contains("rui :: provide") && code.contains("Pane :: render"));
    assert!(
        compiler
            .analyze(
                "fn App() -> View { return (<div>{#each items as item (item)}{#provide item}<slot/>{/provide}{/each}</div>); }"
            )
            .is_err()
    );
    assert!(
        compiler
            .analyze(
                "fn App() -> View { return (<div>{#provide a}<slot/>{/provide}<slot/></div>); }"
            )
            .is_err()
    );
}

#[test]
fn explicit_initializer_keeps_other_attributes_and_original_span() {
    let source = "struct State;
        #[inline] #[rui::init]
        fn seed(_: &Props) -> State { State }
        fn App() -> View { return (<div/>); }";
    let compiler = Compiler::default();
    let component = compiler.analyze(source).unwrap();
    let init = component.init.unwrap();
    assert_eq!(init, "seed");
    assert_eq!(init.span().start().line, 3);
    let code = rust(&compiler, source);
    assert!(code.contains("inline") && code.contains("self :: seed"));
    assert!(!code.contains("rui :: init"));
    let unmarked = source.replace("#[rui::init]", "");
    assert!(compiler.analyze(&unmarked).unwrap().init.is_none());
    assert!(!rust(&compiler, &unmarked).contains("self :: seed"));
}

#[test]
fn invalid_initializer_reports_the_offending_attribute() {
    let function = "fn seed(_: &Props) -> State { State }";
    let duplicate = format!("struct State; #[rui::init] {function}");
    for (prefix, invalid, reason) in [
        ("", "#[rui::init]", "requires struct State"),
        ("struct State;", "#[rui::init()]", "expected bare"),
        (
            "struct State;",
            "#[rui::init] struct S;",
            "top-level function",
        ),
        (
            "struct State; impl State {",
            "#[rui::init] fn nested() {} }",
            "top-level function",
        ),
        (
            "struct State; fn bad() {",
            "#![rui::init] }",
            "top-level function",
        ),
        ("struct State; #[rui::init]", "#[rui::init]", "duplicate"),
        (duplicate.as_str(), "#[rui::init]", "duplicate"),
    ] {
        let source =
            format!("{prefix}\n{invalid} {function}fn App() -> View {{ return (<div/>); }}");
        let err = Compiler::default().analyze(&source).err().expect(&source);
        assert!(err.to_string().contains(reason), "{source}: {err}");
        assert_eq!(err.span().start().line, 2);
    }
}

#[test]
fn defaults_are_opt_in_and_reject_misplaced_or_duplicate_markers() {
    let compiler = Compiler::default();
    for items in [
        "struct State { #[rui::default] size: u8 }",
        "mod inner { struct Props { #[rui::default] size: u8 } }",
        "pub struct Props(#[rui::default] pub u8);",
        "pub struct Props { #[rui::default] #[rui::default(2)] pub size: u8 }",
        "pub struct Props { #[rui::default = 2] pub size: u8 }",
        "pub struct Props { #[rui::default] pub finish_props: u8 }",
    ] {
        let source = format!("\n{items}\nfn App() -> View {{ return (<div/>); }}");
        let error = compiler.analyze(&source).err().expect(items);
        assert_eq!(error.span().start().line, 2);
    }
    let plain = "pub struct Props { pub build: u8 }fn App() -> View { return (<div/>); }";
    assert!(!rust(&compiler, plain).contains("TypedBuilder"));
    let marked = plain.replace("pub build", "#[rui::default(2)] pub build");
    assert!(rust(&compiler, &marked).contains("TypedBuilder"));
}

#[test]
fn stateless_button_has_no_layout_or_backend_in_emitter() {
    let compiler = Compiler::default();
    let source = "fn App() -> View { return (<button>Rui</button>); }";
    let component = compiler.analyze(source).unwrap();
    assert!(component.state.is_none() && component.implicit_props);
    assert!(field(&component.root, "label").value.is_none());
    let named = compiler
        .analyze("fn App() -> View { return (<button label={props.action}>+</button>); }")
        .unwrap();
    assert!(matches!(binding(&named.root, "label"), Binding::Text(_)));
    assert!(matches!(binding(&component.root, "style"), Binding::Styles(plan) if plan.is_empty()));
    let code = rust(&compiler, source);
    assert!(code.contains("struct Props"));
    for forbidden in [
        "with_state",
        "gpui",
        "items_center",
        "justify_center",
        "flex",
    ] {
        assert!(!code.contains(forbidden));
    }
}

#[test]
fn empty_vocabulary_can_define_a_new_component_contract() {
    let mut compiler = Compiler::empty();
    assert!(
        compiler
            .analyze("fn App() -> View { return (<div/>); }")
            .is_err()
    );
    compiler
        .register(
            "editor",
            ElementSpec::new("crate::widgets::Editor")
                .text("value", true)
                .event("on_value_changed", true)
                .optional("once"),
        )
        .unwrap();
    let source =
        "fn App() -> View { return (<editor value={props.name} onValueChanged={props.notify}/>); }";
    let root = compiler.analyze(source).unwrap().root;
    assert_eq!(root.target.segments.last().unwrap().ident, "Editor");
    assert!(matches!(binding(&root, "value"), Binding::Text(_)));
    assert!(matches!(
        binding(&root, "on_value_changed"),
        Binding::Event(Handler::Forward(_))
    ));
    let once = field(&root, "once");
    assert!(once.optional && once.value.is_none());
    let code = rust(&compiler, source);
    assert!(code.contains("Editor :: Props") && code.contains("Editor :: render"));
    assert!(!code.contains("Default :: default"));
}

#[test]
fn invalid_registrations_do_not_poison_the_registry() {
    let mut compiler = Compiler::default();
    for tag in ["div", "slot", "fill", "script", "Upper", "bad-tag", "fn"] {
        assert!(compiler.register(tag, ElementSpec::new("Widget")).is_err());
    }
    for spec in [
        ElementSpec::new("bad path"),
        ElementSpec::new("Widget<T>"),
        ElementSpec::new("Widget").required("x").optional("x"),
        ElementSpec::new("Widget").styled().required("class"),
        ElementSpec::new("Widget").children().optional("children"),
        ElementSpec::new("Widget").event("onEdit", true),
    ] {
        assert!(compiler.register("widget", spec).is_err());
    }
    compiler
        .register("widget", ElementSpec::new("Widget").required("online"))
        .unwrap();
    let root = compiler
        .analyze("fn App() -> View { return (<widget online={true}/>); }")
        .unwrap()
        .root;
    assert!(matches!(binding(&root, "online"), Binding::Value(_)));
    assert!(compiler.class("p-7", "p-2").is_err());
    assert!(compiler.class("frame", "fex").is_err());
    compiler.class("frame", "p-7").unwrap();
    assert!(compiler.class("frame", "p-8").is_err());
}

#[test]
fn imported_component_snake_case_is_a_plain_rust_field() {
    let root = Compiler::default()
        .analyze("fn App() -> View { return (<Product on_sale={true} onSaleChanged={props.changed}/>); }")
        .unwrap()
        .root;
    assert!(matches!(binding(&root, "on_sale"), Binding::Value(_)));
    assert!(matches!(
        binding(&root, "on_sale_changed"),
        Binding::Event(_)
    ));
}

#[test]
fn native_utility_names_are_unique_and_static_components_omit_the_lookup_table() {
    let mut compiler = Compiler::default();
    assert!(compiler.utility("flex", "crate::styles::apply").is_err());
    assert!(compiler.utility("pane", "relative::apply").is_err());
    compiler.utility("pane", "crate::styles::apply").unwrap();
    assert!(compiler.class("pane", "p-3").is_err());
    let code = rust(
        &compiler,
        r#"fn App() -> View { return (<div class="pane"/>); }"#,
    );
    assert!(code.contains("crate :: styles :: apply") && !code.contains("__RUI_UTILITIES"));
}

#[test]
fn static_styles_are_typed_before_emission() {
    let compiler = Compiler::default();
    let source = r#"fn App() -> View { return (<div class="flex p-3.5 w-[123px] bg-[#00ff00]">Hello, Rust!</div>); }"#;
    let root = compiler.analyze(source).unwrap().root;
    let Binding::Styles(plan) = binding(&root, "style") else {
        panic!()
    };
    let [StyleOp::Static(rules, _)] = &plan[..] else {
        panic!()
    };
    assert_eq!(rules.len(), 4);
    assert_eq!(
        rules[1],
        rui_style::Declaration::Padding(rui_style::Absolute::Rem(0.875))
    );
    let code = rust(&compiler, source);
    assert!(code.contains("Hello, Rust!") && code.contains("Rule :: Styled"));
    for setter in ["flex", "p", "w", "bg"] {
        assert!(code.contains(&format!("Styled :: {setter} (")));
    }
    assert!(!code.contains("Declaration ::") && !code.contains(":: gpui"));
    assert!(!code.contains("p-3.5") && !code.contains("dynamic"));
}

#[test]
fn static_chains_keep_motion_and_interaction_in_source_order() {
    let code = rust(
        &Compiler::default(),
        r##"fn App() -> View {
        return (<button class="flex-1 transition-all px-2 hover:bg-[#ff0000] opacity-50"/>);
    }"##,
    );
    assert_eq!(code.matches("Rule :: Styled").count(), 3);
    assert_eq!(code.matches("Rule :: Builtin").count(), 2);
    let mut rest = code.as_str();
    for part in [
        "Styled :: flex_1 (",
        "Styled :: flex_grow (",
        "Declaration :: Motion",
        "Styled :: px (",
        "Declaration :: Hover",
        "Styled :: opacity (",
    ] {
        rest = rest.split_once(part).unwrap().1;
    }
    let mut compiler = Compiler::default();
    compiler.class("long-list", &"flex ".repeat(160)).unwrap();
    let code = rust(
        &compiler,
        r#"fn App() -> View { return (<div class="long-list"/>); }"#,
    );
    assert_eq!(code.matches("Styled :: flex (").count(), 160);
    assert_eq!(code.matches("Rule :: Styled").count(), 1);
}

#[test]
fn static_arrays_borrow_one_plan_without_reordering_aliases_or_native_rules() {
    let mut compiler = Compiler::default();
    compiler.class("frame", "p-2 gap-4").unwrap();
    compiler.utility("pane", "crate::styles::apply").unwrap();
    let code = rust(
        &compiler,
        r#"fn App() -> View { return (<div class={["frame", "pane px-3", "pl-1"]}/>); }"#,
    );
    assert_eq!(code.matches("Styles :: from_static").count(), 1);
    assert!(!code.contains(". extend") && !code.contains("__RUI_UTILITIES"));
    let mut rest = code.as_str();
    for part in [
        "Styled :: p (",
        "Styled :: gap (",
        "Rule :: Native",
        "Styled :: px (",
        "Styled :: pl (",
    ] {
        rest = rest.split_once(part).unwrap().1;
    }
}

#[test]
fn inline_follows_ordered_static_and_dynamic_classes() {
    let mut compiler = Compiler::default();
    compiler.class("frame", "p-7 w-1/2").unwrap();
    let source = r#"fn App() -> View { return (<div style={{width: props.w * 2}} class={["frame", props.theme, "px-3"]}/>); }"#;
    let component = compiler.analyze(source).unwrap();
    let Binding::Styles(plan) = binding(&component.root, "style") else {
        panic!()
    };
    assert!(
        matches!(&plan[..], [StyleOp::Static(a, _), StyleOp::Dynamic(_), StyleOp::Static(b, _), StyleOp::Inline(rui_style::InlineProperty::Width, _, _)]
        if matches!(&compiler.utilities["frame"], Utility::Alias(rules) if a == rules) && b.len() == 1 && component.dynamic_styles)
    );
    let code = rust(&compiler, source);
    assert_eq!(code.matches(". dynamic").count(), 1);
    assert!(!code.contains("from_static"));
    assert!(code.contains("\"frame\""));
    assert_eq!(code.matches("static __RUI_UTILITIES").count(), 1);
    assert!(code.contains("InlineProperty :: Width") && !code.contains("\"width\""));
}

#[test]
fn callbacks_and_slots_bind_in_the_declaring_scope() {
    let source = r#"struct State; fn App() -> View { return (
        <Card title="Title" onClick={State::save}><button onClick={State::remove(props.id)}>Body</button><slot/></Card>); }"#;
    let compiler = Compiler::default();
    let root = compiler.analyze(source).unwrap().root;
    assert!(matches!(
        binding(&root, "on_click"),
        Binding::Event(Handler::Method(_))
    ));
    let Binding::Children(body) = binding(&root, "children") else {
        panic!()
    };
    let [Node::Call(button), Node::Slot { field, .. }] = &body[..] else {
        panic!()
    };
    assert_eq!(field, "children");
    assert!(matches!(
        binding(button, "on_click"),
        Binding::Event(Handler::Capture(_))
    ));
    let code = rust(&compiler, source);
    assert!(code.find("Body").unwrap() < code.find("Card :: render").unwrap());
}

#[test]
fn named_fills_are_typed_fields_not_implicit_default_content() {
    let compiler = Compiler::default();
    let source = r#"fn App() -> View { return (<Card><fill name="actions"><slot name="commands"><Fallback/></slot></fill></Card>); }"#;
    let root = compiler.analyze(source).unwrap().root;
    assert_eq!(root.fields.len(), 1);
    let Binding::Children(nodes) = binding(&root, "actions") else {
        panic!()
    };
    let [Node::Slot { field, fallback }] = &nodes[..] else {
        panic!()
    };
    assert_eq!(field, "commands");
    assert!(matches!(&fallback[..], [Node::Call(call)] if call.tag == "Fallback"));
    compiler.compile(source).unwrap();
}

#[test]
fn adjacent_conditions_in_slots_are_separate_statements() {
    let code = rust(
        &Compiler::default(),
        "fn App() -> View { return (<Panel>{#if first()}A{/if}{#if second()}B{/if}</Panel>); }",
    );
    assert!(code.contains("} ; if second ()"), "{code}");
    assert_eq!(code.matches("first ()").count(), 1);
    assert_eq!(code.matches("second ()").count(), 1);
}

#[test]
fn conditional_branches_and_nested_loops_have_distinct_sites() {
    let source = "fn App() -> View { return (<div>{#if ready}{#each groups as group (group.id)}{#each group.items as row (row.id)}<Row/>{/each}{/each}{:else}<Row/>{/if}</div>); }";
    let compiler = Compiler::default();
    let root = compiler.analyze(source).unwrap().root;
    let Binding::Children(body) = binding(&root, "children") else {
        panic!()
    };
    let [Node::If { yes, no, .. }] = &body[..] else {
        panic!()
    };
    let [
        Node::Each {
            site: outer, body, ..
        },
    ] = &yes[..]
    else {
        panic!()
    };
    let [
        Node::Each {
            site: inner, body, ..
        },
    ] = &body[..]
    else {
        panic!()
    };
    let ([Node::Call(a)], [Node::Call(b)]) = (&body[..], &no[..]) else {
        panic!()
    };
    let sites = std::collections::HashSet::from([root.site, *outer, *inner, a.site, b.site]);
    assert_eq!(sites.len(), 5);
    compiler.compile(source).unwrap();
}

#[test]
fn rejects_inconsistent_bindings_before_emission() {
    for (source, reason) in [
        ("<label/>", "unknown element <label>"),
        ("<div typo={true}/>", "unknown attribute `typo`"),
        ("<input value={props.name}/>", "missing required `on_input`"),
        (
            "<input value={props.name} onInput={props.edit}>x</input>",
            "does not accept children",
        ),
        (
            "<Card children={body}>Content</Card>",
            "children supplied both",
        ),
        (
            "<Card on_click={props.cb} onClick={props.cb}/>",
            "duplicate attribute for `on_click`",
        ),
        ("<div><slot/><slot/></div>", "already consumed"),
        (
            r#"<div><slot name="start"/><slot name="start"/></div>"#,
            "already consumed",
        ),
        (
            r#"<Card><fill name="footer"/><fill name="footer"/></Card>"#,
            "duplicate binding",
        ),
        (
            r#"<Card footer={x}><fill name="footer"/></Card>"#,
            "duplicate binding",
        ),
        (r#"<Card><fill name="children"/></Card>"#, "Rust slot field"),
        (r#"<div><slot name="fn"/></div>"#, "Rust slot field"),
        (r#"<div><slot name="onClick"/></div>"#, "Rust slot field"),
        (r#"<div><slot name={dynamic}/></div>"#, "literal slot name"),
        (r#"<Card><fill/></Card>"#, "literal slot name"),
        (r#"<div><fill name="body"/></div>"#, "direct child"),
        (
            r#"<Card>{#if show}<fill name="body"/>{/if}</Card>"#,
            "direct child",
        ),
        (
            "<div>{#each xs as x (x)}<Card><slot/></Card>{/each}</div>",
            "outside loops",
        ),
        (
            "<div>{#each xs as props (props)}{/each}</div>",
            "reserved loop binding",
        ),
        (
            "<div>{#each xs as __owner (__owner)}{/each}</div>",
            "reserved loop binding",
        ),
        ("<button onClick={State::click}/>", "event expects"),
        (r#"<div class="fex"/>"#, "unsupported class: fex"),
        ("<div style={{ typo: 2 }}/>", "unsupported style property"),
    ] {
        let file = format!("fn App() -> View {{ return ({source}); }}");
        let err = Compiler::default().analyze(&file).err().expect(source);
        assert!(err.to_string().contains(reason), "{source}: {err}");
    }
}

#[test]
fn failed_library_registration_does_not_install_partial_vocabulary() {
    let mut compiler = Compiler::default();
    let first = ("meter", ElementSpec::new("::widgets::meter"));
    assert!(
        compiler
            .register_all([first.clone(), ("button", ElementSpec::new("Other"))])
            .is_err()
    );
    assert!(
        compiler
            .analyze("fn App() -> View { return (<meter/>); }")
            .is_err()
    );
    compiler.register_all([first]).unwrap();
    assert!(
        compiler
            .analyze("fn App() -> View { return (<meter/>); }")
            .is_ok()
    );
}

#[test]
fn raw_identifiers_do_not_bypass_template_reserved_names() {
    let compiler = Compiler::default();
    for source in [
        "<Card onClick={props.action} r#on_click={true}/>",
        "<div>{#each items as r#__scope (1)}<Card/>{/each}</div>",
        "<div>{#each items as r#state (1)}<Card/>{/each}</div>",
    ] {
        let file = format!("fn App() -> View {{ return ({source}); }}");
        assert!(compiler.analyze(&file).is_err(), "{source}");
    }
    compiler
        .compile("fn App() -> View { return (<text>{props.r#type}</text>); }")
        .unwrap();
}

#[test]
fn event_capture_limit_is_checked_before_codegen() {
    let compiler = Compiler::default();
    let source = "struct State; fn App() -> View { return (<button onClick={State::go(0,1,2,3,4,5,6,7)}/>); }";
    compiler.compile(source).unwrap();
    let error = compiler
        .compile(&source.replace("7)", "7,8)"))
        .err()
        .unwrap();
    assert!(error.to_string().contains("at most 8"));
}

#[test]
fn locals_bind_inside_state_scope_and_cannot_hide_render_bindings() {
    let compiler = Compiler::default();
    let source = "struct State; fn App() -> View { let title = state.title(&props); return (<text>{title}</text>); }";
    let code = rust(&compiler, source);
    assert!(code.find("with_state").unwrap() < code.find("let title").unwrap());
    for pat in [
        "state",
        "r#props",
        "(ok, __owner)",
        "Some(__scope)",
        "[props, ..]",
    ] {
        let invalid = source.replace("let title", &format!("let {pat}"));
        let error = compiler.analyze(&invalid).err().unwrap();
        assert_eq!(error.to_string(), "reserved render binding");
    }
}

#[test]
fn render_stays_between_lexically_scoped_macro_declarations() {
    let code = rust(
        &Compiler::default(),
        "macro_rules! label { () => { 11 } }
fn App() -> View { let n = label!(); return (<text>{n}</text>); }
macro_rules! label { () => { 22 } }",
    );
    let render = code.find("fn render").unwrap();
    assert!(code.find("11").unwrap() < render && render < code.find("22").unwrap());
}

#[test]
fn state_styles_require_the_builtin_button_and_validate_whole_plans() {
    let mut c = Compiler::default();
    c.class("hint", "hover:opacity-90").unwrap();
    c.utility("native", "crate::native").unwrap();
    for classes in [
        r#""hint native""#,
        r#"["native", props.style, "hint"]"#,
        r#"["hint", "native"]"#,
    ] {
        let s = format!("fn App() -> View {{ return (\n<button class={{{classes}}}/>); }}");
        let error = c.analyze(&s).err().unwrap();
        assert!(error.to_string().contains("native styles"));
        assert_eq!(error.span().start().line, 2);
    }
    let s = r#"fn App() -> View { return (<button class="hover:opacity-50"/>); }"#;
    c.compile(s).unwrap();
    assert!(
        c.analyze(
            &s.replace("button", "div")
                .replace("hover:opacity-50", "hint")
        )
        .is_err()
    );
    let mut custom = Compiler::empty();
    custom
        .register("button", ElementSpec::new("crate::button").styled())
        .unwrap();
    assert!(custom.analyze(s).is_err());
    let baseline = crate::live::template(s, true).unwrap();
    assert_eq!(baseline.values, ["hover:opacity-50"]);
    assert_eq!(
        baseline.layout,
        crate::live::template(&s.replace("hover:opacity-50", "active:bg-[#336699]"), true)
            .unwrap()
            .layout
    );
    for invalid in [
        s.replace("button", "div"),
        s.replace("hover:opacity-50", "hover:p-2"),
    ] {
        assert!(
            crate::live::template(&invalid, true)
                .unwrap()
                .values
                .is_empty()
        );
    }
    assert!(crate::live::template(s, false).unwrap().values.is_empty());
}

#[test]
fn static_state_in_a_dynamic_plan_retains_its_own_location() {
    let mut compiler = Compiler::default();
    compiler.utility("custom", "crate::custom").unwrap();
    let code = rust(
        &compiler,
        r#"fn App() -> View {
        let style = "custom";
        return (<button class={[
            "hover:opacity-50",
            style,
        ]}/>);
    }"#,
    );
    assert!(
        code.contains(". at (__rui_source , 4usize , 13usize) . extend"),
        "{code}"
    );
    assert!(
        code.contains(". at (__rui_source , 5usize , 13usize) . dynamic"),
        "{code}"
    );
}

#[test]
fn event_adapters_work_without_state_and_never_use_direct_replay() {
    let code = rust(
        &Compiler::default(),
        r#"
        pub struct Props { pub on_change: rui::Callback<u32> }
        fn Signal() -> View {
            return (<div>
                <Slider onChange={props.on_change.filter_map_input(channel(8))}/>
                <button onClick={props.on_change.map_input(|()| 42)}/>
            </div>);
        }
    "#,
    );
    assert_eq!(code.matches("channel (8)").count(), 1);
    assert!(!code.contains("with_state") && !code.contains("retained_button"));
    let alias = rust(
        &Compiler::default(),
        "pub type Props = crate::Dialog::Props; fn Drawer() -> View { return (<div><slot/></div>); }",
    );
    assert!(!alias.contains("struct Props"));
}
