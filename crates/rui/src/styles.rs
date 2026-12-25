use crate::{
    motion::{Plan, Presentation},
    native::Scope,
    style,
};
use gpui::{BoxShadow, Div, prelude::*, px, rgb};
use rui_style::{Declaration, InlineProperty, Paint};
use std::borrow::Cow;

type Transform = fn(Div) -> Div;

pub enum Utility {
    Alias(&'static [Declaration]),
    Native(Transform),
}

/// Sorted by name at compile time, not mutated or registered at startup.
pub type Utilities = &'static [(&'static str, Utility)];

#[derive(Clone, Copy)]
pub enum Rule {
    Builtin(Declaration),
    // Unlike a native utility, compiled setters cannot install event handlers.
    Styled(fn(style::BorrowedStyle<'_>)),
    Native(Transform),
}

/// Numeric values in `style={{ ... }}` are logical pixels, not scale indices.
pub trait Pixels {
    fn pixels(self) -> f32;
}

macro_rules! numeric_pixels {
    ($($t:ty),*) => { $(impl Pixels for $t {
        fn pixels(self) -> f32 { self as f32 }
    })* };
}
numeric_pixels!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64
);

/// Preserve source order, including interactions between native and built-in rules.
#[derive(Default)]
pub struct Styles(Cow<'static, [Rule]>, Vec<Origin>);

// One entry per dynamic expression, not per utility declaration. A state
// conflict may only become known after all native transforms are collected.
struct Origin {
    start: usize,
    path: &'static str,
    line: usize,
    column: usize,
}

#[derive(Default)]
struct Colors {
    background: Option<u32>,
    text: Option<u32>,
    border: Option<u32>,
    opacity: Option<f32>,
}

impl Colors {
    fn set(&mut self, paint: Paint) {
        match paint {
            Paint::Background(n) => self.background = Some(n),
            Paint::TextColor(n) => self.text = Some(n),
            Paint::BorderColor(n) => self.border = Some(n),
            Paint::Opacity(n) => self.opacity = Some(n),
        }
    }

    fn apply<T: Styled>(self, mut node: T) -> T {
        if let Some(n) = self.background {
            node = node.bg(rgb(n));
        }
        if let Some(n) = self.text {
            node = node.text_color(rgb(n));
        }
        if let Some(n) = self.border {
            node = node.border_color(rgb(n));
        }
        if let Some(n) = self.opacity {
            node = node.opacity(n);
        }
        node
    }
}

#[derive(Default)]
pub(crate) struct ButtonStyles {
    hover: Colors,
    active: Colors,
    focus: Colors,
    disabled: Colors,
    hovered: Option<std::rc::Rc<std::cell::Cell<bool>>>,
    animated_opacity: bool,
}

impl ButtonStyles {
    // Only transfer hover channels with known endpoints into the animated
    // base style. Inherited colors, focus and press stay native refinements.
    fn prepare(&mut self, scope: &mut Scope<'_>, node: &mut Div, plan: &Plan, disabled: bool) {
        let mut targets = Colors::default();
        let style = node.style();
        if plan.colors() {
            if style
                .background
                .as_ref()
                .and_then(|f| f.color())
                .and_then(|bg| bg.as_solid())
                .is_some()
            {
                targets.background = self.hover.background.take();
            }
            if style.border_color.is_some() {
                targets.border = self.hover.border.take();
            }
            if style.text.color.is_some() {
                targets.text = self.hover.text.take();
            }
        }
        if plan.opacity() {
            self.animated_opacity = true;
            targets.opacity = Some(
                self.hover
                    .opacity
                    .take()
                    .unwrap_or(style.opacity.unwrap_or(1.) * 0.92),
            );
        }
        let animated = targets.background.is_some()
            || targets.border.is_some()
            || targets.text.is_some()
            || targets.opacity.is_some();
        self.hovered = scope.button_hover(animated);
        if !disabled && self.hovered.as_ref().is_some_and(|v| v.get()) {
            *style = targets.apply(std::mem::take(style));
        }
    }

    pub(crate) fn install(
        self,
        scope: &mut Scope<'_>,
        mut node: gpui::Stateful<Div>,
        disabled: bool,
    ) -> gpui::Stateful<Div> {
        if let Some(hovered) = self.hovered {
            // Only capture the owning view during render. A disabled button still
            // tracks the pointer for re-enable, but its paint cannot depend on it.
            let owner = scope.with_context(|window, _| window.current_view());
            node = node.on_hover(move |inside, _, cx| {
                let changed = hovered.replace(*inside) != *inside;
                if changed && !disabled {
                    cx.notify(owner);
                }
            });
        }
        let opacity = node.style().opacity.unwrap_or(1.);
        if disabled {
            return self
                .disabled
                .apply(node.cursor_not_allowed().opacity(opacity * 0.55));
        }
        // GPUI owns press and keyboard modality. Install each refinement once;
        // the focus ring doesn't consume space or depend on the border width.
        node.focus_visible(|style| {
            self.focus.apply(style.shadow(vec![
                BoxShadow::new(px(0.), px(0.), rgb(0x3478ed).into()).spread_radius(px(2.)).inset(),
            ]))
        })
        .hover(|style| {
            self.hover.apply(if self.animated_opacity {
                style
            } else {
                style.opacity(opacity * 0.92)
            })
        })
        .active(|style| self.active.apply(style.opacity(opacity * 0.8)))
    }
}

impl Styles {
    pub(crate) fn has_native_transform(&self) -> bool {
        self.0.iter().any(|rule| matches!(rule, Rule::Native(_)))
    }

    /// Generated static plans share their rules across renders until a caller appends.
    #[doc(hidden)]
    pub fn from_static(rules: &'static [Rule]) -> Self {
        Self(Cow::Borrowed(rules), Vec::new())
    }

    pub fn extend(mut self, rules: &[Declaration]) -> Self {
        self.0
            .to_mut()
            .extend(rules.iter().copied().map(Rule::Builtin));
        self
    }

    pub fn native(mut self, transform: Transform) -> Self {
        self.0.to_mut().push(Rule::Native(transform));
        self
    }

    #[doc(hidden)]
    pub fn at(mut self, path: &'static str, line: usize, column: usize) -> Self {
        self.1.push(Origin {
            start: self.0.len(),
            path,
            line,
            column,
        });
        self
    }

    fn origin(&self, index: usize) -> Option<&Origin> {
        self.1.iter().rev().find(|source| source.start <= index)
    }

    fn warn(&self, index: usize, error: &str) {
        if let Some(Origin {
            path, line, column, ..
        }) = self.origin(index)
        {
            eprintln!("Rui: {path}:{line}:{column}: {error}");
        } else {
            eprintln!("Rui: {error}");
        }
    }

    pub fn dynamic(mut self, classes: &(impl AsRef<str> + ?Sized), utilities: Utilities) -> Self {
        for token in classes.as_ref().split_whitespace() {
            match utilities.binary_search_by_key(&token, |(name, _)| *name) {
                Ok(i) => match utilities[i].1 {
                    Utility::Alias(rules) => self = self.extend(rules),
                    Utility::Native(transform) => self = self.native(transform),
                },
                Err(_) => self.push(rui_style::parse(token)),
            }
        }
        self
    }

    pub fn inline(mut self, property: InlineProperty, value: impl Pixels) -> Self {
        self.push(property.declaration(value.pixels()));
        self
    }

    pub fn inline_color(mut self, property: rui_style::InlineColor, rgb: u32) -> Self {
        self.push(property.declaration(rgb));
        self
    }

    fn push(&mut self, rule: Result<Declaration, String>) {
        match rule {
            Ok(rule) => self.0.to_mut().push(Rule::Builtin(rule)),
            Err(error) => self.warn(self.0.len(), &error),
        }
    }

    /// Static layout only. Use `apply_in` for translations or animations.
    pub fn apply(self, element: Div) -> Div {
        if let Some(i) = self
            .0
            .iter()
            .position(|r| matches!(r, Rule::Builtin(Declaration::Motion(_))))
        {
            self.warn(i, "motion requires Styles::apply_in and Presentation::wrap");
        }
        self.resolve(element, None).0
    }

    /// Resolve once per render. Use a distinct local site for each styled node.
    pub fn apply_in(self, scope: &mut Scope<'_>, site: usize, element: Div) -> (Div, Presentation) {
        let (node, plan) = self.resolve(element, None);
        plan.sample(scope, site, node)
    }

    pub(crate) fn button_in(
        self,
        scope: &mut Scope<'_>,
        clickable: bool,
        disabled: bool,
    ) -> (Div, Option<ButtonStyles>, Presentation) {
        let (mut node, mut states, plan) = self.button(gpui::div(), clickable);
        if let Some(s) = &mut states
            && (clickable || disabled)
        {
            s.prepare(scope, &mut node, &plan, disabled);
        } else {
            // A native transform owns the listener; do not install a second one.
            scope.button_hover(false);
        }
        let (node, presentation) = plan.sample(scope, 0, node);
        (node, states, presentation)
    }

    fn button(self, node: Div, clickable: bool) -> (Div, Option<ButtonStyles>, Plan) {
        // Native transforms can already install GPUI hover/focus handlers.
        // Their presence anywhere in a dynamic plan opts out of our defaults.
        if self.has_native_transform() {
            let (node, plan) = self.resolve(node, None);
            return (node, None, plan);
        }
        let mut states = ButtonStyles::default();
        let node = if clickable {
            node.cursor_pointer()
        } else {
            node
        };
        let (node, plan) = self.resolve(node, Some(&mut states));
        (node, Some(states), plan)
    }

    fn resolve(self, mut element: Div, mut states: Option<&mut ButtonStyles>) -> (Div, Plan) {
        let mut plan = Plan::default();
        use Declaration::*;
        for (index, rule) in self.0.iter().enumerate() {
            match *rule {
                Rule::Styled(apply) => apply(style::BorrowedStyle(element.style())),
                Rule::Native(transform) => element = transform(element),
                Rule::Builtin(decl) => match (decl, states.as_deref_mut()) {
                    (Motion(rule), _) => plan.set(rule),
                    (Hover(p), Some(s)) => s.hover.set(p),
                    (Active(p), Some(s)) => s.active.set(p),
                    (FocusVisible(p), Some(s)) => s.focus.set(p),
                    (Disabled(p), Some(s)) => s.disabled.set(p),
                    (d, _) if d.is_button_state() => self.warn(
                        index,
                        "state classes require a built-in <button> without native style transforms",
                    ),
                    (d, _) => style::apply(&mut element, d),
                },
            }
        }
        (element, plan)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_setters_do_not_take_ownership_of_button_interaction() {
        use gpui::{CursorStyle, div};
        static BASE: &[Rule] = &[Rule::Styled(|s| {
            let _ = s.flex().opacity(0.25);
        })];
        let (mut node, states, _) = Styles::from_static(BASE)
            .dynamic("hover:opacity-50", &[])
            .inline(InlineProperty::Opacity, 0.75)
            .button(div(), true);
        assert_eq!(
            node.style(),
            div().cursor_pointer().flex().opacity(0.75).style()
        );
        assert_eq!(states.unwrap().hover.opacity, Some(0.5));

        let (mut node, states, _) = Styles::from_static(BASE)
            .native(|node| node.cursor_text())
            .button(div(), true);
        assert!(states.is_none());
        assert_eq!(node.style().mouse_cursor, Some(CursorStyle::IBeam));
        assert_eq!(node.style().opacity, Some(0.25));
    }

    #[test]
    fn borrowed_button_keeps_states_motion_and_native_ownership() {
        use Rule::{Builtin, Native};
        use gpui::{CursorStyle, div};
        use rui_style::{Motion, Target};
        let plan = Styles::from_static(&[
            Builtin(Declaration::Hover(Paint::Opacity(0.5))),
            Builtin(Declaration::Motion(Motion::Transition(Target::Opacity))),
        ]);
        assert!(matches!(plan.0, Cow::Borrowed(_)) && plan.1.is_empty());
        let (mut button, states, motion) = plan.button(div(), true);
        assert_eq!(button.style().mouse_cursor, Some(CursorStyle::PointingHand));
        assert_eq!(states.unwrap().hover.opacity, Some(0.5));
        assert!(motion.opacity());

        let (mut button, states, _) = Styles::from_static(&[
            Builtin(Declaration::Opacity(0.2)),
            Native(|mut node| {
                assert_eq!(node.style().opacity, Some(0.2));
                node.opacity(0.5)
            }),
            Builtin(Declaration::Opacity(0.8)),
        ])
        .button(div(), true);
        assert!(states.is_none());
        assert_eq!(button.style().opacity, Some(0.8));
        assert_eq!(button.style().mouse_cursor, None);
    }

    #[test]
    fn appending_keeps_the_shared_rules_and_diagnostic_indices_intact() {
        static BASE: &[Rule] = &[Rule::Builtin(Declaration::Opacity(0.2))];
        let plan = Styles::from_static(BASE)
            .at("Panel.rui", 4, 3)
            .dynamic("opacity-50", &[])
            .native(|node| node.opacity(0.6))
            .extend(&[Declaration::Opacity(0.7)])
            .inline(InlineProperty::Opacity, 0.8);
        assert!(matches!(plan.0, Cow::Owned(_)));
        assert!(plan.origin(0).is_none());
        assert_eq!(plan.origin(1).unwrap().line, 4);
        assert_eq!(plan.apply(gpui::div()).style().opacity, Some(0.8));
        assert_eq!(
            Styles::from_static(BASE).apply(gpui::div()).style().opacity,
            Some(0.2)
        );
    }

    #[test]
    fn deferred_diagnostics_keep_the_source_of_each_dynamic_expression() {
        static TABLE: Utilities = &[(
            "bad",
            Utility::Alias(&[Declaration::Hover(Paint::Opacity(0.5))]),
        )];
        let plan = Styles::default()
            .at("src/Panel.rui", 6, 15)
            .dynamic("bad active:opacity-60", TABLE)
            .at("src/Panel.rui", 7, 18)
            .dynamic("p-2", TABLE);
        let locations = (0..plan.0.len())
            .map(|i| {
                let at = plan.origin(i).unwrap();
                (at.line, at.column)
            })
            .collect::<Vec<_>>();
        assert_eq!(locations, [(6, 15), (6, 15), (7, 18)]);
        plan.apply(gpui::div());
    }

    #[test]
    fn pointer_defaults_and_overrides_reach_gpui() {
        use gpui::{CursorStyle::*, div};
        let (mut plain, _, _) = Styles::default().button(div(), true);
        assert_eq!(plain.style().mouse_cursor, Some(PointingHand));
        for (token, expected) in [
            ("cursor-default", Arrow),
            ("cursor-pointer", PointingHand),
            ("cursor-text", IBeam),
            ("cursor-not-allowed", OperationNotAllowed),
        ] {
            for plan in [
                Styles::default().extend(&[rui_style::parse(token).unwrap()]),
                Styles::default().dynamic(token, &[]),
            ] {
                let (mut node, _, _) = plan.button(div(), true);
                assert_eq!(node.style().mouse_cursor, Some(expected));
            }
        }
    }

    #[test]
    fn static_dynamic_and_mixed_preserve_the_same_order() {
        let classes = "flex p-3.5 px-7 w-[123px] text-[#123456]";
        let rules = classes
            .split_whitespace()
            .map(|s| rui_style::parse(s).unwrap())
            .collect::<Vec<_>>();
        let fixed = Styles::default()
            .extend(&rules)
            .inline(InlineProperty::Width, 57usize);
        let dynamic = Styles::default()
            .dynamic(classes, &[])
            .inline(InlineProperty::Width, 57.0);
        let mixed = Styles::default()
            .extend(&rules[..2])
            .dynamic("px-7 w-[123px]", &[])
            .extend(&rules[4..])
            .inline(InlineProperty::Width, 57f32);
        for plan in [fixed, dynamic, mixed] {
            let declarations: Vec<_> = plan
                .0
                .iter()
                .map(|r| match *r {
                    Rule::Builtin(d) => d,
                    _ => panic!("expected built-in rules"),
                })
                .collect();
            assert_eq!(&declarations[..rules.len()], &rules);
            assert_eq!(
                declarations[rules.len()],
                InlineProperty::Width.declaration(57.).unwrap()
            );
        }
    }
}
