use syn::{
    Error, Result, Token,
    parse::{Parse, ParseStream},
};

use crate::{Component, template::closing_tag};

mod kw {
    syn::custom_keyword!(script);
}

impl Parse for Component {
    fn parse(input: ParseStream) -> Result<Self> {
        let mut script = Vec::new();
        if input.peek(Token![<]) && input.peek2(kw::script) && input.peek3(Token![>]) {
            input.parse::<Token![<]>()?;
            let start = input.parse::<kw::script>()?;
            input.parse::<Token![>]>()?;
            // Check for the closing tag only between complete Rust items. Strings,
            // macros and function bodies can all contain `</script>` tokens.
            while !closing_tag(input) {
                if input.is_empty() {
                    return Err(Error::new(start.span, "missing </script>"));
                }
                script.push(input.parse()?);
            }
            input.parse::<Token![<]>()?;
            input.parse::<Token![/]>()?;
            if !input.peek(kw::script) {
                return Err(input.error("expected </script>"));
            }
            input.parse::<kw::script>()?;
            let end = input.parse::<Token![>]>()?;
            if input.is_empty() {
                return Err(Error::new(end.span, "expected a root element"));
            }
        }
        let root = input.parse()?;
        if !input.is_empty() {
            return Err(input.error("expected a single root element"));
        }
        Ok(Self { script, root })
    }
}
