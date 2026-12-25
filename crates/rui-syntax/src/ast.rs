use syn::{Expr, Ident, Item, LitStr};

pub struct Component {
    pub name: Ident,
    pub items: Vec<Item>,
    /// Number of module items preceding the component (macro_rules! is lexical).
    pub item_index: usize,
    pub locals: Vec<syn::Stmt>,
    /// The entire parenthesized return value, including both delimiters.
    pub template_span: proc_macro2::Span,
    pub root: Element,
}

pub struct Element {
    pub tag: Ident,
    pub attrs: Vec<(Ident, Value)>,
    pub children: Vec<Node>,
}

// Keep the common expression case inline rather than allocating for every attribute.
#[allow(clippy::large_enum_variant)]
pub enum Value {
    /// A quoted string or a Rust expression in braces.
    Expr(Expr),
    /// A double-braced list of named Rust expressions, e.g. `{{ x: 1, y: f() }}`.
    Object(Vec<(Ident, Expr)>),
}

pub enum Node {
    Element(Element),
    Text(LitStr),
    Expression(Box<Expr>),
    If {
        condition: Box<Expr>,
        yes: Vec<Node>,
        no: Vec<Node>,
    },
    Presence {
        binding: Ident,
        show: Box<Expr>,
        policy: Option<Box<Expr>>,
        body: Vec<Node>,
    },
    Provide {
        comparable: bool,
        value: Box<Expr>,
        body: Vec<Node>,
    },
    Key {
        key: Box<Expr>,
        body: Vec<Node>,
    },
    Each {
        iterable: Box<Expr>,
        item: Ident,
        key: Box<Expr>,
        body: Vec<Node>,
    },
}
