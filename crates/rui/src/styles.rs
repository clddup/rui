use crate::style;
use gpui::Div;
use rui_style::{Declaration, InlineProperty};

type Transform = fn(Div) -> Div;

pub enum Utility {
    Alias(&'static [Declaration]),
    Native(Transform),
}

/// Sorted by name at compile time, not mutated or registered at startup.
pub type Utilities = &'static [(&'static str, Utility)];

enum Rule {
    Builtin(Declaration),
    Native(Transform),
}

/// Numeric values in `style={{ ... }}` are logical pixels, not scale indices.
pub trait Pixels {
    fn pixels(self) -> f32;
}

macro_rules! numeric_pixels {
    ($($t:ty),*) => { $(impl Pixels for $t {
        fn pixels(self) -> f32 { self as f32 }
    })* };
}
numeric_pixels!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64
);

/// Preserve source order, including interactions between native and built-in rules.
#[derive(Default)]
pub struct Styles(Vec<Rule>);

impl Styles {
    pub fn extend(mut self, rules: &[Declaration]) -> Self {
        self.0.extend(rules.iter().copied().map(Rule::Builtin));
        self
    }

    pub fn native(mut self, transform: Transform) -> Self {
        self.0.push(Rule::Native(transform));
        self
    }

    pub fn dynamic(mut self, classes: &(impl AsRef<str> + ?Sized), utilities: Utilities) -> Self {
        for token in classes.as_ref().split_whitespace() {
            match utilities.binary_search_by_key(&token, |(name, _)| *name) {
                Ok(i) => match utilities[i].1 {
                    Utility::Alias(rules) => self = self.extend(rules),
                    Utility::Native(transform) => self = self.native(transform),
                },
                Err(_) => self.push(rui_style::parse(token)),
            }
        }
        self
    }

    pub fn inline(mut self, property: InlineProperty, value: impl Pixels) -> Self {
        self.push(property.declaration(value.pixels()));
        self
    }

    pub fn inline_color(mut self, property: rui_style::InlineColor, rgb: u32) -> Self {
        self.push(property.declaration(rgb));
        self
    }

    fn push(&mut self, rule: Result<Declaration, String>) {
        match rule {
            Ok(rule) => self.0.push(Rule::Builtin(rule)),
            Err(error) => eprintln!("Rui: {error}"),
        }
    }

    /// Apply the complete plan once to a native control's layout node.
    pub fn apply(self, element: Div) -> Div {
        self.0.into_iter().fold(element, |node, rule| match rule {
            Rule::Builtin(decl) => style::apply(node, decl),
            Rule::Native(transform) => transform(node),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_dynamic_and_mixed_preserve_the_same_order() {
        let classes = "flex p-3.5 px-7 w-[123px] text-[#123456]";
        let rules = classes
            .split_whitespace()
            .map(|s| rui_style::parse(s).unwrap())
            .collect::<Vec<_>>();
        let fixed = Styles::default()
            .extend(&rules)
            .inline(InlineProperty::Width, 57usize);
        let dynamic = Styles::default()
            .dynamic(classes, &[])
            .inline(InlineProperty::Width, 57.0);
        let mixed = Styles::default()
            .extend(&rules[..2])
            .dynamic("px-7 w-[123px]", &[])
            .extend(&rules[4..])
            .inline(InlineProperty::Width, 57f32);
        for plan in [fixed, dynamic, mixed] {
            let declarations: Vec<_> = plan
                .0
                .into_iter()
                .map(|r| match r {
                    Rule::Builtin(d) => d,
                    Rule::Native(_) => panic!("expected built-in rules"),
                })
                .collect();
            assert_eq!(&declarations[..rules.len()], &rules);
            assert_eq!(
                declarations[rules.len()],
                InlineProperty::Width.declaration(57.).unwrap()
            );
        }
    }
}
