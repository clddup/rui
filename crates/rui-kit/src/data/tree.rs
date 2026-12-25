//! Pure immutable preorder model, cursor navigation and disclosure.
use std::{
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
};
type SharedString = Rc<str>;
#[derive(Clone, Debug)]
pub struct TreeNode {
    pub id: String,
    pub label: String,
    pub disabled: bool,
    pub children: Vec<TreeNode>,
}
impl TreeNode {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            disabled: false,
            children: Vec::new(),
        }
    }
    pub fn children(mut self, children: impl IntoIterator<Item = Self>) -> Self {
        self.children = children.into_iter().collect();
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

struct Entry {
    id: SharedString,
    label: SharedString,
    disabled: bool,
    parent: Option<usize>,
    depth: usize,
    position: usize,
    siblings: usize,
    end: usize,
}
#[derive(Default)]
struct Snapshot {
    entries: Vec<Entry>,
    by_id: HashMap<SharedString, usize>,
}

/// Immutable preorder snapshot. A collapsed subtree is skipped in one step.
#[derive(Clone)]
pub struct TreeNodes(Result<Rc<Snapshot>, String>);

// Immutable snapshots: equality must never walk the tree during a parent render.
impl PartialEq for TreeNodes {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Ok(a), Ok(b)) => Rc::ptr_eq(a, b),
            (Err(a), Err(b)) => a == b,
            _ => false,
        }
    }
}
impl Eq for TreeNodes {}

impl TreeNodes {
    pub fn new(nodes: impl IntoIterator<Item = TreeNode>) -> Self {
        let nodes: Vec<_> = nodes.into_iter().collect();
        let mut data = Snapshot::default();
        let mut stack = vec![(None, nodes.into_iter().enumerate(), 0)];
        while let Some((parent, mut nodes, depth)) = stack.pop() {
            let Some((position, node)) = nodes.next() else {
                continue;
            };
            let siblings = nodes.len() + position + 1;
            // The remaining sibling count is known before descending.
            let index = data.entries.len();
            let id = SharedString::from(node.id);
            if id.trim().is_empty() || data.by_id.insert(id.clone(), index).is_some() {
                return Self(Err(format!("Rui: empty or duplicate Tree ID {id:?}")));
            }
            data.entries.push(Entry {
                id,
                label: node.label.into(),
                disabled: node.disabled,
                parent,
                depth,
                position,
                siblings,
                end: index + 1,
            });
            stack.push((parent, nodes, depth));
            stack.push((
                Some(index),
                node.children.into_iter().enumerate(),
                depth + 1,
            ));
        }
        for i in (0..data.entries.len()).rev() {
            if let Some(parent) = data.entries[i].parent {
                data.entries[parent].end = data.entries[parent].end.max(data.entries[i].end);
            }
        }
        Self(Ok(Rc::new(data)))
    }
}
impl Default for TreeNodes {
    fn default() -> Self {
        Self::new([])
    }
}

impl TreeNodes {
    /// Render this diagnostic instead of mounting a viewport for invalid data.
    pub fn error(&self) -> Option<&str> {
        self.0.as_ref().err().map(String::as_str)
    }
}

#[derive(Default)]
pub(crate) struct State {
    expanded: HashSet<SharedString>,
    indexed: Weak<Snapshot>,
    visible: Rc<Vec<usize>>,
}

impl State {
    fn toggle(&mut self, id: &SharedString) {
        if !self.expanded.remove(id) {
            self.expanded.insert(id.clone());
        }
        self.indexed = Weak::new();
    }

    fn visible(&mut self, data: &Rc<Snapshot>) -> Rc<Vec<usize>> {
        let source = Rc::downgrade(data);
        if self.indexed.ptr_eq(&source) {
            return self.visible.clone();
        }
        self.expanded.retain(|key| {
            data.by_id
                .get(key)
                .is_some_and(|&i| data.entries[i].end > i + 1)
        });
        let mut visible = Vec::new();
        let mut i = 0;
        while i < data.entries.len() {
            let entry = &data.entries[i];
            visible.push(i);
            i = if !entry.disabled && self.expanded.contains(&entry.id) {
                i + 1
            } else {
                entry.end
            };
        }
        self.indexed = source;
        self.visible = Rc::new(visible);
        self.visible.clone()
    }
}

// Preorder makes the last visible index at or before a hidden selection
// its nearest visible ancestor. A disabled branch cannot expose children.
fn cursor_for(data: &Snapshot, visible: &[usize], selected: usize) -> Option<usize> {
    let pos = visible.partition_point(|&i| i <= selected).checked_sub(1)?;
    let entry = &data.entries[visible[pos]];
    if entry.disabled {
        visible.binary_search(&entry.parent?).ok()
    } else {
        Some(pos)
    }
}

#[derive(Clone)]
pub(crate) struct Frame {
    data: Rc<Snapshot>,
    pub visible: Rc<Vec<usize>>,
    pub selected: Option<usize>,
    pub cursor: Option<usize>,
}
pub struct Content {
    pub id: String,
    pub label: String,
    pub depth: usize,
    pub position: usize,
    pub siblings: usize,
    pub selected: bool,
    pub disabled: bool,
    pub expanded: Option<bool>,
}
impl State {
    pub fn frame(&mut self, items: &TreeNodes, value: &str) -> Frame {
        let data = items.0.clone().unwrap_or_default();
        let selected = data.by_id.get(value).copied();
        let visible = self.visible(&data);
        let cursor = selected.and_then(|i| cursor_for(&data, &visible, i));
        Frame {
            data,
            visible,
            selected,
            cursor,
        }
    }
    pub fn disclose(&mut self, key: &str) {
        self.toggle(&key.into());
    }
}
impl Frame {
    pub fn key_for(&self, index: usize) -> String {
        self.data.entries[index].id.to_string()
    }
    pub fn content(&self, index: usize, position: usize) -> Content {
        let e = &self.data.entries[index];
        let expanded =
            (e.end > index + 1).then(|| self.visible.get(position + 1) == Some(&(index + 1)));
        Content {
            id: e.id.to_string(),
            label: e.label.to_string(),
            depth: e.depth,
            position: e.position,
            siblings: e.siblings,
            selected: self.selected == Some(index),
            disabled: e.disabled,
            expanded,
        }
    }
    pub fn navigate(&self, key: &str, state: &mut State) -> Option<String> {
        let indices = &self.visible;
        let entries = &self.data.entries;
        let cursor = self.cursor;
        let current = cursor.map(|p| indices[p]);
        let enabled = |i: &usize| !entries[*i].disabled;
        let next = match key {
            "up" | "end" => indices[..if key == "end" {
                indices.len()
            } else {
                cursor.unwrap_or(indices.len())
            }]
                .iter()
                .rev()
                .copied()
                .find(enabled),
            "down" | "home" => indices[if key == "home" {
                0
            } else {
                cursor.map_or(0, |p| p + 1)
            }..]
                .iter()
                .copied()
                .find(enabled),
            "left" | "right" | "enter" | "space" => {
                let i = current?;
                let entry = &entries[i];
                let expanded = state.expanded.contains(&entry.id);
                match key {
                    "left" if !expanded => entry.parent,
                    "right" if expanded => indices[cursor.unwrap() + 1..]
                        .iter()
                        .copied()
                        .take_while(|&j| j < entry.end)
                        .find(enabled),
                    _ => {
                        if entry.end > i + 1 {
                            state.toggle(&entry.id);
                        }
                        None
                    }
                }
            }
            _ => return None,
        };

        next.filter(|&i| Some(i) != self.selected && !entries[i].disabled)
            .map(|i| entries[i].id.to_string())
    }
}

#[cfg(test)]
#[path = "tree_tests.rs"]
mod tests;
