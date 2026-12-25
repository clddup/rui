//! Opt-in live compilation. A custom utility or custom tag stays static even
//! if its name happens to look like a built-in control or class.
use crate::{Compiler, bind, ir, syntax};
use syn::{Ident, parse_quote_spanned};

macro_rules! controls {
    ($($module:ident [$($tag:ident),*] $fields:tt)*) => {
        &[$($(stringify!($tag),)*)*]
    };
}
const BUILTINS: &[&str] = rui_contract::builtins!(controls);

pub(super) fn builtin_style(tag: &Ident) -> bool {
    BUILTINS.iter().any(|&name| tag == name)
}

fn classes(enabled: bool) -> impl Fn(&Ident, &str) -> bool {
    move |tag, value| {
        enabled
            && builtin_style(tag)
            && value.split_whitespace().all(|token| {
                rui_style::parse(token)
                    .and_then(|r| r.check_target(tag == "button"))
                    .is_ok()
            })
    }
}

/// Suggestions are examples, not an alternative parser for arbitrary values.
pub fn class_candidates(tag: &str) -> Vec<String> {
    if !BUILTINS.contains(&tag) {
        return Vec::new();
    }
    let mut samples = [
        "grid-cols-2",
        "grid-cols-3",
        "grid-rows-2",
        "col-span-2",
        "row-span-2",
        "col-start-1",
        "col-end-3",
        "row-start-1",
        "row-end-3",
        "inset-0",
        "top-0",
        "right-0",
        "bottom-0",
        "left-0",
        "-top-2",
        "-right-2",
        "-bottom-2",
        "-left-2",
        "line-clamp-2",
        "opacity-0",
        "opacity-50",
        "opacity-100",
        "transition",
        "transition-none",
        "transition-opacity",
        "transition-transform",
        "transition-all",
        "transition-colors",
        "duration-200",
        "delay-75",
        "ease",
        "ease-linear",
        "ease-in",
        "ease-out",
        "ease-in-out",
        "ease-[cubic-bezier(0.22,1,0.36,1)]",
        "ease-[steps(4,end)]",
        "spring-smooth",
        "translate-x-[8px]",
        "translate-y-[-8px]",
        "animate-fade-in",
        "animate-slide-up",
        "animate-pulse",
        "animate-bounce",
        "animate-none",
    ]
    .into_iter()
    .chain(rui_style::FIXED_CLASSES.iter().copied())
    .map(String::from)
    .collect::<Vec<_>>();
    for state in ["hover", "active", "focus-visible", "disabled"] {
        for paint in [
            "bg-[#ffffff]",
            "text-[#000000]",
            "border-[#808080]",
            "opacity-50",
        ] {
            samples.push(format!("{state}:{paint}"));
        }
    }
    samples.retain(|token| {
        rui_style::parse(token)
            .and_then(|r| r.check_target(tag == "button"))
            .is_ok()
    });
    samples
}

/// Apply exactly the build-time slot policy without resolving project code.
pub fn template(source: &str, builtins: bool) -> syn::Result<syntax::live::Template> {
    let (template, valid) = inspect_template(source, builtins)?;
    valid?;
    Ok(template)
}

/// Keep the parsed Rust boundaries even when component semantics are invalid.
/// An edit to a hook or local must invalidate a running Live binary; callers
/// must still reject the entire update if the second result is an error.
pub fn inspect_template(
    source: &str,
    builtins: bool,
) -> syn::Result<(syntax::live::Template, syn::Result<()>)> {
    let (mut component, template) = syntax::live::template(source, classes(builtins), |_, _| None)?;
    let valid = crate::validate::check(
        &mut component.items,
        &component.locals,
        &component.root,
        builtins,
        &|tag| builtins && builtin_style(tag),
    )
    .map(|_| ());
    Ok((template, valid))
}

impl Compiler {
    pub fn live_builtin_classes(&self) -> bool {
        self.builtins
    }

    pub fn analyze_live(&self, source: &str, file: &str) -> syn::Result<ir::Component> {
        // Validate the original static expressions before introducing calls.
        self.analyze(source)?;
        let (component, _) = syntax::live::template(
            source,
            classes(self.builtins),
            |index, text| {
                Some(
                    parse_quote_spanned! {text.span()=> ::rui::__private::live(#file, #index, #text) },
                )
            },
        )?;
        bind::resolve(self, component)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ElementSpec;
    use quote::quote;

    #[test]
    fn styled_layout_rules_share_validation_across_static_live_and_aliases() {
        let mut compiler = Compiler::default();
        compiler
            .class("panel", "relative overflow-hidden shadow-md")
            .unwrap();
        assert!(
            compiler
                .class("truncate", "p-1")
                .unwrap_err()
                .contains("built-in class")
        );
        let classes = "grid grid-cols-3 absolute -left-2 line-clamp-2 text-ellipsis";
        let source = format!(
            r#"fn App() -> View {{ return (<div class="{classes}"><div class="panel"/></div>); }}"#
        );
        let slots = template(&source, true).unwrap();
        assert_eq!(slots.values, [classes]);
        let changed = source.replace(classes, "grid grid-rows-2 truncate shadow-none");
        assert_eq!(slots.layout, template(&changed, true).unwrap().layout);
        let file = compiler.compile(&source).unwrap();
        let tokens = quote!(#file).to_string();
        assert_eq!(tokens.matches("from_static").count(), 2);
        for typed in [
            "Styled :: grid_cols",
            "Styled :: left",
            "Styled :: line_clamp",
            "Styled :: shadow_md",
            "Styled :: overflow_hidden",
        ] {
            assert!(tokens.contains(typed));
        }
        for bad in [
            "grid-cols-0",
            "left-[-1em]",
            "line-clamp-0",
            "hover:shadow-md",
        ] {
            let bad = source.replace(classes, bad);
            assert!(compiler.compile(&bad).is_err());
            assert!(compiler.analyze_live(&bad, "App.rui").is_err());
        }
        let candidates = class_candidates("div");
        let unique: std::collections::HashSet<_> = candidates.iter().map(String::as_str).collect();
        assert_eq!(unique.len(), candidates.len());
        for token in rui_style::FIXED_CLASSES {
            assert!(unique.contains(token), "{token}");
        }
    }

    #[test]
    fn keyed_body_allows_live_text_but_key_edits_rebuild() {
        let source = r#"fn App()->View { return (<div>{#key id}<text>"old"</text>{/key}</div>); }"#;
        let original = template(source, true).unwrap();
        assert_eq!(original.values, ["old"]);
        assert_eq!(
            original.layout,
            template(&source.replace("old", "new"), true)
                .unwrap()
                .layout
        );
        assert_ne!(
            original.layout,
            template(&source.replace("key id", "key next"), true)
                .unwrap()
                .layout
        );
    }

    #[test]
    fn motion_and_presence_keep_static_and_live_validation_in_sync() {
        let mut compiler = Compiler::default();
        compiler
            .class("reveal", "animate-fade-in duration-200")
            .unwrap();
        let source = r#"fn App() -> View { return (<div>{#presence fade = true}<div class="transition-opacity ease-[steps(3,end)]" style={{ opacity: fade.progress }}/><div class="reveal"/>{/presence}</div>); }"#;
        let live = template(source, true).unwrap();
        assert_eq!(live.values, ["transition-opacity ease-[steps(3,end)]"]);
        let file = compiler.compile(source).unwrap();
        let tokens = quote!(#file).to_string();
        assert!(
            tokens.contains("should_render")
                && tokens.contains("Steps")
                && tokens.contains("FadeIn")
        );
        assert!(!tokens.contains(". dynamic"));
        assert_eq!(
            live.layout,
            template(
                &source.replace("steps(3,end)", "cubic-bezier(.1,0,1,1)"),
                true
            )
            .unwrap()
            .layout
        );
        for bad in [
            source.replace("steps(3,end)", "steps(0)"),
            source.replace("fade =", "__scope ="),
            source.replace("{/presence}", "{:else}{/presence}"),
            source.replace("{/presence}", ""),
        ] {
            assert!(compiler.compile(&bad).is_err());
            assert!(compiler.analyze_live(&bad, "App.rui").is_err());
        }
        assert!(
            class_candidates("div")
                .iter()
                .any(|s| s.starts_with("ease-[cubic-bezier"))
        );
    }

    #[test]
    fn live_slots_follow_template_order_without_weakening_validation() {
        let mut compiler = Compiler::default();
        compiler.class("alias", "p-1").unwrap();
        compiler
            .register("custom", ElementSpec::new("crate::custom").styled())
            .unwrap();
        let source = r#"fn App() -> View { let yes = true; return (<div class="flex p-1"><Card class="flex" label="old"/>
            {#provide theme}{#if yes}<text>bare  text</text>{:else}"quoted"{/if}{/provide}
            {#each rows as row (row.id)}<div class="alias">{row.name}</div>{/each}
            <custom class="flex"/><div class={props.style}/></div>); }"#;
        let slots = template(source, true).unwrap();
        assert_eq!(slots.values, ["flex p-1", "bare  text", "quoted"]);
        for edit in [
            source.replace("yes = true", "yes = false"),
            source.replace("alias", "flex"),
            source.replace("old", "new"),
            source.replace("flex p-1", "typo"),
            source.replace("row.name", "row.title"),
        ] {
            assert_ne!(slots.layout, template(&edit, true).unwrap().layout);
        }
        assert_eq!(
            slots.layout,
            template(&source.replace("bare  text", "hello"), true)
                .unwrap()
                .layout
        );
        let component = compiler.analyze_live(source, "src/App.rui").unwrap();
        let file = compiler.generate(&component).unwrap();
        let tokens = quote!(#file).to_string();
        assert_eq!(tokens.matches("__private :: live").count(), 3);
        assert!(tokens.contains(r#""src/App.rui" , 1usize , "bare  text""#));
        assert!(
            compiler
                .analyze_live(
                    "fn App() -> View { return (<div class=\"invalid-class\"/>); }",
                    "src/App.rui"
                )
                .is_err()
        );
        assert!(
            compiler
                .analyze_live(
                    "fn App() -> View { return (<input>text</input>); }",
                    "src/App.rui"
                )
                .is_err()
        );
        let normal = compiler.compile(source).unwrap();
        assert!(!quote!(#normal).to_string().contains("__private :: live"));
    }
}
