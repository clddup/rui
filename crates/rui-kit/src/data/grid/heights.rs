//! Sparse, explicit heights. No per-row allocation for unmodified rows.
use super::super::{IdIndex, Order};
use super::{Band, Frame, ROW_HEIGHT, Snapshot, View};
use rui::native::gpui::{ScrollHandle, canvas, div, point, prelude::*, px};
use std::{
    collections::BTreeMap,
    rc::{Rc, Weak},
};

type Overrides = BTreeMap<String, f32>;

/// Immutable height overrides, in logical pixels. Clone to reuse layout.
#[derive(Clone, Default)]
pub struct RowHeights(Option<Rc<Overrides>>);

impl RowHeights {
    /// Last value per ID wins. Nonfinite values restore the default;
    /// finite values are clamped to 32..=4096. Absent rows are ignored.
    pub fn new(entries: impl IntoIterator<Item = (impl Into<String>, f32)>) -> Self {
        let mut map = Overrides::new();
        for (id, h) in entries {
            let id = id.into();
            if h.is_finite() && h > ROW_HEIGHT {
                map.insert(id, h.min(4096.));
            } else {
                map.remove(&id);
            }
        }
        Self((!map.is_empty()).then(|| Rc::new(map)))
    }

    pub(super) fn resolve(
        &self,
        data: &Snapshot,
        cache: &mut Option<Rc<Layout>>,
    ) -> Option<Rc<Layout>> {
        let Some(map) = &self.0 else {
            *cache = None;
            return None;
        };
        // Replacing a cell keeps the ID index. Changing the order alone
        // invalidates positions. Weak identities never pin old row pages.
        let ids = Rc::downgrade(&data.storage.by_id);
        let order = data.order.as_ref().map(Rc::downgrade).unwrap_or_default();
        let config = Rc::downgrade(map);
        if !cache.as_ref().is_some_and(|l| {
            l.ids.ptr_eq(&ids) && l.order.ptr_eq(&order) && l.config.ptr_eq(&config)
        }) {
            let mut entries: Vec<_> = map
                .iter()
                .filter_map(|(id, h)| {
                    Some(Stretch {
                        index: data.position(id)?,
                        extra: f64::from(h - ROW_HEIGHT),
                    })
                })
                .collect();
            entries.sort_unstable_by_key(|s| s.index);
            let mut total = 0.;
            for s in &mut entries {
                total += s.extra;
                s.extra = total;
            }
            *cache = Some(Rc::new(Layout {
                ids,
                order,
                config,
                entries,
                count: data.len(),
            }));
        }
        cache.as_ref().filter(|l| !l.entries.is_empty()).cloned()
    }
}

struct Stretch {
    index: usize,
    // Cumulative additional height through this row (inclusive).
    extra: f64,
}

pub(super) struct Layout {
    ids: Weak<IdIndex>,
    order: Weak<Order>,
    config: Weak<Overrides>,
    entries: Vec<Stretch>,
    count: usize,
}

const STEP: f64 = ROW_HEIGHT as f64;

impl Layout {
    fn extra_before(&self, n: usize) -> f64 {
        self.entries[..n].last().map_or(0., |s| s.extra)
    }

    fn top(&self, row: usize) -> f64 {
        let n = self.entries.partition_point(|s| s.index < row);
        row as f64 * STEP + self.extra_before(n)
    }

    fn height(&self, row: usize) -> f32 {
        (self.top(row + 1) - self.top(row)) as f32
    }

    // First row whose bottom is strictly past y, or count at the end.
    fn at(&self, y: f64) -> usize {
        let n = self
            .entries
            .partition_point(|s| (s.index + 1) as f64 * STEP + s.extra <= y);
        let regular = ((y - self.extra_before(n)) / STEP) as usize;
        regular.min(self.entries.get(n).map_or(self.count, |s| s.index))
    }

    pub(super) fn page(&self, row: usize, delta: f32) -> usize {
        let next = self.at(self.top(row) + f64::from(delta));
        if delta > 0. {
            next.max(row + 1).min(self.count - 1)
        } else {
            next.min(row.saturating_sub(1))
        }
    }

    pub(super) fn reveal(
        &self,
        scroll: &ScrollHandle,
        row: usize,
        viewport: f32,
        reason: super::Reveal,
    ) {
        let top = px(self.top(row) as f32);
        let height = self.height(row);
        let bottom = top + px(height);
        let mut offset = scroll.offset();
        if height > viewport {
            if matches!(reason, super::Reveal::KeepVisible)
                && bottom > -offset.y
                && top < px(viewport) - offset.y
            {
                return;
            }
            offset.y = -top - px((height - viewport) / 2.);
        } else {
            offset.y = offset.y.max(-top).min(px(viewport) - bottom);
        }
        scroll.set_offset(offset);
    }

    pub(super) fn body(
        self: &Rc<Self>,
        frame: Rc<Frame>,
        band: Band,
        scroll: ScrollHandle,
    ) -> View {
        let layout = self.clone();
        let viewport = frame.height;
        let content = canvas(
            move |bounds, w, cx| {
                let clip = w.content_mask().bounds;
                let edge = |i| w.pixel_snap_f64(layout.top(i));
                let first = f64::from(f32::from(clip.top() - bounds.top()));
                let mut start = layout.at(first);
                // Snap absolute edges, not individual heights: repeated
                // fractional rows must not accumulate gaps or drift.
                if start > 0 && edge(start) > first {
                    start -= 1;
                } else if start < layout.count && edge(start + 1) <= first {
                    start += 1;
                }
                let bottom = f64::from(f32::from(clip.bottom() - bounds.top()));
                let mut end = start;
                while end < layout.count && edge(end) < bottom {
                    end += 1;
                }
                let top = edge(start);
                let origin = point(bounds.left(), bounds.top() + px(top as f32));
                let mut size = bounds.size;
                size.height = px((edge(end) - top) as f32);
                let focused = frame.state.read(cx).focus.is_focused(w);
                let mut items = div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .children((start..end).map(|i| {
                        let h = px((edge(i + 1) - edge(i)) as f32);
                        frame.item(i, &band, Some(h), focused, cx)
                    }))
                    .into_any_element();
                items.prepaint_as_root(origin, size.into(), w, cx);
                items
            },
            |_, mut items, w, cx| items.paint(w, cx),
        )
        .w_full()
        .h(px(self.top(self.count) as f32))
        .flex_shrink_0();
        div()
            .id("body")
            .w_full()
            .h(px(viewport))
            .flex_shrink_0()
            .overflow_y_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&scroll)
            .child(content)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Row, Rows};

    #[test]
    fn sparse_offsets_match_dense_heights_at_fractional_edges() {
        let data = Rows::new((0..200).map(|i| Row::new(i.to_string(), ["x"])))
            .0
            .unwrap();
        let mut heights = [32.; 200];
        let mut config = vec![("999".to_string(), 80.)];
        for (i, h) in heights.iter_mut().enumerate() {
            if i % 5 < 2 {
                *h = 32.25 + (i % 37) as f32;
                config.push((i.to_string(), *h));
            }
        }
        let layout = RowHeights::new(config).resolve(&data, &mut None).unwrap();
        let mut y = 0.;
        for (i, h) in heights.into_iter().enumerate() {
            assert_eq!(layout.top(i), y);
            assert_eq!(layout.height(i), h);
            assert_eq!(layout.at(y), i);
            y += f64::from(h);
            assert_eq!(layout.at(y - 0.001), i);
        }
        assert_eq!(layout.top(200), y);
        assert_eq!(layout.at(y), 200);
        assert_eq!(layout.at(y + 1.), 200);
        assert_eq!(layout.at(-1.), 0);
    }

    #[test]
    fn cache_reuses_only_matching_keys_order_and_config_without_retaining_rows() {
        let mut rows = Rows::new([Row::new("a", ["1"]), Row::new("b", ["2"])]);
        let h = RowHeights::new([("a", 5000.), ("b", 60.), ("b", f32::NAN)]);
        let mut cache = None;
        let data = rows.0.as_ref().unwrap();
        let page = Rc::downgrade(&data.storage.pages[0]);
        let layout = h.resolve(data, &mut cache).unwrap();
        assert_eq!(layout.height(0), 4096.);
        assert_eq!(layout.height(1), 32.);
        let previous = rows.clone();
        rows.replace(Row::new("a", ["changed"])).unwrap();
        drop(previous);
        assert!(page.upgrade().is_none());
        let same = h
            .clone()
            .resolve(rows.0.as_ref().unwrap(), &mut cache)
            .unwrap();
        assert!(Rc::ptr_eq(&layout, &same));
        let reversed = rows.sorted_by(|a, b| b.id.cmp(&a.id));
        let sorted = h.resolve(reversed.0.as_ref().unwrap(), &mut cache).unwrap();
        assert_eq!(sorted.height(1), 4096.);
        let next = RowHeights::new([("a", 48.)]);
        assert_eq!(
            next.resolve(reversed.0.as_ref().unwrap(), &mut cache)
                .unwrap()
                .height(1),
            48.
        );
        let absent = Rows::new([Row::new("x", ["3"])]);
        assert!(
            next.resolve(absent.0.as_ref().unwrap(), &mut cache)
                .is_none()
        );
        let empty = RowHeights::new([("a", 64.), ("a", 32.), ("b", f32::INFINITY)]);
        assert!(
            empty
                .resolve(rows.0.as_ref().unwrap(), &mut cache)
                .is_none()
        );
        assert!(cache.is_none());
    }
}
