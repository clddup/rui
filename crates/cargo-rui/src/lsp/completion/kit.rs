//! Static interfaces from the same checkout as the CLI. Never load a Kit
//! binary or follow a user's SDK path. Parse only the requested declaration;
//! source spans are short-lived (the LSP resets them after every message).
use super::Document;
use syn::Item;

// The editor indexes only the public names, never the SVG payloads.
macro_rules! catalog {
    ($($key:literal => $svg:literal,)*) => {
        pub(super) const ICONS: &[&str] = &[$($key),*];
    };
}
include!("../../../../rui-kit/src/lucide.rs");

// Explicit root exports only. Share the actual declarations, not a second
// copy of the field names, event payloads, defaults and documentation.
macro_rules! catalog {
    ($($name:ident => $path:literal $(, $module:literal)?;)*) => {
        const ENTRIES: &[(&str, &str, &str, &str)] = &[$((
            stringify!($name), $path, concat!($($module)?),
            include_str!(concat!("../../../../rui-kit/src/", $path)),
        ),)*];
    };
}

catalog! {
    Button => "actions/Button.rui";
    DataGrid => "data/grid.rs";
    Table => "data/mod.rs", "table";
    VirtualList => "data/mod.rs", "virtual_list";
    Tree => "data/tree.rs";
    EmptyState => "feedback/EmptyState.rui";
    Label => "feedback/label.rs";
    Loading => "feedback/loading.rs";
    Progress => "feedback/progress.rs";
    Skeleton => "feedback/skeleton.rs";
    Toast => "feedback/toast.rs";
    Checkbox => "forms/checkbox.rs";
    Combobox => "forms/combobox.rs";
    FormField => "forms/FormField.rui";
    NumberInput => "forms/number_input.rs";
    RadioGroup => "choice.rs";
    Slider => "forms/slider.rs";
    Switch => "forms/switch.rs";
    TextArea => "forms/TextArea.rui";
    TextField => "forms/TextField.rui";
    Icon => "../../rui/src/icon.rs";
    Accordion => "layout/accordion.rs";
    AccordionItem => "layout/accordion.rs", "item";
    Panel => "layout/Panel.rui";
    Separator => "layout/separator.rs";
    SplitPane => "layout/split_pane.rs";
    Breadcrumb => "navigation/breadcrumb.rs";
    Pagination => "navigation/pagination.rs";
    Tabs => "choice.rs";
    ContextMenu => "overlay/menu.rs";
    DatePicker => "overlay/date_picker.rs";
    Dialog => "overlay/dialog.rs";
    DropdownMenu => "overlay/menu.rs";
    Popover => "overlay/popover.rs";
    Select => "overlay/select.rs";
    Tooltip => "overlay/tooltip.rs";
}

pub(super) fn interface(name: &str) -> Option<(Document, Vec<Item>, bool)> {
    let &(_, path, module, text) = ENTRIES.iter().find(|entry| entry.0 == name)?;
    let native = path.ends_with(".rs");
    let items = if !native {
        let component = rui_syntax::parse(text).ok()?;
        rui_syntax::check_name(&component.name, name).ok()?;
        component.items
    } else {
        let items = syn::parse_file(text).ok()?.items;
        if module.is_empty() {
            items
        } else {
            items.into_iter().find_map(|item| match item {
                Item::Mod(m) if m.ident == module => Some(m.content?.1),
                _ => None,
            })?
        }
    };
    Some((Document::new(text), items, native))
}

#[test]
fn all_static_interfaces_have_a_unique_public_props_declaration() {
    let mut names = std::collections::HashSet::new();
    for &(name, ..) in ENTRIES {
        assert!(names.insert(name));
        let (_, items, _) = interface(name).unwrap_or_else(|| panic!("missing {name}"));
        let mut props = items.iter().filter_map(|item| match item {
            Item::Struct(s) if s.ident == "Props" => Some(s),
            _ => None,
        });
        let fields = props
            .next()
            .unwrap_or_else(|| panic!("missing {name}::Props"));
        assert!(super::visible(&fields.vis, false) && props.next().is_none());
        assert!(
            fields.fields.iter().any(|f| super::visible(&f.vis, false)),
            "{name}"
        );
    }
    assert!(interface("Theme").is_none());
}
