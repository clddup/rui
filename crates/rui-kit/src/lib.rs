//! Optional Rui components, built as lightweight GPUI Kit-style adapters.
//! Import from this crate's root; source categories and generated templates
//! remain private implementation details.
#[cfg(any(windows, test))]
pub mod title_bar;
#[cfg(windows)]
pub use title_bar as TitleBar;
mod actions;
mod arrow;
use arrow::Arrow;
mod choice;
mod data;
pub use data::{
    Row, Rows, Table, VirtualList, grid as DataGrid, tree as Tree,
    tree::{TreeNode, TreeNodes},
};
pub use jiff::civil::Date;
mod feedback;
mod forms;
pub mod icon;
pub use icon as Icon;
mod layout;
pub use layout::{
    accordion as Accordion, accordion::item as AccordionItem, separator as Separator,
    split_pane as SplitPane,
};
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
    label as Label, loading as Loading, progress as Progress, skeleton as Skeleton, toast as Toast,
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
pub use theme::{ContrastIssue, ControlMetrics, ControlSize, ControlSize as ButtonSize, Theme};

/// Original name retained for existing applications.
pub use ButtonVariant as Variant;
