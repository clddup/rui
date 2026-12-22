//! Optional Rui components, built as lightweight GPUI Kit-style adapters.
//! Import from this crate's root; source categories and generated templates
//! remain private implementation details.
mod actions;
mod choice;
mod data;
pub use data::{Row, Rows, Table, VirtualList};
mod feedback;
mod forms;
pub mod icon;
pub use icon as Icon;
mod navigation;
mod overlay;
mod theme;

pub use overlay::{Dialog, Select};

mod templates {
    rui::components!();
}

pub use actions::ButtonVariant;
pub use choice::Choice;
pub use feedback::progress as Progress;
pub use forms::{checkbox as Checkbox, radio_group as RadioGroup, switch as Switch};
pub use navigation::tabs as Tabs;
pub use templates::{
    actions::Button,
    feedback::EmptyState,
    forms::{FormField, TextArea, TextField},
    layout::Panel,
};
pub use theme::{ControlSize, ControlSize as ButtonSize, Theme};

/// Original name retained for existing applications.
pub use ButtonVariant as Variant;
