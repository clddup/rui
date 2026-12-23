use syn::{
    Attribute, Error, Ident, Result, ReturnType, Signature, Stmt, Token, Type, Visibility, braced,
    parenthesized,
    parse::{Parse, ParseStream, discouraged::Speculative},
    token::Paren,
};

use crate::Component;

const REQUIRED: &str = "需要返回 View 的组件函数，例如 fn App() -> View { return (<div/>); }";
const RETURN: &str = "JSX 仅可用于组件函数末尾的一个 return (<根元素/>);";

// Only look ahead at a module item boundary. Ordinary items (including macro
// bodies) are consumed by syn, never scanned for tags or `return` tokens.
fn component_header(input: ParseStream) -> Result<Option<Ident>> {
    let fork = input.fork();
    let attrs = fork.call(Attribute::parse_outer)?;
    let vis: Visibility = fork.parse()?;
    let Ok(sig) = fork.parse::<Signature>() else {
        return Ok(None);
    };
    if !matches!(&sig.output, ReturnType::Type(_, ty) if matches!(ty.as_ref(),
        Type::Path(p) if p.qself.is_none() && p.path.is_ident("View")))
    {
        return Ok(None);
    }
    if !attrs.is_empty()
        || !matches!(vis, Visibility::Inherited)
        || !sig.ident.to_string().starts_with(char::is_uppercase)
        || sig.asyncness.is_some()
        || sig.constness.is_some()
        || sig.unsafety.is_some()
        || sig.abi.is_some()
        || sig.generics.lt_token.is_some()
        || sig.generics.where_clause.is_some()
        || !sig.inputs.is_empty()
        || sig.variadic.is_some()
    {
        return Err(Error::new(
            sig.ident.span(),
            "组件签名应为 fn Name() -> View（大写开头，无属性、修饰符、泛型或参数）",
        ));
    }
    input.advance_to(&fork);
    Ok(Some(sig.ident))
}

impl Parse for Component {
    fn parse(input: ParseStream) -> Result<Self> {
        let mut items = Vec::new();
        let mut component = None;
        while !input.is_empty() {
            if input.peek(Token![<]) {
                return Err(input.error(REQUIRED));
            }
            let Some(name) = component_header(input)? else {
                items.push(input.parse()?);
                continue;
            };
            if component.is_some() {
                return Err(Error::new(
                    name.span(),
                    "每个 .rui 文件只能声明一个组件函数",
                ));
            }
            let body;
            let braces = braced!(body in input);
            let mut locals = Vec::new();
            while !body.peek(Token![return]) {
                if body.is_empty() {
                    return Err(Error::new(braces.span.close(), RETURN));
                }
                let statement = body
                    .parse::<Stmt>()
                    .map_err(|e| Error::new(e.span(), format!("{e}；{RETURN}")))?;
                locals.push(statement);
            }
            body.parse::<Token![return]>()?;
            if !body.peek(Paren) {
                return Err(body.error(RETURN));
            }
            let template;
            let parens = parenthesized!(template in body);
            if !template.peek(Token![<]) {
                return Err(Error::new(parens.span.open(), RETURN));
            }
            let root = template.parse()?;
            if !template.is_empty() {
                return Err(template.error("expected a single root element"));
            }
            if !body.peek(Token![;]) {
                return Err(Error::new(parens.span.close(), RETURN));
            }
            body.parse::<Token![;]>()?;
            if !body.is_empty() {
                return Err(body.error(RETURN));
            }
            component = Some((name, items.len(), locals, root, parens.span.join()));
        }
        let (name, item_index, locals, root, template_span) =
            component.ok_or_else(|| input.error(REQUIRED))?;
        Ok(Self {
            name,
            items,
            item_index,
            locals,
            root,
            template_span,
        })
    }
}
