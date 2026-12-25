use super::{Compiler, rust};
use quote::ToTokens;

const PROJECT: &str = "struct State; #[rui::project] fn screen(_: &State) -> usize { 1 }";
const APP: &str = "fn App() -> View { return (<div/>); }";

fn rejects(source: &str, reason: &str) {
    let err = Compiler::default().analyze(source).err().expect(source);
    assert!(err.to_string().contains(reason), "{source}: {err}");
}

#[test]
fn projection_has_a_read_only_view_but_original_event_owner() {
    let c = Compiler::default();
    let input = r#"pub struct Props { id: u32 }
        struct State(u32);
        #[rui::init] fn seed(p:&Props) -> State { State(p.id) }
        fn App() -> View { let text = view.to_string(); return (
           <div><button onClick={State::activate(*view)}>{text}</button></div>
        ); }
        #[inline] #[rui::project] fn screen(s:&State) -> u32 { s.0 }"#;
    let ir = c.analyze(input).unwrap();
    let project = ir.project.as_ref().unwrap();
    assert_eq!(project, "screen");
    assert_eq!(project.span().start().line, 7);
    for code in [
        c.generate(&ir).unwrap(),
        c.generate_shared(&ir, 1).unwrap(),
        c.generate(&c.analyze_live(input, "App.rui").unwrap())
            .unwrap(),
    ] {
        let code = code.into_token_stream().to_string();
        assert!(
            code.contains(
                "with_projection :: < _ , State , _ > (props , self :: seed , self :: screen"
            ),
            "{code}"
        );
        assert!(code.contains("| view , props , __scope , __owner | { let text"));
        assert!(code.contains("bind (& __owner , State :: activate ,"));
        assert!(code.contains("inline"));
        for absent in [
            "| state",
            "with_bindings",
            "with_state",
            "rui :: project",
            "rui :: init",
        ] {
            assert!(!code.contains(absent), "{absent}: {code}");
        }
    }
}

#[test]
fn marker_must_be_unique_top_level_and_have_a_state() {
    let project = "#[rui::project] fn screen(_: &State) -> usize { 1 }";
    for (prefix, bad, reason) in [
        ("", project, "requires struct State"),
        (
            "struct State;",
            "#[rui::project()] fn screen(){}",
            "expected bare",
        ),
        (
            "struct State;",
            "#[rui::project] struct Other;",
            "top-level function",
        ),
        (
            "struct State; mod m {",
            "#[rui::project] fn screen(){} }",
            "top-level function",
        ),
        (
            "struct State; impl State {",
            "#[rui::project] fn screen(&self) {} }",
            "top-level function",
        ),
        ("struct State; #[rui::init]", project, "different functions"),
        ("struct State; #[rui::project]", project, "duplicate"),
        (PROJECT, project, "duplicate"),
    ] {
        let err = Compiler::default()
            .analyze(&format!("{prefix}\n{bad} {APP}"))
            .err()
            .unwrap();
        assert!(err.to_string().contains(reason), "{bad}: {err}");
        assert_eq!(err.span().start().line, 2);
    }
    rejects(
        &format!("struct State; fn App()->View {{ {project} return (<div/>); }}"),
        "top-level function",
    );
    for sig in [
        "fn screen()",
        "fn screen(_:State)->usize",
        "fn screen(_: &Other)->usize",
        "async fn screen(_: &State)->usize",
        "fn screen<T>(_: &State)->T",
        "unsafe fn screen(_: &State)->usize",
        "fn screen(_: &mut State)->usize",
        "fn screen(_: &'static State)->usize",
        "fn screen(_: &State)->&str",
        "fn screen(_: &State,_:&Props)->usize",
    ] {
        rejects(
            &format!("struct State; #[rui::project] {sig} {{ todo!() }} {APP}"),
            "fn(&State) -> Output",
        );
    }
    let static_str = format!(
        "struct State; #[rui::project] fn screen(_: &State) -> &'static str {{ \"ok\" }} {APP}"
    );
    Compiler::default().compile(&static_str).unwrap();
}

#[test]
fn reject_accidental_state_reads_only_in_projected_templates() {
    for value in [
        "<text>{state.n}</text>",
        "<div style={{width:r#state.n}}/>",
        "<Card onSave={State::save(state.id)}/>",
        "<div>{#if state.ok}<div/>{/if}</div>",
        "<div>{#each view as item (state.key)}{item}{/each}</div>",
        "<div>{#key state.key}<Row/>{/key}</div>",
        "<div>{#provide state.x}<div/>{/provide}</div>",
        "<div>{#presence motion = true, state.fade}<div/>{/presence}</div>",
    ] {
        let src = format!("{PROJECT}\nfn App()->View {{ return ({value}); }}");
        rejects(&src, "exposes `view`");
        Compiler::default()
            .compile(&src.replace(PROJECT, "struct State;"))
            .unwrap();
    }
    rejects(
        &format!("{PROJECT} fn App()->View {{ let s = state; return (<div/>); }}"),
        "exposes `view`",
    );
    let local = format!(
        "{PROJECT} fn App()->View {{ let calc = |state:usize| state; return (<text>{{calc(*view)}}</text>); }}"
    );
    Compiler::default().compile(&local).unwrap();
}

#[test]
fn reserve_view_only_when_projection_is_present() {
    for (body, reason) in [
        (
            "let (_,r#view) = (1,2); return (<div/>);",
            "reserved render binding",
        ),
        (
            "return (<div>{#each rows as view (view)}{view}{/each}</div>);",
            "reserved loop binding",
        ),
        (
            "return (<div>{#presence view = true}<div/>{/presence}</div>);",
            "reserved presence binding",
        ),
    ] {
        let src = format!("fn App() -> View {{ {body} }}");
        rejects(&format!("{PROJECT} {src}"), reason);
        Compiler::default().compile(&src).unwrap();
    }
}

#[test]
fn retained_boundary_wraps_scope_once_including_dynamic_class_lookup() {
    let src = r#"#[derive(Clone,PartialEq)]
        #[rui::retained(height = 160)] pub struct Props { pub style:String }
        struct State;
        #[rui::init] fn seed(_: &Props) -> State { State }
        #[rui::project] fn screen(_: &State) -> u32 { 1 }
        fn App()->View { return (<div class={props.style}><Card>{view}</Card></div>); }"#;
    let mut c = Compiler::default();
    c.automatic_bindings(false);
    let ir = c.analyze(src).unwrap();
    assert_eq!(
        ir.retained_height,
        Some(crate::ir::RetainedHeight::Pixels(160))
    );
    for code in [
        c.generate_shared(&ir, 2)
            .unwrap()
            .into_token_stream()
            .to_string(),
        rust(&c, src),
    ] {
        assert_eq!(code.matches("retained_component").count(), 1);
        assert!(
            code.contains("retained_component (160f32 , | __scope , props : Props |"),
            "{code}"
        );
        assert!(code.find("retained_component").unwrap() < code.find("__rui_source").unwrap());
        assert!(code.contains("with_projection"));
        assert!(!code.contains("rui :: retained"));
        assert!(code.contains("derive (Clone , PartialEq)"));
    }
}

#[test]
fn retained_height_is_a_direct_unconditional_input_not_an_expression() {
    let c = Compiler::default();
    let src = format!(
        "#[rui::retained(height=props.size)] struct Props {{ size: std::num::NonZeroU16 }} {APP}"
    );
    let ir = c.analyze(&src).unwrap();
    assert!(matches!(&ir.retained_height, Some(crate::ir::RetainedHeight::Prop(id)) if id=="size"));
    for code in [
        c.generate(&ir).unwrap(),
        c.generate_shared(&ir, 1).unwrap(),
        c.generate(&c.analyze_live(&src, "App.rui").unwrap())
            .unwrap(),
    ] {
        let code = code.into_token_stream().to_string();
        assert!(code.contains("retained_component"));
        assert_eq!(code.matches("props . size").count(), 1);
        assert!(code.contains(":: core :: num :: NonZeroU16"));
    }
    for bad in [
        "state.size",
        "props.size()",
        "props.size + 2",
        "props.other",
        "props.size.x",
        "props.0",
        "props.size,height=5",
    ] {
        let src = src.replace("props.size", bad);
        assert!(c.analyze(&src).is_err(), "{src}");
        assert!(c.analyze_live(&src, "App.rui").is_err(), "{src}");
    }
    for attr in ["#[cfg(unix)]", "#[cfg_attr(unix,doc=\"x\")]"] {
        rejects(
            &src.replace("size: std", &format!("{attr} size: std")),
            "unconditional",
        );
    }
    rejects(
        &src.replace("<div/>", "<div><slot/></div>"),
        "one-shot slot",
    );
}

#[test]
fn retained_requires_an_explicit_layout_and_reusable_inputs() {
    for bad in [
        "",
        "()",
        "(height=0)",
        "(height=160px)",
        "(width=100)",
        "(height=1,height=2)",
        "(height=1.5)",
        "(height=-1)",
        "(height=16777217)",
        "(height=props.size)",
    ] {
        let src = format!("#[rui::retained{bad}] pub struct Props; {APP}");
        assert!(Compiler::default().compile(&src).is_err(), "{src}");
    }
    let marker = "#[rui::retained(height=160)]";
    rejects(
        &format!("{marker}{marker} struct Props; {APP}"),
        "duplicate",
    );
    for item in [
        "struct State;",
        "fn screen() {}",
        "struct Props { #[rui::retained] n:u8 }",
    ] {
        let attr = if item.starts_with("struct Props") {
            ""
        } else {
            marker
        };
        rejects(&format!("{attr}{item} {APP}"), "top-level Props");
    }
    rejects(
        &format!("{marker} struct Props; fn App()->View {{ return (<div><slot/></div>); }}"),
        "one-shot slot",
    );
    let src = format!("{marker} struct Props; {APP}");
    let code = rust(&Compiler::default(), &src);
    assert!(code.contains("retained_component") && !code.contains("with_state"));
}

#[test]
fn complete_documents_share_hook_binding_and_slot_errors_without_a_registry() {
    let init = "#[rui::init] fn seed(_: &Props) -> State { State }";
    for (prefix, body, reason) in [
        (format!("#[cfg(unix)] {init}"), "<div/>", "share an item"),
        (
            format!(
                "{init}\n#[cfg_attr(windows,inline)] #[rui::project] fn screen(_: &State)->u8 {{0}}"
            ),
            "<div/>",
            "share an item",
        ),
        (
            "#[cfg_attr(unix,inline,cfg_attr(windows,rui::init))] fn seed() {}".into(),
            "<div/>",
            "inside cfg_attr",
        ),
        (
            "#[cfg_attr(unix,rui::retained(height=20))] struct Props;".into(),
            "<div/>",
            "inside cfg_attr",
        ),
        (
            "#[rui::retained(height=20)] #[cfg(unix)] struct Props;".into(),
            "<div/>",
            "share an item",
        ),
        (
            "#[rui::init] async fn seed(_: &Props) -> State {State}".into(),
            "<div/>",
            "fn(&Props)",
        ),
        (
            "#[rui::init] fn seed(_: &mut Props) -> State {State}".into(),
            "<div/>",
            "fn(&Props)",
        ),
        (
            "#[rui::project] fn screen(_: &State)->u8 {0}".into(),
            "<div>{#provide_eq state.x}<div/>{/provide_eq}</div>",
            "exposes `view`",
        ),
        (
            "".into(),
            "<div>{#each rows as item (item)}<slot/>{/each}</div>",
            "outside loops",
        ),
        (
            "".into(),
            "<div>{#each rows as props (props)}ok{/each}</div>",
            "reserved loop",
        ),
        (
            "#[rui::retained(height=10)] struct Props;".into(),
            "<div><slot/></div>",
            "one-shot slot",
        ),
    ] {
        let src = format!("struct State;\n{prefix}\nfn App()->View {{return ({body});}}");
        let ast = rui_syntax::parse(&src).unwrap();
        let build = Compiler::default().analyze(&src).err().unwrap();
        assert!(build.to_string().contains(reason), "{src}: {build}");
        for err in [
            crate::validate_component(&ast).unwrap_err(),
            crate::live::template(&src, true).err().unwrap(),
            Compiler::default()
                .analyze_live(&src, "App.rui")
                .err()
                .unwrap(),
        ] {
            assert_eq!(err.to_string(), build.to_string());
            assert_eq!(err.span().start(), build.span().start());
        }
    }
    let custom = "#[cfg_attr(unix,inline)] fn helper(){} fn App()->View {return (<thirdparty class=\"custom-widget\"/>);}";
    crate::validate_component(&rui_syntax::parse(custom).unwrap()).unwrap();
    crate::live::template(custom, true).unwrap();
}

#[test]
fn comparable_provider_preserves_source_layout_and_implicit_props_clone() {
    let src =
        "fn App()->View {return (<div>{#provide_eq theme}<text>ok</text>{/provide_eq}</div>);}";
    let code = rust(&Compiler::default(), src);
    assert!(code.contains(":: rui :: provide_eq") && code.contains("derive (Default , Clone)"));
    let layout = crate::live::template(src, true).unwrap().layout;
    assert_ne!(
        layout,
        crate::live::template(&src.replace("provide_eq", "provide"), true)
            .unwrap()
            .layout
    );
    assert_eq!(
        layout,
        crate::live::template(&src.replace("ok", "updated"), true)
            .unwrap()
            .layout
    );
    for end in ["{/provide}", "", "{:else}"] {
        assert!(rui_syntax::parse(&src.replace("{/provide_eq}", end)).is_err());
    }
}

#[test]
fn retained_button_routes_only_proven_click_forwarders_including_live() {
    let src = r#"#[derive(Clone)]
#[rui::retained(height=40)]
pub struct Props { pub disabled:bool, pub on_click:Option<rui::Callback> }
fn App()->View {
    return (<button class="w-full h-[40px]" disabled={props.disabled} onClick={props.on_click}>Run</button>);
}"#;
    let compiler = Compiler::default();
    for source in [
        src.to_owned(),
        src.replace("Option<rui::Callback>", "rui::Callback"),
    ] {
        for ir in [
            compiler.analyze(&source).unwrap(),
            compiler.analyze_live(&source, "src/App.rui").unwrap(),
        ] {
            let (file, decision) = compiler.generate_shared_explained(&ir, 1).unwrap();
            let code = file.into_token_stream().to_string();
            assert!(
                decision.routed_click && code.contains("retained_button"),
                "{code}"
            );
            assert!(
                code.contains("a . disabled == b . disabled") && !code.contains("a . on_click")
            );
            assert!(code.contains("let _owned = p . on_click"));
        }
    }
    let extra = src
        .replace("pub disabled:bool,", "pub disabled:bool, pub name:String,")
        .replace(
            "disabled={props.disabled}",
            "disabled={props.disabled} label={props.name}",
        );
    assert!(rust(&compiler, &extra).contains("a . name == b . name"));
    for bad in [
        src.replace("Run", "<Other/>"),
        src.replace("Run", "{props.disabled}"),
        src.replace("Run", "{capture(&props)}"),
        src.replace("props.disabled", "save(&props)"),
        src.replace("props.disabled", "hidden!(props)"),
        src.replace("props.on_click", "props.another"),
        src.replace("return (", "let cb=props.on_click.clone();return ("),
        src.replace("Option<rui::Callback>", "Option<crate::Callback>"),
        src.replace("derive(Clone)", "derive(Clone,Custom)"),
        src.replace("pub disabled:bool", "pub disabled:Flag"),
        src.replace("pub disabled:bool", "#[cfg(test)] pub disabled:bool"),
        format!("struct State;{src}"),
        format!("impl Drop for Props{{fn drop(&mut self){{}}}}{src}"),
    ] {
        let code = rust(&compiler, &bad);
        assert!(
            code.contains("retained_component") && !code.contains("retained_button"),
            "{bad}"
        );
    }
}

#[test]
fn raw_and_boolean_cfg_and_slot_conflicts_are_rejected_everywhere() {
    let hook = "#[rui::project] fn select(_: &State)->u32 {0}";
    let mut cases = vec![
        (
            format!("struct State; #[r#cfg(any())] {hook} {APP}"),
            "share an item",
        ),
        (
            format!(
                "struct State; #[cfg(any())] #[r#rui::r#init] fn seed(_: &Props)->State {{State}} {APP}"
            ),
            "share an item",
        ),
        (
            format!("#[rui::default] struct State; {APP}"),
            "top-level Props",
        ),
    ];
    for attr in [
        "r#cfg_attr(unix,rui::project)",
        "cfg_attr(true,rui::project)",
        "cfg_attr(all(),cfg_attr(false,rui::project))",
        "cfg_attr(false,doc=\"test\",r#cfg_attr(true,::r#rui::r#retained(height=4)))",
    ] {
        cases.push((
            format!("struct State; #[{attr}] fn select(_: &State)->u32 {{0}} {APP}"),
            "inside cfg_attr",
        ));
    }
    for (body, why) in [
        (
            "<Card foo=\"a\"><fill name=\"foo\">b</fill></Card>",
            "duplicate binding",
        ),
        (
            "<Card onClick={props.cb}><fill name=\"on_click\"/></Card>",
            "duplicate binding",
        ),
        ("<div><fill name=\"foo\">b</fill></div>", "direct child"),
        (
            "<Card><fill name=\"a\"><fill name=\"b\"/></fill></Card>",
            "direct child",
        ),
        ("<slot/>", "unknown element"),
        ("<fill name=\"foo\"/>", "unknown element"),
        ("<Card children=\"x\">child</Card>", "children supplied"),
    ] {
        cases.push((format!("fn App()->View {{return ({body});}}"), why));
    }
    let compiler = Compiler::default();
    for (source, why) in cases {
        let parsed = rui_syntax::parse(&source).unwrap();
        let build = compiler.analyze(&source).err().expect(&source);
        assert!(build.to_string().contains(why), "{source}: {build}");
        for error in [
            crate::validate_component(&parsed).unwrap_err(),
            crate::live::template(&source, true).err().expect(&source),
            compiler
                .analyze_live(&source, "App.rui")
                .err()
                .expect(&source),
        ] {
            assert_eq!(error.to_string(), build.to_string());
            assert_eq!(error.span().start(), build.span().start());
        }
    }
}
