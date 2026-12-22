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

#[test]
fn bare_unicode_symbols_have_a_located_fix_without_rewriting_rust() {
    for symbol in ["，", "🙂"] {
        let err = error(&format!("<text>\n你好{symbol}世界</text>"));
        assert_eq!(
            err.span().start(),
            proc_macro2::LineColumn { line: 2, column: 2 }
        );
        assert!(err.to_string().contains("use a string literal"));
    }
    parse(r#"<script>const TEXT: &str = "🙂";</script><text>"你好，世界！"{TEXT}</text>"#);
}

#[test]
fn script_contains_complete_rust_items() {
    let component = parse(
        r#"<script>
        use crate::data::{self, Row};
        const MARKER: &str = "</script>";
        fn ready<T>(xs: &[T]) -> bool { xs.len() < 2 }
        example!(</script>);
    </script>
    <panel/>"#,
    );
    assert!(matches!(
        component.script.as_slice(),
        [Item::Use(_), Item::Const(_), Item::Fn(_), Item::Macro(_)]
    ));
    assert_eq!(component.root.tag.span().start().line, 7);
    assert_eq!(
        error("<script>\nlet x = 3;\n</script><view/>")
            .span()
            .start()
            .line,
        2
    );
}

#[test]
fn values_depend_only_on_syntax() {
    let attrs = r#"title="你好" style={{ width: 1 }} config={{ width: 1, }} onClick={{}}"#;
    for tag in ["custom", "Custom"] {
        let component = parse(&format!("<{tag} {attrs}/>"));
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
    let root = parse(
        r#"<widget style={{ let x = 1; x }} other={{ module::f() }}
            handler={|x| x < 1} values={{ first: f(1, 2), second: [1, 2] }}>
        {if a < b { b } else { a }}{#[cfg(debug_assertions)] debug!()}
    </widget>"#,
    )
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
    let root = parse("<a>你好,  Rust!\n第二行{n}\" + \"</a>").root;
    let [Node::Text(text), Node::Expression(n), Node::Text(quoted)] = &root.children[..] else {
        panic!()
    };
    assert_eq!(text.value(), "你好,  Rust!\n第二行");
    assert_eq!(text.span().start().column, 3);
    assert_eq!(n.span().start().line, 2);
    assert_eq!(n.span().start().column, 4);
    assert_eq!(quoted.value(), " + ");
}

#[test]
fn context_blocks_are_typed_expressions_with_balanced_terminators() {
    let root = parse("<div>{#provide state.theme()}{#if ok}<A/>{/if}{/provide}<B/></div>").root;
    assert!(
        matches!(&root.children[..], [Node::Provide { body, .. }, Node::Element(_)] if matches!(body[..], [Node::If { .. }]))
    );
    for invalid in [
        "<a>{#provide x}</a>",
        "<a>{#provide x}{/if}</a>",
        "<a>{#provide x}{:else}{/provide}</a>",
    ] {
        assert!(error(invalid).to_string().contains("provide"));
    }
}

#[test]
fn nested_blocks_keep_siblings_and_rust_casts() {
    let root = parse(
        "<root>
        {#if show}
            {#each 0..limit as usize as state (key(state, 2))}
                <row>{#if state > 0}{::data::get(state)}{:else}empty{/if}</row>
            {/each}
        {:else}<slot/><slot/>{/if}
        <after/>
    </root>",
    )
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
        ("<script>struct A;", "missing </script>"),
        ("<a/><b/>", "single root"),
        ("<a>", "missing </a>"),
        ("<a><b></a>", "expected </b>"),
        ("<a x={1} x={2}/>", "duplicate attribute"),
        ("<a x={{a: 1, a: 2}}/>", "duplicate object field"),
        ("<a>{#if ok}</a>", "missing {/if}"),
        ("<a>{#each xs as x (x)}</a>", "missing {/each}"),
        ("<a>{#if ok}{:else}{:else}{/if}</a>", "duplicate {:else}"),
    ] {
        let err = error(source);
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
        error(source);
    }
}

#[test]
fn errors_point_into_the_original_multiline_source() {
    let err = error("<script>\nstruct A;\n</script>\n<root>\n  <text>你好</wrong>\n</root>");
    let start = err.span().start();
    assert_eq!((start.line, start.column), (5, 12));
    assert_eq!(err.span().source_text().unwrap(), "wrong");
    let err = error("<a>\n  <b x={{ 名称: 1,\n    foo: 2 + , }} />\n</a>");
    let start = err.span().start();
    assert_eq!((start.line, start.column), (3, 13));
    let err = error("<a>\n  {#each xs + as x (x)}{/each}\n</a>");
    assert_eq!(err.span().start().line, 2);
    assert_eq!(err.span().source_text().unwrap(), "as");
}
