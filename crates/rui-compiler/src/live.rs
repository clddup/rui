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

fn classes(enabled: bool) -> impl Fn(&Ident, &str) -> bool {
    move |tag, value| {
        enabled
            && BUILTINS.iter().any(|&name| tag == name)
            && value
                .split_whitespace()
                .all(|token| rui_style::parse(token).is_ok())
    }
}

/// Apply exactly the build-time slot policy without resolving project code.
pub fn template(source: &str, builtins: bool) -> syn::Result<syntax::live::Template> {
    syntax::live::template(source, classes(builtins), |_, _| None).map(|(_, template)| template)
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
    fn live_slots_follow_template_order_without_weakening_validation() {
        let mut compiler = Compiler::default();
        compiler.class("alias", "p-1").unwrap();
        compiler
            .register("custom", ElementSpec::new("crate::custom").styled())
            .unwrap();
        let source = r#"<div class="flex p-1"><Card class="flex" label="old"/>
            {#provide theme}{#if yes}<text>bare  text</text>{:else}"quoted"{/if}{/provide}
            {#each rows as row (row.id)}<div class="alias">{row.name}</div>{/each}
            <custom class="flex"/><div class={props.style}/></div>"#;
        let slots = template(source, true).unwrap();
        assert_eq!(slots.values, ["flex p-1", "bare  text", "quoted"]);
        for edit in [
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
                .analyze_live("<div class=\"invalid-class\"/>", "src/App.rui")
                .is_err()
        );
        assert!(
            compiler
                .analyze_live("<input>text</input>", "src/App.rui")
                .is_err()
        );
        let normal = compiler.compile(source).unwrap();
        assert!(!quote!(#normal).to_string().contains("__private :: live"));
    }
}
