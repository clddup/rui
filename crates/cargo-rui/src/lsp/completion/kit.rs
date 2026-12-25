//! Static interfaces from the same checkout as the CLI. Never load a Kit
//! binary or follow a user's SDK path. Parse only the requested declaration;
//! source spans are short-lived (the LSP resets them after every message).
use super::Document;
use syn::Item;

// Only the CLI carries this index. Never render SVG from a request or an asset path.
macro_rules! catalog {
    ($($key:literal => $svg:literal,)*) => {
        pub(super) static ICONS: &[(&str, &[u8])] = &[$(($key, $svg)),*];
    };
}
include!("../../../../rui-kit/src/lucide.rs");

pub(super) fn icon(name: &str) -> Option<&'static [u8]> {
    let index = ICONS.binary_search_by_key(&name, |(key, _)| *key).ok()?;
    Some(ICONS[index].1)
}

pub(super) fn preview(name: &str) -> Option<serde_json::Value> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use resvg::{tiny_skia, usvg};
    let tree = usvg::Tree::from_data(icon(name)?, &usvg::Options::default()).ok()?;
    let mut bitmap = tiny_skia::Pixmap::new(48, 48)?;
    bitmap.fill(tiny_skia::Color::WHITE);
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(2., 2.),
        &mut bitmap.as_mut(),
    );
    let png = STANDARD.encode(bitmap.encode_png().ok()?);
    let value = format!("![{name}](data:image/png;base64,{png})\n\n`<Icon name=\"{name}\" />`");
    Some(serde_json::json!({"kind":"markdown", "value":value}))
}

#[test]
fn catalog_is_sorted_and_preview_is_closed_to_external_inputs() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    assert!(ICONS.windows(2).all(|pair| pair[0].0 < pair[1].0));
    let doc = preview("rui:search").unwrap();
    let encoded = doc["value"]
        .as_str()
        .unwrap()
        .split_once("data:image/png;base64,")
        .unwrap()
        .1
        .split_once(')')
        .unwrap()
        .0;
    let png = STANDARD.decode(encoded).unwrap();
    let bitmap = resvg::tiny_skia::Pixmap::decode_png(&png).unwrap();
    assert_eq!((bitmap.width(), bitmap.height()), (48, 48));
    assert!(bitmap.pixels().iter().any(|pixel| pixel.red() < 100));
    assert!(bitmap.pixels().iter().any(|pixel| pixel.red() == 255));
    assert!(preview("../../logo.svg").is_none());
}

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
    Table => "data/Table.rui";
    VirtualList => "data/mod.rs", "virtual_list";
    Tree => "data/Tree.rui";
    EmptyState => "feedback/EmptyState.rui";
    Label => "feedback/Label.rui";
    Loading => "feedback/Loading.rui";
    Progress => "feedback/Progress.rui";
    Skeleton => "feedback/Skeleton.rui";
    Toast => "feedback/Toast.rui";
    Checkbox => "forms/Checkbox.rui";
    ColorPicker => "forms/ColorPicker.rui";
    Combobox => "forms/Combobox.rui";
    FormField => "forms/FormField.rui";
    NumberInput => "forms/NumberInput.rui";
    SearchField => "forms/SearchField.rui";
    RadioGroup => "forms/RadioGroup.rui";
    Slider => "forms/Slider.rui";
    Switch => "forms/Switch.rui";
    TextArea => "forms/TextArea.rui";
    TextField => "forms/TextField.rui";
    Icon => "../../rui/src/icon.rs";
    Accordion => "layout/Accordion.rui";
    AccordionItem => "layout/AccordionItem.rui";
    Panel => "layout/Panel.rui";
    Separator => "layout/Separator.rui";
    SplitPane => "layout/SplitPane.rui";
    Breadcrumb => "navigation/Breadcrumb.rui";
    Pagination => "navigation/Pagination.rui";
    Tabs => "navigation/Tabs.rui";
    ContextMenu => "overlay/ContextMenu.rui";
    DatePicker => "overlay/DatePicker.rui";
    Dialog => "overlay/Dialog.rui";
    Drawer => "overlay/Dialog.rui";
    DropdownMenu => "overlay/DropdownMenu.rui";
    Popover => "overlay/Popover.rui";
    Select => "overlay/Select.rui";
    Tooltip => "overlay/Tooltip.rui";
}

pub(super) fn interface(name: &str) -> Option<(Document, Vec<Item>, bool)> {
    let &(_, path, module, text) = ENTRIES.iter().find(|entry| entry.0 == name)?;
    declarations(
        if name == "Drawer" { "Dialog" } else { name },
        path,
        module,
        text,
    )
}

macro_rules! primitives {
    ($($name:ident => $file:literal $(, $module:literal)?;)*) => {
        const PRIMITIVES:&[(&str,&str,&str)] = &[$((
            stringify!($name), concat!($($module)?),
            include_str!(concat!("../../../../rui/src/primitives/", $file)),
        ),)*];
    };
}
primitives! {
    Floating => "overlay.rs", "floating";
    Layer => "layer.rs";
    Scroll => "scroll.rs";
    Dwell => "overlay.rs", "dwell";
    Surface => "surface.rs";
    Readable => "surface.rs", "readable";
    Tween => "surface.rs", "tween";
    TextEditor => "editor.rs", "field";
    Modal => "modal.rs", "layer";
    Region => "region.rs";
    Popover => "overlay.rs", "popover";
    Portal => "overlay.rs", "portal";
    Outlet => "../primitives.rs", "outlet";
}

pub(super) fn nested(
    package: &str,
    parent: &str,
    name: &str,
) -> Option<(Document, Vec<Item>, bool)> {
    match (package, parent, name) {
        ("rui-kit", "VirtualList", "Projected") => declarations(
            name,
            "projected.rs",
            "",
            include_str!("../../../../rui-kit/src/data/projected.rs"),
        ),
        (_, "primitives", _) => primitive(package, name),
        _ => None,
    }
}

fn primitive(package: &str, name: &str) -> Option<(Document, Vec<Item>, bool)> {
    let (module, text) = match (package, name) {
        ("rui-kit", "TreeViewport") => {
            return declarations(
                name,
                "TreeViewport.rui",
                "",
                include_str!("../../../../rui-kit/src/compat/TreeViewport.rui"),
            );
        }
        ("rui-kit", "TableViewport") => {
            return declarations(
                name,
                "TableViewport.rui",
                "",
                include_str!("../../../../rui-kit/src/compat/TableViewport.rui"),
            );
        }
        ("rui", _) => {
            let &(_, module, text) = PRIMITIVES.iter().find(|entry| entry.0 == name)?;
            (module, text)
        }
        _ => return None,
    };
    declarations(name, "primitive.rs", module, text)
}

fn declarations(
    name: &str,
    path: &str,
    module: &str,
    text: &str,
) -> Option<(Document, Vec<Item>, bool)> {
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

#[test]
fn primitive_interfaces_resolve_only_from_their_own_catalog() {
    for &(name, ..) in PRIMITIVES {
        let (_, items, native) = primitive("rui", name).unwrap();
        assert!(primitive("rui-kit", name).is_none());
        assert!(native);
        assert!(
            items
                .iter()
                .any(|i| matches!(i,Item::Struct(s) if s.ident=="Props"))
        );
    }
    assert!(primitive("rui", "Dialog").is_none());
    assert!(primitive("rui", "TreeViewport").is_none());
    assert!(interface("TextEditor").is_none());
    assert!(nested("rui-kit", "VirtualList", "Projected").is_some());
    assert!(nested("rui-kit", "primitives", "Projected").is_none());
    assert!(nested("rui", "VirtualList", "Projected").is_none());
    assert!(interface("Projected").is_none());
}
