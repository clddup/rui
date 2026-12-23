//! Optional Rui components, built as lightweight GPUI Kit-style adapters.
//! Import from this crate's root; source categories and generated templates
//! remain private implementation details.
mod actions;
mod arrow;
use arrow::Arrow;
mod choice;
mod data;
pub use data::{
    Row, Rows, Table, VirtualList, tree as Tree,
    tree::{TreeNode, TreeNodes},
};
pub use jiff::civil::Date;
mod feedback;
mod forms;
pub mod icon;
pub use icon as Icon;
mod layout;
pub use layout::{separator as Separator, split_pane as SplitPane};
mod navigation;
mod overlay;
mod theme;

pub use overlay::{ContextMenu, Dialog, DropdownMenu, Popover, Select, Tooltip};

mod templates {
    rui::components!();
}

pub use actions::ButtonVariant;
pub use choice::Choice;
pub use feedback::{
    loading as Loading, progress as Progress, skeleton as Skeleton, toast as Toast,
};
pub use forms::{
    checkbox as Checkbox, combobox as Combobox, number_input as NumberInput,
    radio_group as RadioGroup, slider as Slider, switch as Switch,
};
pub use navigation::{breadcrumb as Breadcrumb, pagination as Pagination, tabs as Tabs};
pub use overlay::date_picker as DatePicker;
pub use templates::{
    actions::Button,
    feedback::EmptyState,
    forms::{FormField, TextArea, TextField},
    layout::Panel,
};
pub use theme::{ControlSize, ControlSize as ButtonSize, Theme};

/// Original name retained for existing applications.
pub use ButtonVariant as Variant;

/// Optional test-only counters. No hooks or allocations in normal builds.
#[cfg(feature = "range-probe")]
#[doc(hidden)]
pub mod range_probe {
    use std::{cell::Cell, ops::Range};
    pub trait Source: std::fmt::Debug {
        fn count(&self) -> usize;
        fn position(&self, id: &str) -> Option<usize>;
        fn visit(&self, range: Range<usize>, f: &mut dyn FnMut(usize, &crate::Row));
    }
    #[derive(Clone, Copy, Default, Debug)]
    pub struct Stats {
        pub start: usize,
        pub end: usize,
        pub ranges: usize,
        pub measurements: usize,
        pub built: usize,
    }

    thread_local! {
        static COUNTS: Cell<Stats> = Cell::default();
    }
    pub(crate) fn record(range: &Range<usize>) {
        COUNTS.with(|counter| {
            let mut s = counter.get();
            s.built += range.len();
            if range.len() == 1 {
                s.measurements += 1;
            } else {
                s.ranges += 1;
                s.start = range.start;
                s.end = range.end;
            }
            counter.set(s);
        });
    }
    pub fn take() -> Stats {
        COUNTS.with(Cell::take)
    }
}
