use syn::{Expr, Ident, Item, LitStr};

pub struct Component {
    pub script: Vec<Item>,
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
    Provide {
        value: Box<Expr>,
        body: Vec<Node>,
    },
    Each {
        iterable: Box<Expr>,
        item: Ident,
        key: Box<Expr>,
        body: Vec<Node>,
    },
}
