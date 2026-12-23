//! Controlled, fixed-height views of immutable, keyed data.
mod columns;
pub mod tree;
mod viewport;

use std::{collections::HashMap, rc::Rc};

pub use table as Table;
pub use virtual_list as VirtualList;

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

#[derive(Debug, Default)]
struct Storage {
    rows: Vec<Row>,
    by_id: HashMap<String, usize>,
}

#[derive(Debug)]
struct Order {
    source: Vec<usize>,
    position: Vec<usize>,
}

#[derive(Clone, Debug)]
struct Snapshot {
    #[cfg(feature = "range-probe")]
    probe: Option<Rc<dyn crate::range_probe::Source>>,
    storage: Rc<Storage>,
    order: Option<Rc<Order>>,
}

impl Snapshot {
    fn len(&self) -> usize {
        #[cfg(feature = "range-probe")]
        if let Some(probe) = &self.probe {
            return probe.count();
        }
        self.storage.rows.len()
    }

    fn row(&self, position: usize) -> &Row {
        let index = self.order.as_ref().map_or(position, |o| o.source[position]);
        &self.storage.rows[index]
    }

    fn position(&self, id: &str) -> Option<usize> {
        #[cfg(feature = "range-probe")]
        if let Some(probe) = &self.probe {
            return probe.position(id);
        }
        let index = *self.storage.by_id.get(id)?;
        Some(self.order.as_ref().map_or(index, |o| o.position[index]))
    }
}

/// Cheaply cloned snapshot. Build it when the data changes, not on each render.
#[derive(Clone, Debug)]
pub struct Rows(Result<Snapshot, String>);

impl Rows {
    #[cfg(feature = "range-probe")]
    #[doc(hidden)]
    pub fn probe(source: impl crate::range_probe::Source + 'static) -> Self {
        Self(Ok(Snapshot {
            probe: Some(Rc::new(source)),
            storage: Rc::default(),
            order: None,
        }))
    }

    /// Empty or duplicate IDs invalidate the whole snapshot. Both controls show
    /// the diagnostic instead of mounting rows with ambiguous identities.
    pub fn new(rows: impl IntoIterator<Item = Row>) -> Self {
        let mut data = Storage::default();
        for row in rows {
            if row.id.is_empty() {
                return Self(Err("Rui: empty row ID".into()));
            }
            if data.by_id.insert(row.id.clone(), data.rows.len()).is_some() {
                return Self(Err(format!("Rui: duplicate row ID {:?}", row.id)));
            }
            data.rows.push(row);
        }
        Self(Ok(Snapshot {
            #[cfg(feature = "range-probe")]
            probe: None,
            storage: Rc::new(data),
            order: None,
        }))
    }

    /// Stable sort relative to this view. The returned view shares all rows and
    /// the ID index, allocating only display order and its inverse. Invalid
    /// snapshots keep their original diagnostic without calling `compare`.
    pub fn sorted_by(&self, mut compare: impl FnMut(&Row, &Row) -> std::cmp::Ordering) -> Self {
        let Ok(data) = &self.0 else {
            return self.clone();
        };
        #[cfg(feature = "range-probe")]
        assert!(data.probe.is_none(), "probe data is sorted by its owner");
        let rows = &data.storage.rows;
        let mut source = match &data.order {
            None => (0..rows.len()).collect(),
            Some(order) => order.source.clone(),
        };
        source.sort_by(|&a, &b| compare(&rows[a], &rows[b]));
        let mut position = vec![0; source.len()];
        for (display, &index) in source.iter().enumerate() {
            position[index] = display;
        }
        Self(Ok(Snapshot {
            #[cfg(feature = "range-probe")]
            probe: None,
            storage: data.storage.clone(),
            order: Some(Rc::new(Order { source, position })),
        }))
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
