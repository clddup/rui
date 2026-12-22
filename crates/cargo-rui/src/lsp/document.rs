use rui_syntax::Node;
use serde_json::{Value, json};
use std::ops::Range;
use syn::{Ident, ImplItem, Item};

#[derive(Clone)]
pub(super) struct Document {
    pub text: String,
    starts: Vec<usize>,
}

impl Document {
    pub fn new(text: &str) -> Self {
        let mut starts = vec![0];
        for (i, byte) in text.bytes().enumerate() {
            if byte == b'\n' || (byte == b'\r' && text.as_bytes().get(i + 1) != Some(&b'\n')) {
                starts.push(i + 1);
            }
        }
        Self {
            text: text.to_owned(),
            starts,
        }
    }

    fn position(&self, offset: usize) -> Value {
        let line = self.starts.partition_point(|&start| start <= offset) - 1;
        let prefix = self.text[self.starts[line]..offset].trim_end_matches('\r');
        json!({"line":line, "character":prefix.encode_utf16().count()})
    }

    pub fn range(&self, bytes: Range<usize>) -> Value {
        json!({"start":self.position(bytes.start), "end":self.position(bytes.end)})
    }

    pub fn offset(&self, position: &Value) -> Option<usize> {
        let line = usize::try_from(position["line"].as_u64()?).ok()?;
        let mut units = usize::try_from(position["character"].as_u64()?).ok()?;
        let start = *self.starts.get(line)?;
        let end = self
            .starts
            .get(line + 1)
            .copied()
            .unwrap_or(self.text.len());
        let content = self.text[start..end].trim_end_matches(['\r', '\n']);
        for (index, ch) in content.char_indices() {
            if units == 0 {
                return Some(start + index);
            }
            units = units.checked_sub(ch.len_utf16())?;
        }
        // LSP clamps columns past the line to its end.
        Some(start + content.len())
    }

    pub fn diagnostics(&self) -> Value {
        let Err(errors) = rui_syntax::parse(&self.text) else {
            return json!([]);
        };
        Value::Array(errors.into_iter().map(|error| {
            let span = error.span();
            let mut range = span.byte_range();
            if span.source_text().is_none() {
                range = self.text.len()..self.text.len();
            } else if range.is_empty() && let Some(ch) = self.text[range.start..].chars().next() {
                range.end += ch.len_utf8();
            }
            json!({"source":"rui-syntax", "severity":1, "message":error.to_string(), "range":self.range(range)})
        }).collect())
    }

    pub fn formatting(&self) -> Value {
        match crate::format::document(&self.text) {
            Ok(output) if output != self.text => json!([{
                "range":self.range(0..self.text.len()), "newText":output
            }]),
            _ => json!([]),
        }
    }

    // Flat SymbolInformation works with clients both with and without
    // hierarchicalDocumentSymbolSupport. Navigate to the exact identifier.
    pub fn symbols(&self, uri: &str) -> Value {
        let Ok(component) = rui_syntax::parse(&self.text) else {
            return json!([]);
        };
        let mut symbols = Vec::new();
        let mut add = |ident: &Ident, kind: u8| {
            let range = self.range(ident.span().byte_range());
            symbols.push(json!({"name":ident.to_string(), "kind":kind, "location":{"uri":uri, "range":range}}));
        };
        for item in &component.script {
            match item {
                Item::Mod(m) => add(&m.ident, 2),
                Item::Enum(e) => add(&e.ident, 10),
                Item::Trait(t) => add(&t.ident, 11),
                Item::Fn(f) => add(&f.sig.ident, 12),
                Item::Static(s) => add(&s.ident, 13),
                Item::Const(c) => add(&c.ident, 14),
                Item::Struct(s) => add(&s.ident, 23),
                Item::Type(t) => add(&t.ident, 26),
                Item::Impl(i) => {
                    for member in &i.items {
                        if let ImplItem::Fn(method) = member {
                            add(&method.sig.ident, 6);
                        }
                    }
                }
                _ => {}
            }
        }
        add(&component.root.tag, 5);
        crate::visit_nodes(&component.root.children, &mut |node| {
            if let Node::Element(element) = node {
                add(&element.tag, 5);
            }
        });
        Value::Array(symbols)
    }
}
