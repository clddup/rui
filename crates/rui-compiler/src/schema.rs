//! Vocabulary is data. Registered tags and ordinary imported components both
//! resolve to a module exporting `Props` and `render`.
use crate::ir::Utility;
use std::collections::BTreeMap;
use syn::Path;

#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Value,
    Borrowed,
    Text,
    Event,
}

#[derive(Clone, Copy)]
pub(crate) struct Property {
    pub kind: Kind,
    pub optional: bool,
}

/// Optional fields are `Option<T>`. Required fields never need `Default`.
#[derive(Clone, Default)]
pub struct ElementSpec {
    target: String,
    fields: Vec<(String, Property)>,
    pub(crate) styled: bool,
    pub(crate) children: bool,
}

impl ElementSpec {
    pub fn new(module: &str) -> Self {
        Self {
            target: module.into(),
            ..Self::default()
        }
    }
    pub fn styled(mut self) -> Self {
        self.styled = true;
        self
    }
    pub fn children(mut self) -> Self {
        self.children = true;
        self
    }
    pub fn required(self, name: &str) -> Self {
        self.prop(name, Kind::Value, false)
    }
    /// Required property constructed from a reference to the expression,
    /// so a handle or string in component state is not moved out of it.
    pub fn borrowed(self, name: &str) -> Self {
        self.prop(name, Kind::Borrowed, false)
    }
    pub fn optional(self, name: &str) -> Self {
        self.prop(name, Kind::Value, true)
    }
    pub fn event(self, name: &str, required: bool) -> Self {
        self.prop(name, Kind::Event, !required)
    }
    pub fn text(self, name: &str, required: bool) -> Self {
        self.prop(name, Kind::Text, !required)
    }
    fn prop(mut self, name: &str, kind: Kind, optional: bool) -> Self {
        self.fields
            .push((name.to_owned(), Property { kind, optional }));
        self
    }
}

pub(crate) struct Schema {
    pub target: Path,
    pub fields: BTreeMap<String, Property>,
    pub styled: bool,
    pub children: bool,
}

pub struct Compiler {
    pub(crate) bindings: bool,
    pub(crate) builtins: bool,
    pub(crate) tags: BTreeMap<String, Schema>,
    pub(crate) utilities: BTreeMap<String, Utility>,
}

impl Default for Compiler {
    fn default() -> Self {
        let mut compiler = Self::empty();
        let specs = rui_contract::builtins!(crate::control_specs, "::rui::elements");
        compiler
            .register_all(specs)
            .expect("invalid built-in schema");
        compiler.builtins = true;
        compiler
    }
}

impl Compiler {
    /// Use native text bindings for fully supported, fixed-layout components
    /// and reuse eligible String values during ordinary renders.
    /// Enabled by default with the built-in vocabulary. Disable to generate
    /// the ordinary render path, for example as a diagnostic control.
    pub fn automatic_bindings(&mut self, enabled: bool) {
        self.bindings = enabled;
    }

    pub fn empty() -> Self {
        Self {
            bindings: true,
            builtins: false,
            tags: BTreeMap::new(),
            utilities: BTreeMap::new(),
        }
    }

    /// Install a vocabulary atomically. A bad entry must not leave earlier tags registered.
    pub fn register_all<'a>(
        &mut self,
        specs: impl IntoIterator<Item = (&'a str, ElementSpec)>,
    ) -> Result<(), String> {
        let mut pending = Self::empty();
        for (name, spec) in specs {
            if self.tags.contains_key(name) {
                return Err(format!("duplicate element `{name}`"));
            }
            pending.register(name, spec)?;
        }
        self.tags.append(&mut pending.tags);
        Ok(())
    }

    pub fn register(&mut self, tag: &str, spec: ElementSpec) -> Result<(), String> {
        if !valid_ident(tag)
            || !tag.starts_with(char::is_lowercase)
            || matches!(tag, "slot" | "fill" | "script")
        {
            return Err(format!("invalid or reserved element name `{tag}`"));
        }
        if self.tags.contains_key(tag) {
            return Err(format!("duplicate element `{tag}`"));
        }
        let target: Path = syn::parse_str(&spec.target)
            .map_err(|_| format!("invalid module path `{}`", spec.target))?;
        if target.segments.iter().any(|s| !s.arguments.is_empty()) {
            return Err("expected a module path without generics".into());
        }
        let mut fields = BTreeMap::new();
        for (name, prop) in spec.fields {
            if !valid_ident(&name)
                || name != field_name(&name)
                || (spec.styled && matches!(name.as_str(), "class" | "style"))
                || (spec.children && name == "children")
            {
                return Err(format!("invalid or reserved field `{name}` on `{tag}`"));
            }
            if fields.insert(name.clone(), prop).is_some() {
                return Err(format!("duplicate field `{name}` on `{tag}`"));
            }
        }
        self.tags.insert(
            tag.into(),
            Schema {
                target,
                fields,
                styled: spec.styled,
                children: spec.children,
            },
        );
        Ok(())
    }

    /// Declare a reusable utility as a sequence of base utilities. The same
    /// declaration data is embedded in dynamic plans, not a build-time global.
    pub fn class(&mut self, name: &str, utilities: &str) -> Result<(), String> {
        let rules = utilities
            .split_whitespace()
            .map(rui_style::parse)
            .collect::<Result<Vec<_>, _>>()?;
        if rules.is_empty() {
            return Err(format!("empty class `{name}`"));
        }
        self.add_utility(name, Utility::Alias(rules))
    }

    /// Register a custom fn(Div) -> Div implemented by the consuming crate.
    /// The path must resolve identically in every generated component module.
    pub fn utility(&mut self, name: &str, function: &str) -> Result<(), String> {
        self.add_transform(name, function, false)
    }

    /// Register a pure fn() -> rui::Appearance. No GPUI types in the author API.
    pub fn appearance(&mut self, name: &str, function: &str) -> Result<(), String> {
        self.add_transform(name, function, true)
    }

    fn add_transform(
        &mut self,
        name: &str,
        function: &str,
        appearance: bool,
    ) -> Result<(), String> {
        let path: Path =
            syn::parse_str(function).map_err(|_| format!("invalid utility path `{function}`"))?;
        if !(path.leading_colon.is_some()
            || path.segments.first().is_some_and(|s| s.ident == "crate"))
            || path.segments.len() < 2
            || path.segments.iter().any(|s| !s.arguments.is_empty())
        {
            return Err(format!(
                "expected crate:: or absolute utility path, got `{function}`"
            ));
        }
        let transform = if appearance {
            quote::quote!(|node| ::rui::Appearance::apply(#path(), node))
        } else {
            quote::quote!(#path)
        };
        self.add_utility(name, Utility::Native(transform))
    }

    fn add_utility(&mut self, name: &str, utility: Utility) -> Result<(), String> {
        if rui_style::parse(name).is_ok() {
            return Err(format!(
                "`{name}` is a built-in class; rename the custom class or remove its registration"
            ));
        }
        if name.is_empty()
            || name.contains(char::is_whitespace)
            || self.utilities.contains_key(name)
        {
            return Err(format!("invalid or duplicate class `{name}`"));
        }
        self.utilities.insert(name.into(), utility);
        Ok(())
    }
}

pub(crate) fn valid_ident(value: &str) -> bool {
    rui_syntax::valid_module_name(value)
}

/// Reserve only onUpperCamelCase for syntactic callback sugar. Keep plain
/// identifiers such as `once` intact; snake_case is the Rust field spelling.
pub fn field_name(name: &str) -> String {
    if !name
        .strip_prefix("on")
        .is_some_and(|rest| rest.starts_with(char::is_uppercase))
    {
        return name.into();
    }
    let mut result = String::new();
    for c in name.chars() {
        if c.is_uppercase() {
            result.push('_');
        }
        result.extend(c.to_lowercase());
    }
    result
}
