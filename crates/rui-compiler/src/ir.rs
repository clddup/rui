//! Resolved component plan. No toolkit types, markup attribute strings or
//! runtime-generated IDs: each call site is assigned once during binding.
use rui_style::{Declaration, InlineProperty};
use std::ops::Range;
use syn::{Expr, Ident, Item, LitStr, Path};

/// Definite layout input, never inferred from a previously painted subtree.
#[derive(Debug, PartialEq)]
pub enum RetainedHeight {
    Pixels(u32),
    Prop(Ident),
}

pub struct Component {
    pub source_path: String,
    pub name: Ident,
    pub before: Vec<Item>,
    pub after: Vec<Item>,
    pub locals: Vec<syn::Stmt>,
    pub state: Option<Ident>,
    /// Explicit state initializer; otherwise stateful components use Default.
    pub init: Option<Ident>,
    /// Optional pure projection supplying the template-local `view` instead of `state`.
    pub project: Option<Ident>,
    /// Explicit outer height in pixels for an independently retained component.
    pub retained_height: Option<RetainedHeight>,
    pub implicit_props: bool,
    pub text_fields: Vec<Ident>,
    pub root: Call,
    /// Only components with dynamic class expressions need the runtime lookup table.
    pub dynamic_styles: bool,
}

#[derive(Clone)]
pub enum Utility {
    Alias(Vec<Declaration>),
    Native(proc_macro2::TokenStream),
}

pub struct Call {
    /// Original tag, distinct from a resolved module path parsed from the registry.
    pub tag: Ident,
    pub target: Path,
    /// Imported components choose their construction protocol in their own crate.
    pub imported: bool,
    pub site: usize,
    /// Each name occurs once. Content follows explicit attributes.
    pub fields: Vec<Field>,
    /// Empty means field order. Otherwise covers every Children field once
    /// in source order, possibly in multiple contiguous slices per field.
    pub content_order: Vec<ContentSegment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentSegment {
    /// Absolute index into Call::fields.
    pub field: usize,
    /// Half-open range within that field's Binding::Children.
    pub nodes: Range<usize>,
}

impl Call {
    /// Construct a call whose fields are already in evaluation order.
    pub fn new(tag: Ident, target: Path, imported: bool, site: usize, fields: Vec<Field>) -> Self {
        Self {
            tag,
            target,
            imported,
            site,
            fields,
            content_order: Vec::new(),
        }
    }
}

pub struct Field {
    pub name: Ident,
    pub optional: bool,
    pub value: Option<Binding>,
}

impl Field {
    /// Complete slot contents, independent of the evaluation schedule.
    pub fn children(&self) -> Option<&[Node]> {
        match &self.value {
            Some(Binding::Children(nodes)) => Some(nodes),
            _ => None,
        }
    }
}

pub enum Binding {
    Value(Expr),
    /// Only the imported component can authorize reading this path as text.
    TextCandidate(Expr),
    /// Built-in editor receives the caller's String directly.
    OwnedValue(Expr),
    Borrowed(Expr),
    Text(Expr),
    Event(Handler),
    Styles(Vec<StyleOp>),
    Children(Vec<Node>),
}

pub enum Handler {
    Forward(Expr),
    Adapt(Expr),
    Method(Expr),
    Capture(syn::ExprCall),
}

pub enum StyleOp {
    Static(Vec<Declaration>, proc_macro2::Span),
    Native(proc_macro2::TokenStream),
    Dynamic(Expr),
    Inline(InlineProperty, proc_macro2::Span, Expr),
    Color(rui_style::InlineColor, proc_macro2::Span, Expr),
}

pub enum Node {
    Call(Call),
    Slot {
        field: Ident,
        fallback: Vec<Node>,
    },
    Text(LitStr),
    Expression(Box<Expr>),
    If {
        condition: Box<Expr>,
        yes: Vec<Node>,
        no: Vec<Node>,
    },
    Presence {
        site: usize,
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
        site: usize,
        key: Box<Expr>,
        body: Vec<Node>,
    },
    Each {
        site: usize,
        iterable: Box<Expr>,
        item: Ident,
        key: Box<Expr>,
        body: Vec<Node>,
    },
}
