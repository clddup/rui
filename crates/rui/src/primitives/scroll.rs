//! Scroll containers with optional, mount-bound navigation. Keys, if supplied,
//! describe direct children in display order (not descendants of a wrapper).
pub use crate::native::builder_props as Props;
use crate::{
    Children, Task,
    native::{Scope, View},
};
use gpui::{
    App, Bounds, GlobalElementId, InspectorElementId, LayoutId, Pixels, Point, ScrollHandle,
    Window, div, point, prelude::*, px,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
};
#[cfg(test)]
mod tests;

#[derive(Clone, Default)]
pub struct ScrollRef(Rc<RefCell<Weak<Target>>>);
#[derive(Debug, Clone, PartialEq)]
pub struct VisibleRange {
    /// Nonnegative logical distance from the start of the scroll axis.
    pub offset: f32,
    pub indices: std::ops::Range<usize>,
}
struct Target {
    owner: gpui::EntityId,
    window: gpui::AnyWindowHandle,
    handle: ScrollHandle,
    keys: RefCell<Vec<String>>,
    horizontal: bool,
}
impl Target {
    fn anchor(&self, old: &[String], new: &[String]) -> Option<(usize, Point<Pixels>)> {
        let index = self.visible().indices.start;
        let key = old.get(index)?;
        let next = new.iter().position(|k| k == key)?;
        let item = self.handle.bounds_for_item(index)?;
        let position = item.origin - self.handle.bounds().origin + self.handle.offset();
        Some((next, position))
    }

    fn visible(&self) -> VisibleRange {
        let h = &self.handle;
        let axis = |p: gpui::Point<gpui::Pixels>| if self.horizontal { p.x } else { p.y };
        let offset = -axis(h.offset());
        let start = axis(h.bounds().origin) + offset;
        let end = axis(h.bounds().bottom_right()) + offset;
        // Direct children follow flex order. Exclude items touching just an edge.
        let partition = |edge, first| {
            let (mut lo, mut hi) = (0, h.children_count());
            while lo < hi {
                let mid = (lo + hi) / 2;
                let Some(b) = h.bounds_for_item(mid) else {
                    break;
                };
                if if first {
                    axis(b.bottom_right()) <= edge
                } else {
                    axis(b.origin) < edge
                } {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            lo
        };
        let from = partition(start, true);
        VisibleRange {
            offset: f32::from(offset).max(0.),
            indices: from..partition(end, false).max(from),
        }
    }
}
impl ScrollRef {
    /// An event-time snapshot, not a subscription. A detached handle returns None.
    pub fn visible(&self) -> Option<VisibleRange> {
        self.0.borrow().upgrade().map(|t| t.visible())
    }
    fn request<S: 'static>(&self, change: impl FnOnce(&Target) -> bool + 'static) -> Task<S> {
        let weak = self.0.borrow().clone();
        Task::defer_for_window(move |origin, cx| {
            if let Some(t) = weak.upgrade()
                && origin == Some(t.window)
                && change(&t)
            {
                cx.notify(t.owner);
            }
        })
    }
    pub fn reveal<S: 'static>(&self, key: impl Into<String>) -> Task<S> {
        let key = key.into();
        self.request(move |t| {
            let Some(i) = t.keys.borrow().iter().position(|k| *k == key) else {
                return false;
            };
            if i >= t.handle.children_count() {
                return false;
            }
            t.handle.scroll_to_item(i);
            true
        })
    }
    pub fn scroll_to<S: 'static>(&self, distance: f32) -> Task<S> {
        self.request(move |t| {
            if !distance.is_finite() {
                return false;
            }
            let amount = px(-distance.max(0.));
            let origin = if t.horizontal {
                point(amount, px(0.))
            } else {
                point(px(0.), amount)
            };
            if origin == t.handle.offset() {
                return false;
            }
            t.handle.set_offset(origin);
            true
        })
    }
}
#[derive(typed_builder::TypedBuilder)]
#[builder(build_method(name=finish_props))]
pub struct Props {
    pub children: Children,
    #[builder(default)]
    pub horizontal: bool,
    #[builder(default)]
    pub max_height: Option<f32>,
    #[builder(default)]
    pub inset: f32,
    #[builder(default)]
    pub reveal: Option<usize>,
    #[builder(default, setter(into))]
    pub handle: Option<ScrollRef>,
    #[builder(default)]
    pub keys: Vec<String>,
}
#[derive(Default)]
struct Mount {
    scroll: ScrollHandle,
    reveal: Option<usize>,
    binding: Option<(ScrollRef, Rc<Target>)>,
}

// An insertion can change the sizes of all preceding rows. Record the new
// anchor's layout ID and restore its old viewport position before GPUI clamps
// the scroller and prepaints its children. Both hooks reuse the underlying
// layout box, so there is no speculative layout, second paint or extra row.
type ItemId = Rc<Cell<Option<LayoutId>>>;
enum Anchor {
    Item(ItemId),
    Viewport {
        item: ItemId,
        position: Point<Pixels>,
        scroll: ScrollHandle,
        horizontal: bool,
    },
}
struct Anchored(View, Anchor);
impl gpui::Element for Anchored {
    type RequestLayoutState = ();
    type PrepaintState = ();
    fn id(&self) -> Option<gpui::ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let id = self.0.request_layout(w, cx);
        if let Anchor::Item(item) = &self.1 {
            item.set(Some(id));
        }
        (id, ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        if let Anchor::Viewport {
            item,
            position,
            scroll,
            horizontal,
        } = &self.1
            && let Some(id) = item.get()
        {
            let offset = *position - (w.layout_bounds(id).origin - bounds.origin);
            scroll.set_offset(if *horizontal {
                point(offset.x, px(0.))
            } else {
                point(px(0.), offset.y)
            });
        }
        self.0.prepaint(w, cx);
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        self.0.paint(w, cx);
    }
}

pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
    let owner = scope.owner();
    if !p.keys.is_empty() {
        let mut unique = std::collections::HashSet::new();
        if p.keys.len() != p.children.len() || p.keys.iter().any(|k| !unique.insert(k)) {
            return div()
                .child("Scroll: expected one unique key per child")
                .into_any_element();
        }
    }
    let id = scope.click_id(0);
    let mount_id = scope.click_id(1);
    super::mounted(move |w, cx| {
        let height = f32::from(w.viewport_size().height) - p.inset;
        let state = w.use_keyed_state(mount_id, cx, |_, _| Mount::default());
        let (scroll, anchor) = state.update(cx, |s, _| {
            let reveal = p.reveal.filter(|i| *i < p.children.len());
            let mut anchor = None;
            if let Some(reference) = p.handle {
                if !s.binding.as_ref().is_some_and(|(r, t)| {
                    Rc::ptr_eq(&r.0, &reference.0) && t.horizontal == p.horizontal
                }) {
                    let target = Rc::new(Target {
                        owner,
                        window: w.window_handle(),
                        horizontal: p.horizontal,
                        handle: s.scroll.clone(),
                        keys: Default::default(),
                    });
                    *reference.0.borrow_mut() = Rc::downgrade(&target);
                    s.binding = Some((reference, target));
                }
                if let Some((_, t)) = &s.binding {
                    let mut old = t.keys.borrow_mut();
                    if *old != p.keys {
                        if reveal.is_none() && !old.is_empty() {
                            anchor = t.anchor(&old, &p.keys);
                        }
                        *old = p.keys;
                        s.reveal = None;
                    }
                }
            } else {
                s.binding = None;
            }
            if s.reveal != reveal {
                s.reveal = reveal;
                if let Some(i) = reveal {
                    s.scroll.scroll_to_item(i);
                }
            }
            (s.scroll.clone(), anchor)
        });
        // GPUI applies its delta before the custom bubble listener, then clamps
        // on the next prepaint. Clamp here too: only a real movement consumes
        // the wheel, even across a burst of events between two draws.
        let previous = Rc::new(Cell::new(scroll.offset()));
        let baseline = previous.clone();
        let measured = scroll.clone();
        let restore = anchor.map(|(index, position)| (index, position, scroll.clone()));
        let node = div()
            .on_children_prepainted(move |_, _, _| baseline.set(measured.offset()))
            .id(id)
            .flex()
            .min_h_0()
            .max_h(px(height.min(p.max_height.unwrap_or(height)).max(1.)))
            .when(p.horizontal, |n| n.overflow_x_scroll())
            .when(!p.horizontal, |n| n.flex_col().overflow_y_scroll())
            .track_scroll(&scroll)
            .on_scroll(move |_, _, cx| {
                let raw = scroll.offset();
                let max = scroll.max_offset();
                let clamped = point(raw.x.clamp(-max.x, px(0.)), raw.y.clamp(-max.y, px(0.)));
                scroll.set_offset(clamped);
                if previous.replace(clamped) != clamped {
                    cx.stop_propagation();
                }
            });
        let Some((index, position, scroll)) = restore else {
            return node.children(p.children).into_any_element();
        };
        let item = ItemId::default();
        let children = p
            .children
            .into_views()
            .into_iter()
            .enumerate()
            .map(|(i, child)| {
                if i == index {
                    Anchored(child, Anchor::Item(item.clone())).into_any_element()
                } else {
                    child
                }
            });
        Anchored(
            node.children(children).into_any_element(),
            Anchor::Viewport {
                item,
                position,
                scroll,
                horizontal: p.horizontal,
            },
        )
        .into_any_element()
    })
}

#[test]
fn prepending_a_key_preserves_the_partial_offset_on_both_axes() {
    use crate::native::{Root, init};
    use gpui::{ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext};

    #[derive(Clone)]
    struct List {
        horizontal: bool,
        inserted: Rc<Cell<bool>>,
        handle: ScrollRef,
    }
    fn scene(scope: &mut Scope<'_>, list: List) -> View {
        let mut keys = vec!["a", "b", "c", "d", "e"];
        if list.inserted.get() {
            keys.insert(0, "x");
        }
        let mut children = Children::default();
        for _ in &keys {
            children.push(div().size(px(40.)).flex_shrink_0().into_any_element());
        }
        let scroll = scope.child(
            0,
            render,
            Props::builder()
                .children(children)
                .keys(keys.into_iter().map(str::to_owned).collect())
                .horizontal(list.horizontal)
                .handle(list.handle)
                .max_height(Some(120.))
                .finish_props(),
        );
        div().size(px(120.)).child(scroll).into_any_element()
    }
    let draw = |cx: &mut VisualTestContext| {
        cx.update(|w, cx| {
            w.refresh();
            w.draw(cx).clear(cx);
        });
        cx.run_until_parked();
    };
    for horizontal in [true, false] {
        let mut app = TestAppContext::single();
        app.update(init);
        let list = List {
            horizontal,
            inserted: Rc::new(Cell::new(false)),
            handle: ScrollRef::default(),
        };
        let (_, cx) = app.add_window_view(|w, cx| Root::mount_with(scene, list.clone(), w, cx));
        draw(cx);
        let visible = || list.handle.visible().unwrap();
        for delta in [40., 4.] {
            cx.simulate_event(ScrollEvent {
                position: point(px(12.), px(12.)),
                delta: ScrollDelta::Pixels(if horizontal {
                    point(px(-delta), px(0.))
                } else {
                    point(px(0.), px(-delta))
                }),
                ..Default::default()
            });
            draw(cx);
            let before = visible();
            assert_eq!(before.indices.start, 1);
            list.inserted.set(true);
            draw(cx);
            assert_eq!(visible().offset, before.offset + 40.);
            assert_eq!(visible().indices.start, 2);
            list.inserted.set(false);
            draw(cx);
            assert_eq!(visible(), before);
        }
    }
}
