//! Optional Rui templates, shared interaction primitives and specialized native adapters.
//! Import from this crate's root; source categories and generated templates
//! remain private implementation details.
#[cfg(any(windows, test))]
pub mod title_bar;
#[cfg(windows)]
pub use title_bar as TitleBar;
mod actions;
#[cfg(any(windows, test))]
use icon::Glyph;

mod data;
pub use data::{
    Row, Rows, VirtualList, grid as DataGrid,
    tree::{TreeNode, TreeNodes},
};
pub use jiff::civil::Date;

mod forms;
pub mod icon;
pub use icon as Icon;

mod overlay;
mod theme;

/// Preview compatibility until 0.5. New libraries should use VirtualList::Projected or DataGrid.
pub mod primitives {
    pub use crate::templates::compat::{TableViewport, TreeViewport};
}

pub use templates::overlay::{
    ContextMenu, DatePicker, Dialog, Drawer, DropdownMenu, Popover, Select, Tooltip,
};

mod templates {
    rui::components!();
}

pub use actions::ButtonVariant;
pub use rui::primitives::Choice;

pub use templates::{
    actions::Button,
    data::{Table, Tree},
    feedback::{EmptyState, Label, Loading, Progress, Skeleton, Toast},
    forms::{
        Checkbox, ColorPicker, Combobox, FormField, NumberInput, RadioGroup, SearchField, Slider,
        Switch, TextArea, TextField,
    },
    layout::{Accordion, AccordionItem, Panel, Separator, SplitPane},
    navigation::{Breadcrumb, Pagination, Tabs},
};
pub use theme::{ContrastIssue, ControlMetrics, ControlSize, ControlSize as ButtonSize, Theme};

/// Original name retained for existing applications.
pub use ButtonVariant as Variant;
