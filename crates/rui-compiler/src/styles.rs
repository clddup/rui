//! Bind utility expressions in source order. Inline declarations are a
//! separate, final layer regardless of the order of template attributes.
use crate::{
    Compiler,
    ir::{StyleOp, Utility},
};
use syn::{Error, Expr, Ident, Lit, Result};

/// Lowering consumes arrays and string literals instead of emitting them as
/// Rust. Never silently discard attributes or evaluate target cfg on the host.
pub(super) fn check_attributes(name: &Ident, value: &rui_syntax::Value) -> Result<()> {
    fn check(expr: &Expr, class: bool) -> Result<()> {
        use proc_macro2::TokenTree;
        use quote::ToTokens;
        let message = "outer attributes are not supported on style expressions";
        let attrs = match expr {
            Expr::Array(array) => &array.attrs,
            Expr::Lit(lit) => &lit.attrs,
            // Syn has no common Expr::attrs. Look only at the leading
            // attribute, never inside a Rust block, call or macro.
            _ => {
                let mut tokens = expr.to_token_stream().into_iter();
                if let Some(TokenTree::Punct(hash)) = tokens.next()
                    && hash.as_char() == '#'
                    && let Some(group) = tokens.next()
                {
                    return Err(Error::new(
                        hash.span().join(group.span()).unwrap_or(hash.span()),
                        message,
                    ));
                }
                return Ok(());
            }
        };
        if let Some(attr) = attrs.first() {
            return Err(Error::new_spanned(attr, message));
        }
        if class && let Expr::Array(array) = expr {
            for part in &array.elems {
                check(part, true)?;
            }
        }
        Ok(())
    }
    match value {
        rui_syntax::Value::Expr(expr) => check(expr, name == "class"),
        rui_syntax::Value::Object(fields) => {
            fields.iter().try_for_each(|(_, expr)| check(expr, false))
        }
    }
}

#[derive(Default)]
pub struct Plan {
    classes: Vec<StyleOp>,
    inline: Vec<StyleOp>,
    state: Option<proc_macro2::Span>,
    native: bool,
}

impl Plan {
    pub fn class(&mut self, compiler: &Compiler, tag: &Ident, expr: Expr) -> Result<()> {
        match expr {
            Expr::Array(array) => {
                for part in array.elems {
                    self.class(compiler, tag, part)?;
                }
            }
            Expr::Lit(syn::ExprLit {
                lit: Lit::Str(text),
                ..
            }) => {
                let mut rules = Vec::new();
                for token in text.value().split_whitespace() {
                    let start = rules.len();
                    match compiler.utilities.get(token) {
                        Some(Utility::Alias(alias)) => rules.extend_from_slice(alias),
                        Some(Utility::Native(path)) => {
                            self.native = true;
                            if !rules.is_empty() {
                                self.classes
                                    .push(StyleOp::Static(std::mem::take(&mut rules), text.span()));
                            }
                            self.classes.push(StyleOp::Native(path.clone()));
                            continue;
                        }
                        None => rules.push(
                            rui_style::parse(token).map_err(|msg| Error::new(text.span(), msg))?,
                        ),
                    }
                    for rule in &rules[start..] {
                        if rule.is_button_state() {
                            rule.check_target(compiler.builtins && tag == "button")
                                .map_err(|e| Error::new(text.span(), e))?;
                            self.state = Some(text.span());
                        }
                    }
                }
                if !rules.is_empty() {
                    self.classes.push(StyleOp::Static(rules, text.span()));
                }
            }
            dynamic => self.classes.push(StyleOp::Dynamic(dynamic)),
        }
        Ok(())
    }

    pub fn inline(&mut self, fields: Vec<(Ident, Expr)>) -> Result<()> {
        for (key, value) in fields {
            let name = key.to_string();
            let op = match rui_style::InlineColor::parse(&name) {
                Some(color) => StyleOp::Color(color, key.span(), value),
                None => {
                    let length = rui_style::InlineProperty::parse(&name)
                        .map_err(|msg| Error::new(key.span(), msg))?;
                    StyleOp::Inline(length, key.span(), value)
                }
            };
            self.inline.push(op);
        }
        Ok(())
    }

    pub fn finish(mut self) -> Result<Vec<StyleOp>> {
        if self.native
            && let Some(span) = self.state
        {
            return Err(Error::new(
                span,
                "native styles own their interactions; cannot combine them with button state classes",
            ));
        }
        self.classes.extend(self.inline);
        Ok(self.classes)
    }
}
