//! Virtualized outline: the owner selects by ID, this instance owns disclosure.
use crate::{Glyph, Theme, theme};
use gpui_base::{A11yDisabledExt, actions::Confirm};
use rui::{
    Callback,
    native::{
        Scope, View,
        gpui::{
            App, Context, Entity, FocusHandle, Role, ScrollStrategy, SharedString, StyleRefinement,
            UniformListScrollHandle, Window, div, prelude::*, px, rgb,
        },
    },
};
use std::{
    collections::{HashMap, HashSet},
    rc::{Rc, Weak},
};

const NODE_HEIGHT: f32 = 28.;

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

#[doc(hidden)]
pub use rui::native::builder_props as Props;
#[derive(Clone, rui::native::typed_builder::TypedBuilder)]
#[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
pub struct Props {
    pub label: String,
    pub items: TreeNodes,
    pub value: String,
    pub on_change: Callback<String>,
    /// Suspend input without collapsing any of the expanded branches.
    #[builder(default)]
    pub disabled: bool,
    #[builder(default = 240.)]
    pub height: f32,
}

#[derive(Default)]
struct State {
    disabled: bool,
    expanded: HashSet<SharedString>,
    indexed: Weak<Snapshot>,
    visible: Rc<Vec<usize>>,
    scroll: UniformListScrollHandle,
    revealed: Option<(SharedString, usize)>,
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
struct Frame {
    focus: FocusHandle,
    data: Rc<Snapshot>,
    state: Entity<State>,
    visible: Rc<Vec<usize>>,
    selected: Option<usize>,
    cursor: Option<usize>,
    change: Option<Callback<String>>,
    colors: Theme,
}
impl Frame {
    fn toggle(&self, index: usize, cx: &mut App) {
        let entry = &self.data.entries[index];
        if entry.disabled || entry.end == index + 1 {
            return;
        }
        self.state.update(cx, |s, cx| {
            if s.disabled {
                return;
            }
            s.toggle(&entry.id);
            cx.notify();
        });
    }
    fn select(&self, index: usize, cx: &mut App) {
        let entry = &self.data.entries[index];
        if let Some(change) = &self.change
            && !entry.disabled
            && self.selected != Some(index)
        {
            change.emit(entry.id.to_string(), cx);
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
    fn item(self: &Rc<Self>, pos: usize, focused: bool, cx: &App) -> View {
        let i = self.visible[pos];
        let entry = &self.data.entries[i];
        let folder = entry.end > i + 1;
        let disabled = entry.disabled || self.change.is_none();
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
                let color = if disabled {
                    colors.disabled
                } else if selected {
                    colors.on_accent
                } else {
                    colors.ink
                };
                let arrow = if expanded { Glyph::DOWN } else { Glyph::RIGHT };
                node.child(arrow.render(color))
            })
            .when(folder && !disabled, |node| {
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
            .when(focused && !disabled && self.cursor == Some(pos), |row| {
                row.aria_active_descendant()
            })
            .flex()
            .items_center()
            .w_full()
            .h(px(NODE_HEIGHT))
            .pl(px(4. + entry.depth as f32 * 16.))
            .pr(px(6.))
            .rounded(px(colors.radius))
            .when(selected && !disabled, |node| {
                node.bg(rgb(colors.accent))
                    .text_color(rgb(colors.on_accent))
            })
            .when(selected && disabled, |node| {
                node.bg(rgb(colors.disabled_surface))
            })
            .when(!disabled && !selected, |node| {
                node.hover(|s| s.bg(rgb(colors.subtle_hover)))
            })
            .when(disabled, |node| crate::choice::inert(node, colors.disabled))
            .when(!disabled, |node| {
                node.cursor_pointer().on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    select.select(i, cx);
                })
            })
            .child(marker)
            .child(div().min_w_0().truncate().child(entry.label.clone()))
            .a11y_disabled(disabled)
            .into_any_element()
    }
}

struct Body {
    frame: Rc<Frame>,
    scroll: UniformListScrollHandle,
}

impl Render for Body {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        tests::BUILDS.update(|n| n + 1);
        let mut rows = (*self.frame).clone();
        if rows.change.is_some() {
            rows.change = Some(super::route_change(cx.weak_entity(), |body| {
                body.frame.change.as_ref()
            }));
        }
        let rows = Rc::new(rows);
        super::viewport::fixed_rows(
            "nodes",
            rows.visible.len(),
            NODE_HEIGHT,
            move |range, w, cx| {
                let focused = rows.focus.is_focused(w);
                range.map(|p| rows.item(p, focused, cx)).collect()
            },
        )
        .size_full()
        .track_scroll(&self.scroll)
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
            s.disabled = props.disabled;
            let visible = s.visible(&data);
            let cursor = selected.and_then(|index| cursor_for(&data, &visible, index));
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
        focus: super::data_focus(scope, props.disabled),
        data,
        state,
        visible,
        selected,
        cursor,
        change: (!props.disabled).then_some(props.on_change),
        colors,
    });
    let body = scope.retained(
        1,
        StyleRefinement::default().size_full(),
        |_, _| Body {
            frame: frame.clone(),
            scroll,
        },
        |body| {
            // The visible index is replaced on either disclosure or data change.
            // The outer div supplies size, focus, and the current key handler.
            let changed = !Rc::ptr_eq(&body.frame.visible, &frame.visible)
                || body.frame.change.is_some() != frame.change.is_some()
                || body.frame.selected != frame.selected
                || body.frame.colors != frame.colors;
            body.frame = frame.clone();
            changed
        },
    );
    let height = if props.height.is_finite() {
        props.height.clamp(NODE_HEIGHT, 4096.)
    } else {
        240.
    };
    div()
        .id(scope.click_id(0))
        .role(Role::Tree)
        .aria_label(props.label)
        .w_full()
        .h(px(height))
        .text_size(px(14.))
        .text_color(rgb(colors.ink))
        .when(props.disabled, |node| {
            crate::choice::inert(node, colors.disabled)
        })
        .when(!props.disabled, |node| {
            let confirm = frame.clone();
            node.track_focus(&frame.focus)
                .tab_index(0)
                .focus_visible(theme::ring)
                .on_action(move |action: &Confirm, _, cx| {
                    if action.secondary || confirm.cursor.is_none() {
                        cx.propagate();
                    } else {
                        confirm.key("enter", cx);
                    }
                })
                .on_key_down(move |event, _, cx| {
                    if !event.keystroke.modifiers.modified() && !event.prefer_character_input {
                        frame.key(&event.keystroke.key, cx);
                    }
                })
        })
        .child(body)
        .a11y_disabled(props.disabled)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    thread_local! {
        pub(super) static BUILDS: std::cell::Cell<usize> = const {std::cell::Cell::new(0)};
    }

    #[test]
    fn retained_rows_follow_selection_theme_and_latest_parent_handler() {
        use gpui::{TestAppContext, point, size};
        use rui::native::{Root, init};
        use std::cell::Cell;

        #[derive(Clone)]
        struct Model {
            tree: TreeNodes,
            revision: Rc<Cell<usize>>,
            event: Rc<Cell<usize>>,
            selected: Rc<Cell<bool>>,
            disabled: Rc<Cell<bool>>,
            colors: Rc<Cell<Theme>>,
        }
        fn view(scope: &mut Scope<'_>, model: Model) -> View {
            let revision = model.revision.get();
            rui::provide(model.colors.get(), || {
                render(
                    scope,
                    Props {
                        disabled: model.disabled.get(),
                        items: model.tree,
                        value: if model.selected.get() {
                            "b".into()
                        } else {
                            String::new()
                        },
                        label: "Outline".into(),
                        height: 112.,
                        on_change: Callback::new(move |_| model.event.set(revision)),
                    },
                )
            })
        }
        let mut app = TestAppContext::single();
        app.update(init);
        let model = Model {
            tree: TreeNodes::new(
                [TreeNode::new("a", "Folder").children([TreeNode::new("b", "B")])],
            ),
            revision: Rc::default(),
            event: Rc::default(),
            selected: Rc::default(),
            disabled: Rc::default(),
            colors: Rc::new(Cell::new(Theme::light())),
        };
        let (root, cx) = app.add_window_view(|w, cx| Root::mount_with(view, model.clone(), w, cx));
        cx.simulate_resize(size(px(320.), px(200.)));
        cx.run_until_parked();
        let refresh = |cx: &mut gpui::VisualTestContext| {
            BUILDS.set(0);
            cx.update(|_, cx| cx.notify(root.entity_id()));
            cx.run_until_parked();
            BUILDS.get()
        };
        refresh(cx);
        for revision in 1..=10 {
            model.revision.set(revision);
            assert_eq!(refresh(cx), 0);
        }
        cx.simulate_click(point(px(45.), px(14.)), Default::default());
        cx.run_until_parked();
        assert_eq!(model.event.get(), 10);
        cx.simulate_click(point(px(12.), px(14.)), Default::default());
        cx.run_until_parked();
        model.selected.set(true);
        assert_eq!(refresh(cx), 1);
        model.colors.update(|mut c| {
            c.accent = 0x123456;
            c
        });
        assert_eq!(refresh(cx), 1);
        cx.update(|w, _| {
            assert!(
                w.painted_quads()
                    .iter()
                    .any(|q| q.background == rgb(0x123456).into())
            )
        });
        refresh(cx);
        assert_eq!(refresh(cx), 0);
        model.disabled.set(true);
        assert_eq!(refresh(cx), 1);
        refresh(cx);
        assert_eq!(refresh(cx), 0);
        model.revision.set(11);
        cx.simulate_click(point(px(45.), px(14.)), Default::default());
        cx.run_until_parked();
        assert_eq!(model.event.get(), 10);
        model.disabled.set(false);
        assert_eq!(refresh(cx), 1);
        cx.simulate_click(point(px(45.), px(14.)), Default::default());
        cx.run_until_parked();
        assert_eq!(model.event.get(), 11);
        cx.simulate_accessibility_activation();
        cx.run_until_parked();
        assert_eq!(refresh(cx), 1);
    }

    #[test]
    fn identity_is_per_snapshot_or_diagnostic() {
        let new = || TreeNodes::new([TreeNode::new("a", "A")]);
        let tree = new();
        assert!(tree == tree.clone());
        assert!(tree != new());
        let invalid = |id: &str| TreeNodes::new([TreeNode::new(id, "A"), TreeNode::new(id, "B")]);
        assert!(invalid("a") == invalid("a"));
        assert!(invalid("a") != invalid("b"));
        assert!(invalid("a") != tree);
    }

    #[test]
    fn index_tracks_snapshot_and_disclosure_not_selection() {
        let branch = || TreeNode::new("a", "A").children([TreeNode::new("b", "B")]);
        let first = TreeNodes::new([branch()]).0.unwrap();
        let mut state = State::default();
        let closed = state.visible(&first);
        assert_eq!(cursor_for(&first, &closed, 1), Some(0));
        assert!(Rc::ptr_eq(&closed, &state.visible(&first.clone())));
        state.toggle(&"a".into());
        let open = state.visible(&first);
        assert_eq!(cursor_for(&first, &open, 1), Some(1));
        assert_eq!(closed.as_slice(), &[0]);
        let reordered = TreeNodes::new([TreeNode::new("c", "C"), branch()])
            .0
            .unwrap();
        assert_eq!(state.visible(&reordered).as_slice(), &[0, 1, 2]);
        state.toggle(&"a".into());
        assert_eq!(state.visible(&reordered).as_slice(), &[0, 1]);
        let weak = Rc::downgrade(&reordered);
        drop(reordered);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn cursor_matches_enabled_ancestor_scan_across_disclosure_states() {
        let data = TreeNodes::new([
            TreeNode::new("a", "A").children([
                TreeNode::new("b", "B").children([TreeNode::new("c", "C")]),
                TreeNode::new("d", "D")
                    .disabled(true)
                    .children([TreeNode::new("e", "E")]),
                TreeNode::new("f", "F"),
            ]),
            TreeNode::new("g", "G").disabled(true),
        ])
        .0
        .unwrap();
        let mut state = State::default();
        for toggle in ["a", "b", "a", "b"] {
            state.toggle(&toggle.into());
            let visible = state.visible(&data);
            for selected in 0..data.entries.len() {
                let expected = visible.iter().rposition(|&i| {
                    let entry = &data.entries[i];
                    !entry.disabled && (i..entry.end).contains(&selected)
                });
                assert_eq!(cursor_for(&data, &visible, selected), expected);
            }
        }
    }
}
