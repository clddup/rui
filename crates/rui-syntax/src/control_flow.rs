use proc_macro2::{Span, TokenStream, TokenTree};
use syn::{
    Error, Ident, Result, Token, braced, parenthesized,
    parse::ParseStream,
    token::{Brace, Paren},
};

use crate::{
    Node,
    template::{closing_tag, expression},
};

mod kw {
    syn::custom_keyword!(each);
    syn::custom_keyword!(key);
    syn::custom_keyword!(provide);
    syn::custom_keyword!(provide_eq);
    syn::custom_keyword!(presence);
}

pub(crate) fn directive(header: ParseStream, input: ParseStream) -> Result<Node> {
    let start = header.parse::<Token![#]>()?.span;
    if header.peek(Token![if]) {
        header.parse::<Token![if]>()?;
        let condition = Box::new(expression(header)?);
        let (yes, otherwise) = block(input, Block::If, start)?;
        let no = if otherwise {
            block(input, Block::Else, start)?.0
        } else {
            Vec::new()
        };
        return Ok(Node::If { condition, yes, no });
    }

    if header.peek(kw::key) {
        header.parse::<kw::key>()?;
        if header.is_empty() {
            return Err(header.error("expected an expression after #key"));
        }
        let key = Box::new(expression(header)?);
        let (body, _) = block(input, Block::Key, start)?;
        return Ok(Node::Key { key, body });
    }

    if header.peek(kw::presence) {
        header.parse::<kw::presence>()?;
        let binding = header.parse()?;
        header.parse::<Token![=]>()?;
        let show = Box::new(header.parse()?);
        let policy = if header.is_empty() {
            None
        } else {
            header.parse::<Token![,]>()?;
            Some(Box::new(expression(header)?))
        };
        let (body, _) = block(input, Block::Presence, start)?;
        return Ok(Node::Presence {
            binding,
            show,
            policy,
            body,
        });
    }

    if header.peek(kw::provide) || header.peek(kw::provide_eq) {
        let comparable = header.peek(kw::provide_eq);
        let kind = if comparable {
            header.parse::<kw::provide_eq>()?;
            Block::ProvideEq
        } else {
            header.parse::<kw::provide>()?;
            Block::Provide
        };
        let value = Box::new(expression(header)?);
        let (body, _) = block(input, kind, start)?;
        return Ok(Node::Provide {
            comparable,
            value,
            body,
        });
    }

    header.parse::<kw::each>()?;
    // A Rust expression parser would consume `as` as a cast. Take only the
    // final `as ident (group)` suffix out of the expression's token stream.
    let mut tokens = TokenStream::new();
    while !(header.peek(Token![as]) && header.peek2(Ident) && header.peek3(Paren)) {
        if header.is_empty() {
            return Err(header.error("expected {#each items as item (key)}"));
        }
        tokens.extend([header.parse::<TokenTree>()?]);
    }
    if tokens.is_empty() {
        return Err(header.error("expected a Rust iterable expression"));
    }
    // An unexpected end of the detached stream has no source span. Point
    // that diagnostic at the separator where the iterable should have ended.
    let iterable = Box::new(syn::parse2(tokens).map_err(|err| {
        if err.span().source_text().is_none() {
            header.error(err)
        } else {
            err
        }
    })?);
    header.parse::<Token![as]>()?;
    let item = header.parse()?;
    let key;
    parenthesized!(key in header);
    let key = Box::new(expression(&key)?);
    if !header.is_empty() {
        return Err(header.error("unexpected tokens after each key"));
    }
    let (body, _) = block(input, Block::Each, start)?;
    Ok(Node::Each {
        iterable,
        item,
        key,
        body,
    })
}

enum Block {
    If,
    Else,
    Provide,
    ProvideEq,
    Presence,
    Key,
    Each,
}

// Parse siblings on the enclosing stream so a block cannot cross a closing
// tag. The flag records whether the terminator opened an else branch.
fn block(input: ParseStream, kind: Block, start: Span) -> Result<(Vec<Node>, bool)> {
    let mut nodes = Vec::new();
    while !input.is_empty() && !closing_tag(input) {
        if terminator_ahead(input)? {
            let end;
            braced!(end in input);
            let otherwise = end.peek(Token![:]);
            if otherwise {
                end.parse::<Token![:]>()?;
                let marker = end.parse::<Token![else]>()?;
                match kind {
                    Block::If => {}
                    Block::Else => return Err(Error::new(marker.span, "duplicate {:else}")),
                    Block::Each => return Err(Error::new(marker.span, "expected {/each}")),
                    Block::Key => return Err(Error::new(marker.span, "expected {/key}")),
                    Block::Presence => return Err(Error::new(marker.span, "expected {/presence}")),
                    Block::Provide => return Err(Error::new(marker.span, "expected {/provide}")),
                    Block::ProvideEq => {
                        return Err(Error::new(marker.span, "expected {/provide_eq}"));
                    }
                }
            } else {
                end.parse::<Token![/]>()?;
                match kind {
                    Block::If | Block::Else => {
                        end.parse::<Token![if]>()?;
                    }
                    Block::Each => {
                        end.parse::<kw::each>()?;
                    }
                    Block::Key => {
                        end.parse::<kw::key>()?;
                    }
                    Block::Presence => {
                        end.parse::<kw::presence>()?;
                    }
                    Block::Provide => {
                        end.parse::<kw::provide>()?;
                    }
                    Block::ProvideEq => {
                        end.parse::<kw::provide_eq>()?;
                    }
                }
            }
            if !end.is_empty() {
                return Err(end.error("unexpected block terminator content"));
            }
            return Ok((nodes, otherwise));
        }
        nodes.push(input.parse()?);
    }
    let message = match kind {
        Block::If | Block::Else => "missing {/if}",
        Block::Each => "missing {/each}",
        Block::Key => "missing {/key}",
        Block::Presence => "missing {/presence}",
        Block::Provide => "missing {/provide}",
        Block::ProvideEq => "missing {/provide_eq}",
    };
    Err(if input.is_empty() {
        Error::new(start, message)
    } else {
        input.error(message)
    })
}

fn terminator_ahead(input: ParseStream) -> Result<bool> {
    if !input.peek(Brace) {
        return Ok(false);
    }
    let ahead = input.fork();
    let marker;
    braced!(marker in ahead);
    // `::path` is a Rust expression, not a branch marker.
    Ok(marker.peek(Token![/]) || (marker.peek(Token![:]) && !marker.peek(Token![::])))
}
