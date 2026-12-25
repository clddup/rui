//! Semantics, presentation and activation on a single layout node.
use crate::{
    Appearance, Callback, Children, Styles,
    native::{Scope, View},
};
use gpui::{MouseButton, Role, Toggled, div, prelude::*, px};
use gpui_base::A11yDisabledExt as _;

#[derive(Clone, Copy, Default)]
pub enum Semantics {
    #[default]
    None,
    Group,
    Navigation,
    Heading,
    Label,
    Region,
    Alert,
    Tooltip,
    Button,
    Disclosure(bool),
    Page(bool),
    Checkbox(Option<bool>),
    Switch(bool),
    TreeItem(usize, bool, Option<bool>),
    Menu,
    MenuItem,
    ListBox,
    Option(bool),
    Grid,
    Row,
    ColumnHeader,
    Cell(bool),
    Splitter(bool, f32),
    Slider(super::Range, f64),
    Progress(Option<f32>),
    RadioGroup,
    Radio(bool),
    TabList,
    Tab(bool),
}

impl Semantics {
    pub(super) fn apply(self, node: gpui::Stateful<gpui::Div>) -> gpui::Stateful<gpui::Div> {
        use Semantics::*;
        let toggle = |v| match v {
            Some(true) => Toggled::True,
            Some(false) => Toggled::False,
            _ => Toggled::Mixed,
        };
        match self {
            None => node,
            Group => node.role(Role::Group),
            Heading => node.role(Role::Heading),
            Label => node.role(Role::Label),
            Region => node.role(Role::Region),
            Navigation => node.role(Role::Navigation),
            Tooltip => node.role(Role::Tooltip),
            Alert => node.role(Role::Alert),
            Button => node.role(Role::Button),
            Disclosure(v) => node.role(Role::Button).aria_expanded(v),
            Page(v) => node.role(Role::Button).aria_selected(v),
            Checkbox(v) => node.role(Role::CheckBox).aria_toggled(toggle(v)),
            Switch(v) => node.role(Role::Switch).aria_toggled(toggle(Some(v))),
            TreeItem(depth, selected, expanded) => node
                .role(Role::TreeItem)
                .aria_level(depth)
                .aria_selected(selected)
                .when_some(expanded, |n, open| n.aria_expanded(open)),
            Menu => node.role(Role::Menu),
            MenuItem => node.role(Role::MenuItem),
            ListBox => node.role(Role::ListBox),
            Option(selected) => node.role(Role::ListBoxOption).aria_selected(selected),
            Grid => node.role(Role::Grid),
            Row => node.role(Role::Row),
            ColumnHeader => node.role(Role::ColumnHeader),
            Cell(selected) => node.role(Role::GridCell).aria_selected(selected),
            Splitter(vertical, value) => node
                .role(Role::Splitter)
                .aria_value(format!("{value:.0} px"))
                .aria_orientation(if vertical {
                    gpui::Orientation::Vertical
                } else {
                    gpui::Orientation::Horizontal
                }),
            Slider(range, value) => node
                .role(Role::Slider)
                .aria_numeric_value(value)
                .aria_min_numeric_value(range.min)
                .aria_max_numeric_value(range.max)
                .aria_numeric_value_step(range.step)
                .aria_orientation(gpui::Orientation::Horizontal),
            Progress(v) => node
                .role(Role::ProgressIndicator)
                .aria_min_numeric_value(0.)
                .aria_max_numeric_value(100.)
                .when_some(v, |n, v| n.aria_numeric_value(v.clamp(0., 100.) as f64)),
            RadioGroup => node
                .role(Role::RadioGroup)
                .aria_orientation(gpui::Orientation::Vertical),
            Radio(v) => node.role(Role::RadioButton).aria_toggled(toggle(Some(v))),
            TabList => node
                .role(Role::TabList)
                .aria_orientation(gpui::Orientation::Horizontal),
            Tab(v) => node.role(Role::Tab).aria_selected(v),
        }
    }
}

pub use crate::native::builder_props as Props;
#[derive(typed_builder::TypedBuilder)]
#[builder(build_method(name=finish_props))]
pub struct Props {
    #[builder(default)]
    pub class: String,
    #[builder(default)]
    pub paint: Appearance,
    #[builder(default)]
    pub semantics: Semantics,
    #[builder(default)]
    pub label: String,
    #[builder(default)]
    pub description: String,
    #[builder(default)]
    pub disabled: bool,
    #[builder(default, setter(into))]
    pub focus: Option<super::Focus>,
    #[builder(default, setter(into))]
    pub on_focus_change: Option<Callback<bool>>,
    #[builder(default, setter(into))]
    pub group: Option<super::FocusGroup>,
    /// Navigation for independently authored items passed through slots.
    #[builder(default, setter(into))]
    pub navigation: Option<super::Axis>,
    #[builder(default)]
    pub navigation_item: bool,
    #[builder(default = true)]
    pub tab_stop: bool,
    #[builder(default, setter(into))]
    pub editor: Option<super::EditorHandle>,
    #[builder(default)]
    pub active: bool,
    #[builder(default, setter(into))]
    pub on_hover: Option<Callback<bool>>,
    #[builder(default)]
    pub preserve_focus: bool,
    #[builder(default, setter(into))]
    pub position: Option<(usize, usize)>,
    #[builder(default, setter(into))]
    pub on_click: Option<Callback>,
    #[builder(default)]
    pub children: Children,
}

pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
    let (node, presentation) = Styles::default()
        .dynamic(&p.class, &[])
        .apply_in(scope, 0, div());
    let node = super::focus::attach(
        scope,
        p.semantics.apply(p.paint.apply(node).id(scope.click_id(0))),
        &p,
    )
    .when(!p.label.is_empty(), |n| n.aria_label(p.label))
    .when(!p.description.is_empty(), |n| {
        n.aria_description(p.description)
    })
    .when_some(p.position, |n, (i, total)| {
        n.aria_position_in_set(i).aria_size_of_set(total)
    })
    .when(p.active, |n| n.aria_active_descendant())
    .when_some(p.on_hover.filter(|_| !p.disabled), |n, cb| {
        n.on_hover(move |v, _, cx| cb.emit(*v, cx))
    })
    .children(p.children.into_views());
    if p.disabled {
        return presentation.wrap(node.a11y_disabled(true).capture_any_mouse_down(|e, w, cx| {
            if e.button == MouseButton::Left {
                w.prevent_default();
                cx.stop_propagation();
            }
        }));
    }
    if let Some(action) = p.on_click {
        let node = node.when(p.preserve_focus, |n| {
            n.capture_any_mouse_down(|_, w, _| w.prevent_default())
        });
        return presentation.wrap(scope.paired_click(node, move |w, cx| {
            cx.stop_propagation();
            if let Some(handle) = &p.editor {
                handle.activate(w, cx, &action, true);
            } else {
                action.emit((), cx)
            }
        }));
    }
    let view = presentation.wrap(node);
    if let Some(axis) = p.navigation {
        super::focus::navigation(axis, view)
    } else {
        view
    }
}

/// A stable text leaf. Visual truncation never changes its accessible value.
pub mod readable {
    use super::*;
    pub struct Props {
        pub text: String,
    }
    pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
        if p.text.trim().is_empty() {
            return div().into_any_element();
        }
        gpui::text!(id = scope.click_id(0), p.text).into_any_element()
    }
}

/// Interpolate one scalar channel; templates own the content and the targets.
pub mod tween {
    use super::*;
    use crate::motion::{Spring, spring};
    use std::time::Duration;
    pub enum Channel {
        Left,
        Opacity,
    }
    pub struct Props {
        pub channel: Channel,
        pub value: f32,
        pub duration_ms: u64,
        pub immediate: bool,
        pub children: Children,
    }
    pub fn render(scope: &mut Scope<'_>, p: Props) -> View {
        let id = scope.motion_id(0);
        let s = Spring::new(Duration::from_millis(p.duration_ms)).with_travel(!p.immediate);
        let n = scope.with_context(|w, cx| match p.channel {
            Channel::Left => div().relative().left(spring(
                id,
                px(p.value),
                s.with_damping(0.85).with_epsilon(0.1),
                w,
                cx,
            )),
            Channel::Opacity => {
                let alpha = spring(id, p.value, s, w, cx).clamp(0., 1.);
                div()
                    .opacity(alpha)
                    .when(alpha == 0., |node| node.invisible())
            }
        });
        n.children(p.children).into_any_element()
    }
}
