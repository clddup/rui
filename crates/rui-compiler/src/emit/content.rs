//! Interleaved fills evaluate in source order but supply one value per field.
use super::{Text, children};
use crate::ir::{Binding, Call, Node};
use proc_macro2::TokenStream;
use quote::{format_ident, quote};
use syn::{Error, Result};

#[derive(Default)]
pub(super) struct TextSites {
    pub candidates: usize,
    pub owned: usize,
}

/// Public IR may have been edited after analysis. Validate even inside
/// conditional branches and fallbacks before any optimization or slicing.
pub(super) fn validate(call: &Call, sites: &mut TextSites) -> Result<()> {
    if !call.content_order.is_empty() {
        validate_order(call)?;
    }
    for field in &call.fields {
        match &field.value {
            Some(Binding::TextCandidate(_)) => sites.candidates += 1,
            Some(Binding::OwnedValue(_)) => sites.owned += 1,
            Some(Binding::Children(nodes)) => validate_nodes(nodes, sites)?,
            _ => {}
        }
    }
    Ok(())
}

fn validate_nodes(nodes: &[Node], sites: &mut TextSites) -> Result<()> {
    for node in nodes {
        match node {
            Node::Call(call) => validate(call, sites)?,
            Node::If { yes, no, .. } => {
                validate_nodes(yes, sites)?;
                validate_nodes(no, sites)?;
            }
            Node::Slot { fallback: body, .. }
            | Node::Each { body, .. }
            | Node::Key { body, .. }
            | Node::Presence { body, .. }
            | Node::Provide { body, .. } => validate_nodes(body, sites)?,
            Node::Expression(_) | Node::Text(_) => {}
        }
    }
    Ok(())
}

fn validate_order(call: &Call) -> Result<()> {
    let error = |span, why: &str| Error::new(span, format!("invalid content_order: {why}"));
    if !call.imported {
        return Err(error(call.tag.span(), "expected an imported component"));
    }
    let mut ends = vec![None; call.fields.len()];
    for segment in &call.content_order {
        let Some(field) = call.fields.get(segment.field) else {
            return Err(error(call.tag.span(), "field index out of bounds"));
        };
        let span = field.name.span();
        let Some(nodes) = field.children() else {
            return Err(error(span, "expected a Children field"));
        };
        let end = &mut ends[segment.field];
        let range = &segment.nodes;
        if range.start != end.unwrap_or(0)
            || range.end > nodes.len()
            || (range.is_empty() && (!nodes.is_empty() || end.is_some()))
        {
            return Err(error(span, "expected consecutive in-bounds node ranges"));
        }
        *end = Some(range.end);
    }
    let mut names = std::collections::HashSet::new();
    let mut content = false;
    for (field, end) in call.fields.iter().zip(ends) {
        let span = field.name.span();
        if !names.insert(&field.name) {
            return Err(error(span, "duplicate field"));
        }
        if let Some(nodes) = field.children() {
            if field.optional || end != Some(nodes.len()) {
                return Err(error(span, "expected complete coverage of a required slot"));
            }
            content = true;
        } else if content {
            return Err(error(span, "attributes must precede content"));
        }
    }
    Ok(())
}

pub(super) struct Assembly {
    pub start: usize,
    pub setup: TokenStream,
}

pub(super) fn assembly(call: &Call, plan: Option<&Text>) -> Option<Assembly> {
    if call.content_order.is_empty() {
        return None;
    }
    let start = call
        .fields
        .iter()
        .position(|field| field.children().is_some())?;
    let buffers: Vec<_> = (start..call.fields.len())
        .map(|i| format_ident!("__rui_slot_{i}"))
        .collect();
    let allocate = buffers
        .iter()
        .zip(&call.fields[start..])
        .map(|(buffer, field)| {
            let size = field.children().unwrap().len();
            let mutable = (size != 0).then(|| quote!(mut));
            quote!(let #mutable #buffer = ::rui::Children::with_capacity(#size);)
        });
    let write = call
        .content_order
        .iter()
        .filter(|s| !s.nodes.is_empty())
        .map(|segment| {
            let buffer = &buffers[segment.field - start];
            let nodes = call.fields[segment.field].children().unwrap();
            let body = children(&nodes[segment.nodes.clone()], plan);
            quote!({ let __nodes = &mut #buffer; #body })
        });
    // No closure: return still exits the original render, and the explicit
    // attribute expressions retain their builder/struct inference context.
    let setup = quote! {
        let __scope = &mut __scope.slot_scope();
        #(#allocate)*
        #(#write)*
        __rui_content = (#(#buffers,)*);
    };
    Some(Assembly { start, setup })
}
