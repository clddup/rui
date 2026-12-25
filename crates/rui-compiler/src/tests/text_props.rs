use super::*;

#[test]
fn only_unshadowed_model_paths_and_explicit_borrows_are_candidates() {
    let c = Compiler::default();
    let source = r#"struct State { query: String }
        fn App() -> View { return (<div>
            <Card title={(state.query)} subtitle={&row.name} id={local.id} literal="ok"
                index={state.list[0]} method={state.query.clone()} expr={Default::default()}/>
            {#if let Some(state) = lookup()}
                <Card title={state.query}/>
            {:else}
                <Card title={state.query}/>
            {/if}
        </div>); }"#;
    let ir = c.analyze(source).unwrap();
    let [Node::Call(first), Node::If { yes, no, .. }] =
        field(&ir.root, "children").children().unwrap()
    else {
        panic!()
    };
    for name in ["title", "subtitle"] {
        assert!(matches!(binding(first, name), Binding::TextCandidate(_)));
    }
    for name in ["id", "literal", "index", "method", "expr"] {
        assert!(matches!(binding(first, name), Binding::Value(_)));
    }
    let [Node::Call(a)] = &yes[..] else { panic!() };
    let [Node::Call(b)] = &no[..] else { panic!() };
    assert!(matches!(binding(a, "title"), Binding::Value(_)));
    assert!(matches!(binding(b, "title"), Binding::TextCandidate(_)));
}

#[test]
fn implicit_reads_follow_the_active_model() {
    let c = Compiler::default();
    let src = r#"struct State;
        #[rui::project] fn screen(_: &State) -> Screen { todo!() }
        fn App() -> View { return (<div>
            <Card title={view.draft.label}/>
            {#if let Some(view) = other()}
                <Card title={view.draft.label}/>
            {/if}
        </div>); }"#;
    for (source, expected) in [
        (src.to_owned(), 1),
        (src.replace("Some(view)", "Some(other)"), 2),
        (src.replace("return", "let hidden!() = other(); return"), 0),
    ] {
        let ir = c.analyze(&source).unwrap();
        let (_, report) = c.generate_shared_explained(&ir, 1).unwrap();
        assert_eq!(report.text_candidates, expected);
    }
}

#[test]
fn field_markers_reject_ambiguous_contracts() {
    let c = Compiler::default();
    for field in [
        "#[rui::text] title: Vec<String>",
        "#[rui::text] #[rui::text] title: String",
        "#[rui::text(foo)] title: String",
        "#[rui::optional] on_save: Callback",
        "#[rui::optional] on_save: Option<String>",
        "#[rui::optional] on_save: Option<Option<Callback>>",
        "#[rui::optional] #[rui::default] on_save: Option<Callback>",
        "#[rui::optional] #[builder(setter(into))] on_save: Option<Callback>",
        "#[rui::optional] #[rui::text] on_save: Option<Callback>",
    ] {
        let src = format!(
            "pub struct Props {{pub_field: bool, {field}}} fn App()->View {{return (<div/>);}}"
        );
        assert!(c.compile(&src).is_err(), "{field}");
    }
    for attr in ["text", "optional"] {
        let src = format!(
            "struct State {{#[rui::{attr}] title: String}} fn App()->View {{return (<div/>);}}"
        );
        assert!(c.compile(&src).is_err());
    }
    let src =
        "pub struct Props { #[rui::text] pub title: String } fn App()->View {return (<div/>);}";
    assert!(rust(&c, src).contains("TypedBuilder"));
}

#[test]
fn owned_input_is_exclusive_and_does_not_change_display_conversion() {
    let c = Compiler::default();
    for tag in ["input", "textarea"] {
        let src = |attrs: &str| {
            format!("fn App() -> View {{return (<{tag} {attrs} onInput={{props.on_input}}/>);}}")
        };
        for both in ["value={x} ownedValue={y}", "ownedValue={x} value={y}"] {
            assert!(
                c.compile(&src(both))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("ownedValue")
            );
        }
        let moved = rust(&c, &src("ownedValue={make_text()}"));
        assert_eq!(moved.matches("make_text").count(), 1);
        assert!(!moved.contains("to_string"));
        assert!(rust(&c, &src("value={props.value}")).contains("to_string"));
    }
}
