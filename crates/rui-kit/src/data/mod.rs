//! Controlled views of immutable, keyed data.
mod columns;
pub mod grid;
#[cfg(test)]
mod rows_tests;
pub mod tree;
mod viewport;

use hashbrown::{HashTable, hash_table::Entry};
use rui::native::{
    Scope,
    gpui::{App, FocusHandle, Window},
};
use std::{
    hash::{BuildHasher, RandomState},
    rc::Rc,
};

pub use table as Table;
pub use virtual_list as VirtualList;

// A focus owner removed from GPUI's dispatch tree cannot bubble Escape to
// an enclosing dialog. Release it before dropping the old keyboard handlers.
fn release_focus(w: &mut Window, cx: &mut App) {
    if let Some(host) = gpui_base::active_focus_trap(w, cx) {
        host.focus(w, cx);
    } else {
        w.blur(cx);
    }
}

// Tree, Table and VirtualList reserve sites 0/1 for retained rows and sizing.
fn data_focus(scope: &mut Scope<'_>, disabled: bool) -> FocusHandle {
    let (_, focus) = scope.native_slot(2, |_, cx| cx.focus_handle().tab_stop(true), |f| f.clone());
    if disabled {
        scope.with_context(|w, cx| {
            // Includes a focused sort header or resize handle.
            if focus.is_focused(w) || focus.contains_focused(w, cx) {
                release_focus(w, cx);
            }
        });
    }
    focus
}

// Replayed rows retain only the mount's weak identity. Resolve the current
// handler at activation, never again after the handler queues work.
fn route_change<T: 'static>(
    owner: rui::native::gpui::WeakEntity<T>,
    handler: fn(&T) -> Option<&rui::Callback<String>>,
) -> rui::Callback<String> {
    rui::native::callback(move |id, cx| {
        if let Some(owner) = owner.upgrade()
            && let Some(callback) = handler(owner.read(cx)).cloned()
        {
            callback.emit(id, cx);
        }
    })
}

#[test]
fn replay_routes_at_activation_not_at_delivery_or_after_remount() {
    use rui::native::gpui::{AppContext, TestAppContext};
    use std::cell::RefCell;

    let app = TestAppContext::single();
    let events = Rc::new(RefCell::new(Vec::new()));
    let target = |revision| {
        let events = events.clone();
        rui::native::callback(move |id: String, cx| {
            let events = events.clone();
            cx.defer(move |_| events.borrow_mut().push((revision, id)));
        })
    };
    let replay = app.update(|cx| {
        let owner = cx.new(|_| Some(target(1)));
        let replay = route_change(owner.downgrade(), Option::as_ref);
        owner.update(cx, |handler, _| *handler = None);
        replay.emit("disabled".into(), cx);
        owner.update(cx, |handler, _| *handler = Some(target(2)));
        replay.emit("same-key".into(), cx);
        owner.update(cx, |handler, _| *handler = Some(target(3)));
        drop(owner);
        replay
    });
    // GPUI releases the mount at the end of the effect cycle, not drop(owner).
    app.update(|cx| {
        let _remount = cx.new(|_| target(4));
        replay.emit("same-key".into(), cx);
    });
    assert_eq!(*events.borrow(), [(2, "same-key".to_owned())]);
}

/// One business key and its display cells. Keys must be unique within a snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: String,
    pub cells: Vec<String>,
}

impl Row {
    pub fn new(id: impl Into<String>, cells: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            id: id.into(),
            cells: cells.into_iter().map(Into::into).collect(),
        }
    }
}

// Group row handles, not their strings: editing one large cell must not
// duplicate a neighbouring row's data when a viewport still holds the page.
const PAGE: usize = 256;
type RowPage = Vec<Rc<Row>>;

fn row_at(pages: &[Rc<RowPage>], index: usize) -> &Row {
    &pages[index / PAGE][index % PAGE]
}

// The ID lives in the row, never in the index. Every snapshot sharing this
// index has the same ID at each source offset, including after replace().
#[derive(Debug)]
struct IdIndex {
    hashes: RandomState,
    offsets: HashTable<usize>,
}

#[derive(Clone, Debug)]
struct Storage {
    pages: Vec<Rc<RowPage>>,
    by_id: Rc<IdIndex>,
}

impl Storage {
    fn row(&self, index: usize) -> &Row {
        row_at(&self.pages, index)
    }

    fn index(&self, id: &str) -> Option<usize> {
        self.by_id
            .offsets
            .find(self.by_id.hashes.hash_one(id), |&i| self.row(i).id == id)
            .copied()
    }
}

#[derive(Debug)]
struct Order {
    source: Vec<usize>,
    position: Vec<usize>,
}

#[derive(Clone, Debug)]
struct Snapshot {
    storage: Rc<Storage>,
    order: Option<Rc<Order>>,
}

impl Snapshot {
    // Both layers are immutable. Sorting can change the display order without
    // replacing any rows, so storage identity alone isn't sufficient.
    fn same_view(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.storage, &other.storage)
            && match (&self.order, &other.order) {
                (None, None) => true,
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                _ => false,
            }
    }

    fn len(&self) -> usize {
        self.storage.by_id.offsets.len()
    }

    fn row(&self, position: usize) -> &Row {
        let index = self.order.as_ref().map_or(position, |o| o.source[position]);
        self.storage.row(index)
    }

    fn position(&self, id: &str) -> Option<usize> {
        let index = self.storage.index(id)?;
        Some(self.order.as_ref().map_or(index, |o| o.position[index]))
    }
}

/// Cheaply cloned snapshot. Build it when the data changes, not on each render.
///
/// Equality compares snapshot and order identity, not cell contents. Clones
/// are equal; separately built snapshots are distinct, even with identical
/// rows. Invalid snapshots compare by diagnostic.
#[derive(Clone, Debug)]
pub struct Rows(Result<Snapshot, String>);

impl PartialEq for Rows {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Ok(a), Ok(b)) => a.same_view(b),
            (Err(a), Err(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Rows {}

impl Rows {
    /// Empty or duplicate IDs invalidate the whole snapshot. Both controls show
    /// the diagnostic instead of mounting rows with ambiguous identities.
    pub fn new(rows: impl IntoIterator<Item = Row>) -> Self {
        let rows = rows.into_iter();
        // Bounded even for repeat() and other potentially infinite sources.
        let reserve = rows.size_hint().0.min(128 * 1024);
        let hashes = RandomState::new();
        let mut offsets = HashTable::<usize>::with_capacity(reserve);
        let mut pages = Vec::with_capacity(reserve.div_ceil(PAGE));
        for (index, row) in rows.enumerate() {
            if row.id.is_empty() {
                return Self(Err("Rui: empty row ID".into()));
            }
            let Entry::Vacant(slot) = offsets.entry(
                hashes.hash_one(row.id.as_str()),
                |&i| row_at(&pages, i).id == row.id,
                |&i| hashes.hash_one(row_at(&pages, i).id.as_str()),
            ) else {
                return Self(Err(format!("Rui: duplicate row ID {:?}", row.id)));
            };
            if index % PAGE == 0 {
                let capacity = reserve.saturating_sub(index).min(PAGE);
                pages.push(Rc::new(Vec::with_capacity(capacity)));
            }
            Rc::make_mut(&mut pages[index / PAGE]).push(Rc::new(row));
            slot.insert(index);
        }
        Self(Ok(Snapshot {
            storage: Rc::new(Storage {
                pages,
                by_id: Rc::new(IdIndex { hashes, offsets }),
            }),
            order: None,
        }))
    }

    /// Look up a row by business ID, regardless of the current display order.
    /// Returns `None` for missing IDs and invalid snapshots.
    pub fn get(&self, id: &str) -> Option<&Row> {
        let data = &self.0.as_ref().ok()?.storage;
        Some(data.row(data.index(id)?))
    }

    /// Look up a zero-based position in the **current display order**.
    /// Returns `None` for out-of-bounds positions and invalid snapshots.
    pub fn row_at(&self, position: usize) -> Option<&Row> {
        let data = self.0.as_ref().ok()?;
        (position < data.len()).then(|| data.row(position))
    }

    /// Replace an existing row by ID without changing the display order.
    /// If the edit affects sorting, call [Self::sorted_by] again explicitly.
    ///
    /// Returns `Ok(false)` for identical contents. Invalid snapshots, unknown
    /// IDs and changes to the cell count return an error without mutation.
    /// Clones retain their old data. A shared edit copies the page directory
    /// and at most one page of row handles, not the ID index or other cells.
    pub fn replace(&mut self, row: Row) -> Result<bool, String> {
        let data = self.0.as_mut().map_err(|message| message.clone())?;
        let Some(index) = data.storage.index(&row.id) else {
            return Err(format!("Rui: unknown row ID {:?}", row.id));
        };
        let old = data.storage.row(index);
        if row.cells.len() != old.cells.len() {
            return Err(format!(
                "Rui: row {:?} expected {} cells, got {}",
                row.id,
                old.cells.len(),
                row.cells.len()
            ));
        }
        if row.cells == old.cells {
            return Ok(false);
        }
        let storage = Rc::make_mut(&mut data.storage);
        let page = Rc::make_mut(&mut storage.pages[index / PAGE]);
        page[index % PAGE] = Rc::new(row);
        Ok(true)
    }

    /// Stable sort relative to this view. The returned view shares all rows and
    /// the ID index, allocating only display order and its inverse. Invalid
    /// snapshots keep their original diagnostic without calling `compare`.
    pub fn sorted_by(&self, mut compare: impl FnMut(&Row, &Row) -> std::cmp::Ordering) -> Self {
        let Ok(data) = &self.0 else {
            return self.clone();
        };
        self.sorted_by_source_index(|a, b| compare(data.storage.row(a), data.storage.row(b)))
    }

    /// Stable sort using external keys aligned with the input to [Self::new].
    /// Comparisons receive zero-based **source indices**, even after sorting or
    /// [Self::replace]. Ties retain the current display order. Use [Self::row_at]
    /// to read the result. Invalid snapshots never call the comparator.
    pub fn sorted_by_source_index(
        &self,
        mut compare: impl FnMut(usize, usize) -> std::cmp::Ordering,
    ) -> Self {
        let Ok(data) = &self.0 else {
            return self.clone();
        };
        let mut source = match &data.order {
            None => (0..data.len()).collect(),
            Some(order) => order.source.clone(),
        };
        source.sort_by(|&a, &b| compare(a, b));
        let mut position = vec![0; source.len()];
        for (display, &index) in source.iter().enumerate() {
            position[index] = display;
        }
        Self(Ok(Snapshot {
            storage: data.storage.clone(),
            order: Some(Rc::new(Order { source, position })),
        }))
    }
}

#[test]
fn external_keys_follow_source_indices_across_reordering_and_edits() {
    let base = Rows::new(["a", "b", "c", "d"].map(|id| Row::new(id, [id])));
    let reversed = base.sorted_by_source_index(|a, b| b.cmp(&a));
    let keys = [1, 0, 1, 0];
    let mut edited = reversed.clone();
    edited.replace(Row::new("b", ["changed"])).unwrap();
    for input in [reversed, edited] {
        let result = input.sorted_by_source_index(|a, b| keys[a].cmp(&keys[b]));
        let view = result.0.as_ref().unwrap();
        assert!(Rc::ptr_eq(
            &view.storage,
            &input.0.as_ref().unwrap().storage
        ));
        for (i, id) in ["d", "b", "c", "a"].into_iter().enumerate() {
            assert_eq!(view.position(id), Some(i));
            assert_eq!(result.row_at(i), input.get(id));
        }
        assert!(result.row_at(4).is_none());
    }
    for rows in [Rows::new([]), Rows::new([Row::new("", ["invalid"])])] {
        let sorted = rows.sorted_by_source_index(|_, _| unreachable!());
        assert!(sorted.row_at(0).is_none());
        assert_eq!(sorted.0.err(), rows.0.err());
    }
}

#[test]
fn stable_orders_share_rows_and_translate_selection_both_ways() {
    let base = Rows::new(["a", "b", "c", "d"].map(|id| Row::new(id, [id])));
    let reversed = base.sorted_by(|a, b| b.id.cmp(&a.id));
    let grouped = reversed.sorted_by(|a, b| (a.id != "c").cmp(&(b.id != "c")));
    let original = base.0.as_ref().unwrap();
    let sorted = grouped.0.as_ref().unwrap();
    assert!(Rc::ptr_eq(&original.storage, &sorted.storage));
    assert_eq!(original.row(0).id, "a");
    assert_eq!(reversed.0.unwrap().row(0).id, "d");
    for (i, id) in ["c", "d", "b", "a"].into_iter().enumerate() {
        assert_eq!(sorted.position(id), Some(i));
        assert_eq!(sorted.row(i).id, id);
    }
    assert_eq!(sorted.position("unknown"), None);
    let invalid = Rows::new([Row::new("a", ["1"]), Row::new("a", ["2"])]);
    let sorted = invalid.sorted_by(|_, _| unreachable!());
    assert_eq!(sorted.0.unwrap_err(), invalid.0.unwrap_err());
}

impl Default for Rows {
    fn default() -> Self {
        Self::new([])
    }
}

/// Single-column view of the first cell of each row.
pub mod virtual_list {
    use super::{Rows, viewport};
    use rui::{
        Callback,
        native::{Scope, View},
    };

    #[doc(hidden)]
    pub use rui::native::builder_props as Props;

    #[derive(Clone, rui::native::typed_builder::TypedBuilder)]
    #[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
    pub struct Props {
        pub rows: Rows,
        /// Accessible name of the list, independent of the selected row.
        #[builder(default)]
        pub label: String,
        /// Keep scrolling and external selection updates, but reject user selection.
        #[builder(default)]
        pub disabled: bool,
        pub value: String,
        pub on_change: Callback<String>,
        #[builder(default = viewport::DEFAULT_HEIGHT)]
        pub height: f32,
    }

    pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
        viewport::render(scope, props, None)
    }
}

/// Fixed header and optionally resizable text columns above a scrollable body.
pub mod table {
    use super::{Rows, viewport, virtual_list};
    use rui::{
        Callback,
        native::{Scope, View},
    };

    #[doc(hidden)]
    pub use rui::native::builder_props as Props;

    /// A single sort direction and zero-based column index in `headers`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Sort {
        Ascending(usize),
        Descending(usize),
    }

    impl Sort {
        pub fn column(self) -> usize {
            match self {
                Self::Ascending(column) | Self::Descending(column) => column,
            }
        }
    }

    #[derive(Clone, rui::native::typed_builder::TypedBuilder)]
    #[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
    pub struct Props {
        pub rows: Rows,
        /// Accessible name of the table, independent of its column headers.
        #[builder(default)]
        pub label: String,
        /// Suppress selection, header activation and resizing without resetting geometry.
        #[builder(default)]
        pub disabled: bool,
        pub headers: Vec<String>,
        #[builder(default)]
        pub resizable: bool,
        /// Only controls the indicator. The caller supplies rows in display order.
        #[builder(default, setter(into))]
        pub sort: Option<Sort>,
        /// Enables header activation. Ignoring a request leaves the table unchanged.
        #[builder(default, setter(into))]
        pub on_sort: Option<Callback<Sort>>,
        pub value: String,
        pub on_change: Callback<String>,
        #[builder(default = viewport::DEFAULT_HEIGHT)]
        pub height: f32,
    }

    pub fn render(scope: &mut Scope<'_>, props: Props) -> View {
        let list = virtual_list::Props {
            rows: props.rows,
            disabled: props.disabled,
            label: props.label,
            value: props.value,
            on_change: props.on_change,
            height: props.height,
        };
        let header = viewport::Header {
            labels: props.headers,
            resizable: props.resizable,
            sort: props.sort,
            on_sort: props.on_sort,
        };
        viewport::render(scope, list, Some(header))
    }
}
