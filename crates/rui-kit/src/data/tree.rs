//! Virtualized outline: the owner selects by ID, this instance owns disclosure.
use crate::{Arrow, Theme, theme};
use gpui_base::A11yDisabledExt;
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{
            App, Entity, Role, ScrollStrategy, SharedString, UniformListScrollHandle, div,
            prelude::*, px, rgb, uniform_list,
        },
    },
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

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

#[doc(hidden)]
pub use rui::native::builder_props as Props;
#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub items: TreeNodes,
    pub value: String,
    pub on_change: Callback<String>,
    #[builder(default = 240.)]
    pub height: f32,
}

#[derive(Default)]
struct State {
    expanded: HashSet<SharedString>,
    scroll: UniformListScrollHandle,
    revealed: Option<(SharedString, usize)>,
}
struct Frame {
    data: Rc<Snapshot>,
    state: Entity<State>,
    visible: Vec<usize>,
    selected: Option<usize>,
    cursor: Option<usize>,
    change: Callback<String>,
    colors: Theme,
}
impl Frame {
    fn toggle(&self, index: usize, cx: &mut App) {
        let entry = &self.data.entries[index];
        if entry.disabled || entry.end == index + 1 {
            return;
        }
        self.state.update(cx, |s, cx| {
            if !s.expanded.remove(&entry.id) {
                s.expanded.insert(entry.id.clone());
            }
            cx.notify();
        });
    }
    fn select(&self, index: usize, cx: &mut App) {
        let entry = &self.data.entries[index];
        if !entry.disabled && self.selected != Some(index) {
            self.change.emit(entry.id.to_string(), cx);
        }
    }
    fn key(&self, key: &str, cx: &mut App) {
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
                let Some(i) = current else { return };
                let entry = &entries[i];
                let expanded = self.state.read(cx).expanded.contains(&entry.id);
                match key {
                    "left" if !expanded => entry.parent,
                    "right" if expanded => indices[cursor.unwrap() + 1..]
                        .iter()
                        .copied()
                        .take_while(|&j| j < entry.end)
                        .find(enabled),
                    _ => {
                        self.toggle(i, cx);
                        None
                    }
                }
            }
            _ => return,
        };
        cx.stop_propagation();
        if let Some(i) = next {
            self.select(i, cx);
        }
    }
    fn item(self: &Rc<Self>, pos: usize, cx: &App) -> View {
        let i = self.visible[pos];
        let entry = &self.data.entries[i];
        let folder = entry.end > i + 1;
        let expanded = self.state.read(cx).expanded.contains(&entry.id) && !entry.disabled;
        let selected = self.selected == Some(i);
        let colors = self.colors;
        let toggle = self.clone();
        let select = self.clone();
        let marker = div()
            .id("disclosure")
            .w(px(20.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .flex_none()
            .when(folder, |node| {
                let color = if entry.disabled {
                    colors.disabled
                } else if selected {
                    colors.on_accent
                } else {
                    colors.ink
                };
                let arrow = if expanded { Arrow::Down } else { Arrow::Right };
                node.child(arrow.render(color))
            })
            .when(folder && !entry.disabled, |node| {
                node.on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    toggle.toggle(i, cx);
                })
            });
        div()
            .id(entry.id.clone())
            .role(Role::TreeItem)
            .aria_label(entry.label.clone())
            .aria_level(entry.depth + 1)
            .aria_position_in_set(entry.position + 1)
            .aria_size_of_set(entry.siblings)
            .aria_selected(selected)
            .when(folder, |row| row.aria_expanded(expanded))
            .when(self.cursor == Some(pos), |row| row.aria_active_descendant())
            .flex()
            .items_center()
            .w_full()
            .h(px(28.))
            .pl(px(4. + entry.depth as f32 * 16.))
            .pr(px(6.))
            .rounded(px(colors.radius))
            .when(selected, |node| {
                node.bg(rgb(colors.accent))
                    .text_color(rgb(colors.on_accent))
            })
            .when(!entry.disabled && !selected, |node| {
                node.hover(|s| s.bg(rgb(colors.subtle_hover)))
            })
            .when(entry.disabled, |node| {
                crate::choice::inert(node, colors.disabled)
            })
            .when(!entry.disabled, |node| {
                node.cursor_pointer().on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    select.select(i, cx);
                })
            })
            .child(marker)
            .child(div().min_w_0().truncate().child(entry.label.clone()))
            .a11y_disabled(entry.disabled)
            .into_any_element()
    }
}

pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
    let colors = Theme::current();
    let data = match props.items.0 {
        Ok(snapshot) => snapshot,
        Err(message) => {
            return div()
                .text_color(rgb(colors.danger))
                .child(message)
                .into_any_element();
        }
    };
    let selected = data.by_id.get(props.value.as_str()).copied();
    let state = scope.native_state(0, |_, _| State::default());
    let (visible, cursor, scroll) = scope.with_context(|_, cx| {
        state.update(cx, |s, _| {
            s.expanded.retain(|key| {
                data.by_id
                    .get(key)
                    .is_some_and(|&i| data.entries[i].end > i + 1)
            });
            let mut visible = Vec::new();
            let mut cursor = None;
            let mut i = 0;
            while i < data.entries.len() {
                let entry = &data.entries[i];
                // Keep a hidden selection intact; navigate from its nearest visible ancestor.
                if !entry.disabled && selected.is_some_and(|index| i <= index && index < entry.end)
                {
                    cursor = Some(visible.len());
                }
                visible.push(i);
                i = if !entry.disabled && s.expanded.contains(&entry.id) {
                    i + 1
                } else {
                    entry.end
                };
            }
            let target = cursor.map(|pos| (data.entries[visible[pos]].id.clone(), pos));
            if s.revealed != target {
                if let Some(pos) = cursor {
                    s.scroll.scroll_to_item(pos, ScrollStrategy::Nearest);
                }
                s.revealed = target;
            }
            (visible, cursor, s.scroll.clone())
        })
    });
    let frame = Rc::new(Frame {
        data,
        state,
        visible,
        selected,
        cursor,
        change: props.on_change,
        colors,
    });
    let rows = frame.clone();
    let height = if props.height.is_finite() {
        props.height.clamp(28., 4096.)
    } else {
        240.
    };
    div()
        .id(scope.click_id(0))
        .role(Role::Tree)
        .aria_label(props.label)
        .tab_index(0)
        .focus_visible(theme::ring)
        .w_full()
        .h(px(height))
        .text_size(px(14.))
        .text_color(rgb(colors.ink))
        .on_key_down(move |event, _, cx| {
            if !event.keystroke.modifiers.modified() && !event.prefer_character_input {
                frame.key(&event.keystroke.key, cx);
            }
        })
        .child(
            uniform_list("nodes", rows.visible.len(), move |range, _, cx| {
                range.map(|p| rows.item(p, cx)).collect()
            })
            .size_full()
            .track_scroll(&scroll),
        )
        .into_any_element()
}
