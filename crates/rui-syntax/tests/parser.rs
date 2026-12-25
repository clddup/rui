use rui_syntax::{Component, Node, Value};
use syn::{Expr, Item, Lit, spanned::Spanned};

fn parse(source: &str) -> Component {
    rui_syntax::parse(source).unwrap()
}

fn error(source: &str) -> syn::Error {
    match rui_syntax::parse(source) {
        Err(error) => error,
        Ok(_) => panic!("unexpectedly accepted {source}"),
    }
}

fn view(template: &str) -> String {
    format!("fn App() -> View {{ return ({template}); }}")
}

#[test]
fn render_local_in_returned_element() {
    let component = parse(
        "fn Palette() -> View { let title = names[state.index]; return (<text>{title}</text>); }",
    );
    assert_eq!(component.name, "Palette");
    assert!(matches!(component.locals.as_slice(), [syn::Stmt::Local(_)]));
    assert!(
        matches!(&component.root.children[..], [Node::Expression(expr)]
        if matches!(expr.as_ref(), Expr::Path(p) if p.path.is_ident("title")))
    );
}

#[test]
fn rejects_legacy_script() {
    assert!(
        error("<script>struct State;</script><div/>")
            .to_string()
            .contains("需要返回 View 的组件函数")
    );
}

#[test]
fn rejects_bare_root() {
    assert!(
        error("<div/>")
            .to_string()
            .contains("需要返回 View 的组件函数")
    );
}

#[test]
fn bare_unicode_symbols_have_a_located_fix_without_rewriting_rust() {
    for symbol in ["，", "🙂"] {
        let err = error(&view(&format!("<text>\n你好{symbol}世界</text>")));
        assert_eq!(
            err.span().start(),
            proc_macro2::LineColumn { line: 2, column: 2 }
        );
        assert!(err.to_string().contains("use a string literal"));
    }
    parse(
        r#"const TEXT: &str = "🙂"; fn App() -> View { return (<text>"你好，世界！"{TEXT}</text>); }"#,
    );
}

#[test]
fn module_and_render_boundaries_ignore_rust_lookalikes() {
    let source = r#"use crate::data::{self, Row};
        const MARKER: &str = "return (<fake/>);";
        fn ready<T>(xs: &[T]) -> bool { xs.len() < 2 }
        fn App() -> View {
            let xs: Vec<u32> = vec![1, 2];
            let less = |a, b| { return a < b; };
            // return (<wrong/>);
            example!(return (<fake/>););
            if ready(&xs) { log(MARKER); }
            return (<panel active={less(1, 2)}/>);
        }
        example!(</fake>);"#;
    let component = parse(source);
    assert!(matches!(
        component.items.as_slice(),
        [Item::Use(_), Item::Const(_), Item::Fn(_), Item::Macro(_)]
    ));
    assert_eq!(component.locals.len(), 4);
    assert_eq!(
        &source[component.template_span.byte_range()],
        "(<panel active={less(1, 2)}/>)"
    );
    assert_eq!(component.root.tag.span().start().line, 10);
    assert_eq!(
        error("struct A;\nlet x = 3;\nfn App() -> View { return (<view/>); }")
            .span()
            .start()
            .line,
        2
    );
}

#[test]
fn rejects_mixed_files_invalid_signatures_and_misplaced_views() {
    for source in [
        "<script>struct A;",
        "struct A; <view/>",
        "<script></script> fn App() -> View { return (<div/>); }",
        "fn App() -> View { return (<div/>); } <div/>",
    ] {
        assert!(
            error(source)
                .to_string()
                .contains("需要返回 View 的组件函数")
        );
    }
    for header in [
        "fn app()",
        "pub fn App()",
        "fn App<T>()",
        "fn App(x: u8)",
        "async fn App()",
        "#[cfg(test)] fn App()",
    ] {
        assert!(
            error(&format!("{header} -> View {{ return (<div/>); }}"))
                .to_string()
                .contains("组件签名")
        );
    }
    assert!(
        error(&format!("{} {}", view("<a/>"), view("<b/>")))
            .to_string()
            .contains("一个组件函数")
    );
    for body in [
        "",
        "<a/>",
        "return <a/>;",
        "return (<a/>)",
        "return (<a/>); return (<b/>);",
        "if ok { return (<a/>); } return (<b/>);",
        "let child = <a/>; return (<b/>);",
    ] {
        let err = error(&format!("fn App() -> View {{ {body} }}"));
        assert!(err.to_string().contains("JSX"), "{body}: {err}");
    }
}

#[test]
fn values_depend_only_on_syntax() {
    let attrs = r#"title="你好" style={{ width: 1 }} config={{ width: 1, }} onClick={{}}"#;
    for tag in ["custom", "Custom"] {
        let component = parse(&view(&format!("<{tag} {attrs}/>")));
        let attrs = &component.root.attrs;
        let Value::Expr(Expr::Lit(lit)) = &attrs[0].1 else {
            panic!()
        };
        assert!(matches!(&lit.lit, Lit::Str(s) if s.value() == "你好"));
        assert_eq!(lit.span().source_text().unwrap(), "\"你好\"");
        for (_, value) in &attrs[1..3] {
            let Value::Object(fields) = value else {
                panic!()
            };
            assert!(matches!(fields.as_slice(), [(key, Expr::Lit(_))] if key == "width"));
        }
        assert!(matches!(&attrs[3].1, Value::Object(fields) if fields.is_empty()));
    }
}

#[test]
fn blocks_paths_closures_and_attributes_are_rust() {
    let root = parse(&view(
        r#"<widget style={{ let x = 1; x }} other={{ module::f() }}
            handler={|x| x < 1} values={{ first: f(1, 2), second: [1, 2] }}>
        {if a < b { b } else { a }}{#[cfg(debug_assertions)] debug!()}
    </widget>"#,
    ))
    .root;
    assert!(matches!(root.attrs[0].1, Value::Expr(Expr::Block(_))));
    assert!(matches!(root.attrs[1].1, Value::Expr(Expr::Block(_))));
    assert!(matches!(root.attrs[2].1, Value::Expr(Expr::Closure(_))));
    assert!(matches!(&root.attrs[3].1, Value::Object(fields)
        if matches!(fields.as_slice(), [(_, Expr::Call(_)), (_, Expr::Array(_))])));
    let [Node::Expression(first), Node::Expression(second)] = &root.children[..] else {
        panic!()
    };
    assert!(matches!(**first, Expr::If(_)));
    assert!(matches!(**second, Expr::Macro(_)));
}

#[test]
fn bare_text_retains_spacing_punctuation_and_spans() {
    let root = parse(&view("\n<a>你好,  Rust!\n第二行{n}\" + \"</a>")).root;
    let [Node::Text(text), Node::Expression(n), Node::Text(quoted)] = &root.children[..] else {
        panic!()
    };
    assert_eq!(text.value(), "你好,  Rust!\n第二行");
    assert_eq!(text.span().start().column, 3);
    assert_eq!(n.span().start().line, 3);
    assert_eq!(n.span().start().column, 4);
    assert_eq!(quoted.value(), " + ");
}

#[test]
fn key_blocks_accept_one_expression_and_balance_nested_directives() {
    let root = parse(&view(
        "<div>{#key id()}{#if ready}{#key sub}<A/>{/key}{/if}{/key}<B/></div>",
    ))
    .root;
    assert!(matches!(&root.children[..],
        [Node::Key { body, .. }, Node::Element(_)] if matches!(body[..], [Node::If { .. }])));
    for invalid in [
        "<div>{#key}{/key}</div>",
        "<div>{#key x}{:else}{/key}</div>",
        "<div>{#key x}{/each}</div>",
        "<div>{#key x}</div>",
    ] {
        assert!(
            error(&view(invalid)).to_string().contains("key"),
            "{invalid}"
        );
    }
    error(&view("<div>{#key x, y}{/key}</div>"));
}

#[test]
fn context_blocks_are_typed_expressions_with_balanced_terminators() {
    let root = parse(&view(
        "<div>{#provide state.theme()}{#if ok}<A/>{/if}{/provide}<B/></div>",
    ))
    .root;
    assert!(
        matches!(&root.children[..], [Node::Provide { body, .. }, Node::Element(_)] if matches!(body[..], [Node::If { .. }]))
    );
    for invalid in [
        "<a>{#provide x}</a>",
        "<a>{#provide x}{/if}</a>",
        "<a>{#provide x}{:else}{/provide}</a>",
    ] {
        assert!(error(&view(invalid)).to_string().contains("provide"));
    }
}

#[test]
fn nested_blocks_keep_siblings_and_rust_casts() {
    let root = parse(&view(
        "<root>
        {#if show}
            {#each 0..limit as usize as state (key(state, 2))}
                <row>{#if state > 0}{::data::get(state)}{:else}empty{/if}</row>
            {/each}
        {:else}<slot/><slot/>{/if}
        <after/>
    </root>",
    ))
    .root;
    let [Node::If { yes, no, .. }, Node::Element(after)] = &root.children[..] else {
        panic!()
    };
    assert_eq!(after.tag, "after");
    assert_eq!(no.len(), 2);
    let [
        Node::Each {
            iterable,
            item,
            key,
            body,
        },
    ] = &yes[..]
    else {
        panic!()
    };
    assert_eq!(item, "state");
    assert!(matches!(**iterable, Expr::Range(_)));
    assert_eq!(iterable.span().start().line, 3);
    assert!(matches!(**key, Expr::Call(_)));
    let [Node::Element(row)] = &body[..] else {
        panic!()
    };
    assert!(matches!(&row.children[..], [Node::If { yes, no, .. }]
        if matches!(&yes[..], [Node::Expression(_)]) && matches!(&no[..], [Node::Text(_)])));
}

#[test]
fn malformed_markup_and_unbalanced_blocks_are_rejected() {
    for (source, reason) in [
        ("<a/><b/>", "single root"),
        ("<a>", "missing </a>"),
        ("<a><b></a>", "expected </b>"),
        ("<a x={1} x={2}/>", "duplicate attribute"),
        ("<a x={{a: 1, a: 2}}/>", "duplicate object field"),
        ("<a>{#if ok}</a>", "missing {/if}"),
        ("<a>{#each xs as x (x)}</a>", "missing {/each}"),
        ("<a>{#if ok}{:else}{:else}{/if}</a>", "duplicate {:else}"),
    ] {
        let err = error(&view(source));
        assert!(err.to_string().contains(reason), "{source}: {err}");
    }
    for source in [
        "<a>{#each xs as x}{/each}</a>",
        "<a>{#each xs as x (a, b)}{/each}</a>",
        "<a>{#each xs as x (x)}{/if}</a>",
        "<a>{#if ok}<b>{/if}</b></a>",
        "<a>{#if ok}{/if extra}</a>",
        "<a>{:else}</a>",
        "<a x={a b}/>",
        "<a>{foo bar}</a>",
    ] {
        error(&view(source));
    }
}

#[test]
fn errors_point_into_the_original_multiline_source() {
    let err =
        error("struct A;\nfn App() -> View {\nreturn (\n<root>\n  <text>你好</wrong>\n</root>); }");
    let start = err.span().start();
    assert_eq!((start.line, start.column), (5, 12));
    assert_eq!(err.span().source_text().unwrap(), "wrong");
    let err = error(&view("<a>\n  <b x={{ 名称: 1,\n    foo: 2 + , }} />\n</a>"));
    let start = err.span().start();
    assert_eq!((start.line, start.column), (3, 13));
    let err = error(&view("<a>\n  {#each xs + as x (x)}{/each}\n</a>"));
    assert_eq!(err.span().start().line, 2);
    assert_eq!(err.span().source_text().unwrap(), "as");
}
