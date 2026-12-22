//! Controlled, fixed-height views of immutable, keyed data.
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
struct Snapshot {
    rows: Vec<Row>,
    by_id: HashMap<String, usize>,
}

/// Cheaply cloned snapshot. Build it when the data changes, not on each render.
#[derive(Clone, Debug)]
pub struct Rows(Result<Rc<Snapshot>, String>);

impl Rows {
    /// Empty or duplicate IDs invalidate the whole snapshot. Both controls show
    /// the diagnostic instead of mounting rows with ambiguous identities.
    pub fn new(rows: impl IntoIterator<Item = Row>) -> Self {
        let mut data = Snapshot::default();
        for row in rows {
            if row.id.is_empty() {
                return Self(Err("Rui: empty row ID".into()));
            }
            if data.by_id.insert(row.id.clone(), data.rows.len()).is_some() {
                return Self(Err(format!("Rui: duplicate row ID {:?}", row.id)));
            }
            data.rows.push(row);
        }
        Self(Ok(Rc::new(data)))
    }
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

/// Fixed header and equal-width text columns above a scrollable body.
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
            sort: props.sort,
            on_sort: props.on_sort,
        };
        viewport::render(scope, list, Some(header))
    }
}
