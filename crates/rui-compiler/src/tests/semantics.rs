use super::*;

#[test]
fn images_and_icons_are_distinct_leaf_contracts() {
    for (tag, bad, why) in [
        (r#"<image src="icon.svg"/>"#, r#""icon.svg""#, "PNG"),
        (
            r#"<image src="https://host/a.png"/>"#,
            r#""https://host/a.png""#,
            "relative",
        ),
        (r#"<icon path="../x.svg"/>"#, r#""../x.svg""#, "relative"),
        (r#"<icon path="photo.jpg"/>"#, r#""photo.jpg""#, "SVG"),
        (
            r#"<image src="a.png" fit="stretch"/>"#,
            r#""stretch""#,
            "fit",
        ),
    ] {
        rejected(&format!("fn App() -> View {{ return ({tag}); }}"), bad, why);
    }
    let c = Compiler::default();
    for tag in [
        "<image/>",
        "<icon/>",
        r#"<image src="a.webp">child</image>"#,
        r#"<icon path="a.svg" fit="cover"/>"#,
    ] {
        assert!(
            c.compile(&format!("fn App() -> View {{ return ({tag}); }}"))
                .is_err(),
            "{tag}"
        );
    }
    let mut custom = Compiler::empty();
    custom
        .register("image", ElementSpec::new("app::Picture").text("src", true))
        .unwrap();
    custom
        .compile(r#"fn App()->View{return (<image src="local-id"/>);}"#)
        .unwrap();
}

fn rejected(source: &str, offending: &str, message: &str) {
    let compiler = Compiler::default();
    let parse = rui_syntax::parse(source).and_then(|ast| crate::validate_component(&ast));
    for err in [
        compiler.compile(source).err(),
        compiler.analyze_live(source, "App.rui").err(),
        crate::live::template(source, true).err(),
        parse.err(),
    ] {
        let err = err.expect(source);
        assert!(err.to_string().contains(message), "{source}: {err}");
        assert_eq!(&source[err.span().byte_range()], offending, "{source}");
    }
}

#[test]
fn style_attributes_are_not_erased_by_lowering() {
    for attr in [
        "#[cfg(any())]",
        "#[cfg_attr(all(), cfg(any()))]",
        "#[other]",
    ] {
        for input in [
            r#"class={["w-[200px] h-[48px]", ATTR "hidden"]}"#,
            r#"class={ATTR "hidden"}"#,
            r#"class={ATTR ["hidden"]}"#,
            r#"class={[ATTR ["hidden"]]}"#,
            r#"class={[["flex", ATTR styles()]]}"#,
            r#"class={ATTR props.style}"#,
            r#"style={{width: ATTR props.width}}"#,
            r#"style={{ATTR width: 42}}"#,
            r#"style={ATTR {width: 42}}"#,
        ] {
            let src =
                format!("fn App()->View {{return (\n<div {input}/>);}}").replace("ATTR", attr);
            rejected(&src, attr, "outer attributes");
        }
    }

    let src = r#"fn App()->View {return (<div class={{ #[cfg(any())] let ignored = 42; "flex" }}
        style={{width: { #[cfg(unix)] let n = 3; n }}}>
        <Card class={["flex", #[cfg(any())] "hidden"]}/>
    </div>);}"#;
    let compiler = Compiler::default();
    assert_eq!(rust(&compiler, src).matches("cfg (").count(), 3);
    crate::live::template(src, true).unwrap();
    crate::validate_component(&rui_syntax::parse(src).unwrap()).unwrap();

    let src = r#"fn App()->View {return (<div class={["flex", #[cfg(any())] "hidden"]}/>);}"#;
    let mut custom = Compiler::empty();
    custom
        .register("div", ElementSpec::new("crate::plain").required("class"))
        .unwrap();
    custom.compile(src).unwrap();
    crate::live::template(src, false).unwrap();
    custom
        .register("pane", ElementSpec::new("crate::pane").styled())
        .unwrap();
    assert!(custom.compile(&src.replace("div", "pane")).is_err());
}

#[test]
fn conditional_bindings_only_reserve_names_exported_to_the_branch() {
    for (condition, name) in [
        (
            "let Some(mut __nodes) = Some(rui::Children::default())",
            "__nodes",
        ),
        ("let Some((ref r#__scope, _)) = pair", "r#__scope"),
        ("let Ok(value @ Foo { key: __owner, .. }) = x", "__owner"),
        ("ok && let Some(a) = x && let Some(__slot) = a", "__slot"),
        ("let Some(__rui_source) = x && enabled", "__rui_source"),
    ] {
        rejected(
            &format!(
                "fn App()->View {{return (<div>\n{{#if {condition}}}<button/>{{/if}}</div>);}}"
            ),
            name,
            "reserved render binding",
        );
    }
    rejected(
        "fn App()->View {return (<div>{#if let Some(r#props) = other}<Panel><slot/></Panel>{/if}</div>);}",
        "r#props",
        "hides component",
    );
    for cond in [
        "let Some(state) = other()",
        "let Some(props) = other()",
        "{ let __nodes = 1; __nodes == 1 }",
        "if let Some(__nodes) = x { __nodes } else { false }",
        "test(|__nodes| __nodes)",
    ] {
        let src = format!(
            "fn App()->View {{return (<div>{{#if {cond}}}<button/>{{:else}}<slot/>{{/if}}</div>);}}"
        );
        assert!(rust(&Compiler::default(), &src).contains("button :: render"));
    }
}

#[test]
fn mixed_content_preserves_sites_fields_and_live_order() {
    let compiler = Compiler::default();
    let src = r#"fn App()->View {return (
        <Card label="title">
            <A/>"first"<fill name="side"><B/>"second"</fill>
            <C/><fill name="empty"/>"third"
        </Card>);}"#;
    for component in [
        compiler.analyze(src).unwrap(),
        compiler.analyze_live(src, "App.rui").unwrap(),
    ] {
        let root = &component.root;
        let [_, default, side, empty] = root.fields.as_slice() else {
            panic!()
        };
        assert_eq!(default.name, "children");
        assert_eq!(side.name, "side");
        assert_eq!(empty.name, "empty");
        let [Node::Call(a), _, Node::Call(c), _] = default.children().unwrap() else {
            panic!()
        };
        let [Node::Call(b), _] = side.children().unwrap() else {
            panic!()
        };
        assert_eq!((a.site, b.site, c.site), (1, 2, 3));
        assert_eq!(
            root.content_order
                .iter()
                .map(|s| (s.field, s.nodes.clone()))
                .collect::<Vec<_>>(),
            [(1, 0..2), (2, 0..2), (1, 2..3), (3, 0..0), (1, 3..4)]
        );
        let (file, plan) = compiler.generate_shared_explained(&component, 1).unwrap();
        assert_eq!(plan.reason, "stateless component");
        let code = file.into_token_stream().to_string();
        assert_eq!(code.matches("slot_scope").count(), 1);
        let mut rest = code.as_str();
        for text in [
            "A :: render",
            "first",
            "B :: render",
            "second",
            "C :: render",
            "third",
        ] {
            assert_eq!(code.matches(text).count(), 1);
            rest = rest.split_once(text).unwrap().1;
        }
    }
    assert_eq!(
        crate::live::template(src, true).unwrap().values,
        ["first", "second", "third"]
    );
    for children in [
        r#"<A/><fill name="side"><B/></fill>"#,
        r#"<fill name="side"><B/></fill><A/>"#,
        "<A/><B/>",
    ] {
        let source = format!("fn App()->View {{return (<Card>{children}</Card>);}}");
        assert!(
            compiler
                .analyze(&source)
                .unwrap()
                .root
                .content_order
                .is_empty()
        );
        assert!(!rust(&compiler, &source).contains("__rui_content"));
    }
}

#[test]
fn invalid_content_order_never_reaches_codegen() {
    let compiler = Compiler::default();
    let src = r#"fn App()->View {return (
        <Card label="title"><A/><fill name="side"><B/></fill><C/></Card>);}"#;
    let corrupt = |edit: fn(&mut Call)| {
        let mut component = compiler.analyze(src).unwrap();
        edit(&mut component.root);
        for err in [
            compiler.generate(&component).err(),
            compiler.generate_shared(&component, 1).err(),
            compiler.generate_shared_explained(&component, 1).err(),
        ] {
            let err = err.unwrap();
            assert!(err.to_string().contains("invalid content_order"));
            assert_eq!(err.span().start().line, 2);
        }
    };
    corrupt(|call| call.content_order[0].field = usize::MAX);
    corrupt(|call| call.content_order[0].field = 0);
    corrupt(|call| call.content_order[0].nodes.end = usize::MAX);
    corrupt(|call| call.content_order[2].nodes.start = 0);
    corrupt(|call| call.content_order[2].nodes.end = 0);
    corrupt(|call| call.content_order.swap(0, 2));
    corrupt(|call| call.content_order.truncate(2));
    corrupt(|call| call.fields[1].optional = true);
    corrupt(|call| call.fields[2].name = call.fields[1].name.clone());
    corrupt(|call| call.imported = false);
    corrupt(|call| {
        let Some(Binding::Children(nodes)) = &mut call.fields[1].value else {
            panic!()
        };
        let Node::Call(child) = &mut nodes[0] else {
            panic!()
        };
        child.content_order.push(ContentSegment {
            field: 1,
            nodes: 0..1,
        });
    });
}
