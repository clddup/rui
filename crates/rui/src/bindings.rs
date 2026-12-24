//! Fixed view bindings and value-only text reuse. One cache belongs
//! to one keyed Instance. Never retain a Scope, parent entity or event payload.
use crate::task::Publication;
use crate::{
    runtime::{Scope, View},
    task::Instance,
};
use gpui::{
    App, Context, Entity, SharedString, StyleRefinement, WeakEntity, Window, div, prelude::*, px,
};

pub enum FieldRef<'a> {
    Scalar(u128),
    Text(&'a str),
    Opaque,
}

/// A frame never outlives its instance. No element, layout, slot, or callback
/// is retained. A short string can go straight into a fresh GPUI element.
pub struct TextValues<'a> {
    saved: &'a mut Option<Box<[SharedString]>>,
    count: usize,
}

impl TextValues<'_> {
    fn share(&mut self, site: usize, value: &str) -> SharedString {
        // GPUI 0.3 stores short strings inline. This cutoff only decides
        // whether to allocate a cache; correctness is independent of it.
        if value.len() < 24 {
            if let Some(saved) = self.saved {
                saved[site] = SharedString::default();
            }
            return value.into();
        }
        let saved = self
            .saved
            .get_or_insert_with(|| vec![SharedString::default(); self.count].into());
        let slot = &mut saved[site];
        if slot.as_str() != value {
            *slot = value.into();
        }
        slot.clone()
    }

    #[inline]
    pub fn text(&mut self, site: usize, value: &dyn std::any::Any) -> Option<SharedString> {
        let value = value.downcast_ref::<String>()?;
        Some(self.share(site, value))
    }
}

impl Scope<'_> {
    #[doc(hidden)]
    pub fn with_text_values<P, S: 'static>(
        &mut self,
        props: P,
        init: fn(&P) -> S,
        count: usize,
        render: impl FnOnce(&S, P, &mut Scope<'_>, WeakEntity<Instance<S>>, &mut TextValues<'_>) -> View,
    ) -> View {
        self.with_instance(props, init, |instance, props, scope, owner| {
            if !matches!(&instance.publication, Publication::TextValues(Some(s)) if s.len() == count) {
                instance.publication = Publication::TextValues(None);
            }
            let Publication::TextValues(saved) = &mut instance.publication else {
                unreachable!()
            };
            render(
                &instance.state,
                props,
                scope,
                owner,
                &mut TextValues { saved, count },
            )
        })
    }
}

impl<'a> FieldRef<'a> {
    pub fn string(value: &'a dyn std::any::Any) -> Self {
        match value.downcast_ref::<String>() {
            Some(text) => Self::Text(text),
            None => Self::Opaque,
        }
    }
}

enum Saved {
    Scalar(u128),
    Text(String),
}

impl Saved {
    fn new(value: FieldRef<'_>) -> Option<Self> {
        match value {
            FieldRef::Scalar(n) => Some(Self::Scalar(n)),
            FieldRef::Text(s) => Some(Self::Text(s.to_owned())),
            FieldRef::Opaque => None,
        }
    }

    fn matches(&self, next: FieldRef<'_>) -> bool {
        match (self, next) {
            (Self::Scalar(a), FieldRef::Scalar(b)) => *a == b,
            (Self::Text(a), FieldRef::Text(b)) => a == b,
            _ => false,
        }
    }
}

#[inline]
pub fn record_read<T>(reads: &mut u64, bit: u64, value: T) -> T {
    *reads |= bit;
    value
}

type Read<S> = fn(&S, usize) -> FieldRef<'_>;
type Compute<S> = fn(&S, &mut u64) -> String;

pub struct BindingPlan<S: 'static> {
    fields: usize,
    read: Read<S>,
    sites: &'static [TextBinding<S>],
}

impl<S> BindingPlan<S> {
    pub const fn new(fields: usize, read: Read<S>, sites: &'static [TextBinding<S>]) -> Self {
        Self {
            fields,
            read,
            sites,
        }
    }
}

#[derive(Clone, Copy)]
struct Layout {
    width: Option<f32>,
    height: f32,
}

impl Layout {
    fn apply<T: Styled>(self, node: T) -> T {
        let node = match self.width {
            Some(width) => node.w(px(width)),
            None => node.w_full(),
        };
        node.h(px(self.height)).flex_shrink_0()
    }
}

pub struct TextBinding<S> {
    group: usize,
    layout: Layout,
    compute: Compute<S>,
}

impl<S> TextBinding<S> {
    pub const fn new(group: usize, width: Option<f32>, height: f32, compute: Compute<S>) -> Self {
        Self {
            group,
            layout: Layout { width, height },
            compute,
        }
    }
}

struct Leaf {
    layout: Layout,
    text: SharedString,
    #[cfg(feature = "binding-probe")]
    site: usize,
}

impl Render for Leaf {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        #[cfg(feature = "binding-probe")]
        binding_probe::rendered(self.site, self.text.as_str());
        self.layout.apply(div()).child(self.text.clone())
    }
}

struct Slot {
    view: Entity<Leaf>,
    layout: Layout,
}

struct Expression<S> {
    compute: Compute<S>,
    group: usize,
    active: u64,
    value: SharedString,
}

pub(crate) struct Cache<S> {
    read: Read<S>,
    saved: Box<[Option<Saved>]>,
    expressions: Vec<Expression<S>>,
    slots: Vec<Slot>,
}

impl<S: 'static> Cache<S> {
    fn mount(state: &S, plan: BindingPlan<S>, cx: &mut App) -> (Self, bool) {
        // A type alias or shadow can defeat a syntactic type test. Refuse to
        // elide notifications or share expressions unless every type matches.
        let safe = (0..plan.fields).all(|i| !matches!((plan.read)(state, i), FieldRef::Opaque));
        let mut expressions: Vec<Expression<S>> = Vec::with_capacity(plan.sites.len());
        let mut slots = Vec::with_capacity(plan.sites.len());
        for (site, binding) in plan.sites.iter().enumerate() {
            let group = if safe { binding.group } else { site };
            let mut active = 0;
            let value = if group == site {
                (binding.compute)(state, &mut active).into()
            } else {
                expressions[group].value.clone()
            };
            let layout = binding.layout;
            let view = cx.new(|_| Leaf {
                layout,
                text: value.clone(),
                #[cfg(feature = "binding-probe")]
                site,
            });
            slots.push(Slot { view, layout });
            expressions.push(Expression {
                compute: binding.compute,
                group,
                active,
                value,
            });
        }
        let mut cache = Self {
            read: plan.read,
            saved: std::iter::repeat_with(|| None).take(plan.fields).collect(),
            expressions,
            slots,
        };
        if safe {
            cache.snapshot(state, 0);
        }
        (cache, safe)
    }

    pub(crate) fn changes(&self, state: &S) -> u64 {
        let mut dirty = 0u64;
        for (i, saved) in self.saved.iter().enumerate() {
            if let Some(prev) = saved
                && !prev.matches((self.read)(state, i))
            {
                dirty |= 1 << i;
            }
        }
        dirty
    }

    // Unreferenced fields (including potentially large strings) are neither
    // copied nor compared. A newly selected branch reads the current state.
    fn snapshot(&mut self, state: &S, dirty: u64) {
        let active = self
            .expressions
            .iter()
            .fold(0, |bits, expr| bits | expr.active);
        for (i, saved) in self.saved.iter_mut().enumerate() {
            if active & (1 << i) == 0 {
                *saved = None;
            } else if saved.is_none() || dirty & (1 << i) != 0 {
                *saved = Saved::new((self.read)(state, i));
            }
        }
    }

    pub(crate) fn commit(&mut self, state: &S, cx: &mut App) {
        let dirty = self.changes(state);
        if dirty == 0 {
            return;
        }
        for (i, slot) in self.slots.iter().enumerate() {
            let (earlier, rest) = self.expressions.split_at_mut(i);
            let expr = &mut rest[0];
            let next = if expr.group == i {
                if expr.active & dirty == 0 {
                    continue;
                }
                // Equal output after a branch switch still replaces the read set.
                expr.active = 0;
                (expr.compute)(state, &mut expr.active).into()
            } else {
                earlier[expr.group].value.clone()
            };
            if expr.value == next {
                continue;
            }
            expr.value = next;
            slot.view.update(cx, |leaf, cx| {
                leaf.text = expr.value.clone();
                #[cfg(feature = "binding-probe")]
                binding_probe::notified(i);
                cx.notify();
            });
        }
        self.snapshot(state, dirty);
    }
}

pub struct Frame<'a>(&'a [Slot]);

impl Frame<'_> {
    pub fn leaf(&self, site: usize, scope: &mut Scope<'_>) -> View {
        let slot = &self.0[site];
        if scope.inside_boundary() {
            return slot.view.clone().into_any_element();
        }
        scope.with_context(|window, _| {
            if window.is_a11y_active() {
                return slot.view.clone().into_any_element();
            }
            slot.view
                .clone()
                .cached(slot.layout.apply(StyleRefinement::default()))
                .into_any_element()
        })
    }
}

impl Scope<'_> {
    #[doc(hidden)]
    pub fn with_bindings<P, S: 'static>(
        &mut self,
        props: P,
        init: fn(&P) -> S,
        plan: BindingPlan<S>,
        render: impl FnOnce(&S, P, &mut Scope<'_>, WeakEntity<Instance<S>>, Frame<'_>) -> View,
    ) -> View {
        self.with_instance(props, init, |instance, props, scope, owner| {
            let (cache, safe) = match std::mem::take(&mut instance.publication) {
                Publication::Leaves(cache) => (cache, true),
                _ => scope.with_context(|_, cx| {
                    let (cache, safe) = Cache::mount(&instance.state, plan, cx);
                    (Box::new(cache), safe)
                }),
            };
            let view = render(&instance.state, props, scope, owner, Frame(&cache.slots));
            if safe {
                instance.publication = Publication::Leaves(cache);
            }
            view
        })
    }
}

#[cfg(feature = "binding-probe")]
pub mod binding_probe {
    use std::cell::{Cell, RefCell};
    thread_local! {
        static ACTIVE: Cell<bool> = const { Cell::new(false) };
        static RENDERS: RefCell<Vec<(usize, String)>> = const { RefCell::new(Vec::new()) };
        static NOTIFICATIONS: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    }
    pub fn start() {
        ACTIVE.set(true);
        RENDERS.take();
        NOTIFICATIONS.take();
    }
    pub fn stop() {
        ACTIVE.set(false);
        RENDERS.take();
        NOTIFICATIONS.take();
    }
    pub(super) fn rendered(site: usize, text: &str) {
        if ACTIVE.get() {
            RENDERS.with_borrow_mut(|events| events.push((site, text.to_owned())));
        }
    }
    pub(super) fn notified(site: usize) {
        if ACTIVE.get() {
            NOTIFICATIONS.with_borrow_mut(|events| events.push(site));
        }
    }
    pub fn take() -> Vec<(usize, String)> {
        RENDERS.take()
    }
    pub fn take_notifications() -> Vec<usize> {
        NOTIFICATIONS.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Update;
    use gpui::TestAppContext;
    use std::cell::Cell;

    #[test]
    fn text_values_are_lazy_content_checked_and_indexed_per_instance() {
        let mut values = TextValues {
            saved: &mut None,
            count: 2,
        };
        struct ShadowString;
        assert!(values.text(0, &ShadowString).is_none());
        assert_eq!(values.share(0, "短").as_str(), "短");
        assert!(values.saved.is_none());
        let mut input = "示例文件夹".repeat(8);
        let first = values.text(0, &input).unwrap();
        let other = values.text(1, &input).unwrap();
        assert_eq!(
            first.as_ptr(),
            values.text(0, &input.clone()).unwrap().as_ptr()
        );
        input.replace_range(..3, "新");
        let changed = values.text(0, &input).unwrap();
        assert_ne!(first, changed);
        assert_eq!(changed.as_str(), input);
        assert_eq!(other, first);
        assert_eq!(values.share(0, "a").as_str(), "a");
        assert!(values.saved.as_ref().unwrap()[0].is_empty());
        assert_eq!(values.saved.as_ref().unwrap()[1], first);
    }

    #[test]
    #[ignore = "release-only text conversion microbenchmark"]
    fn text_value_cost() {
        use std::{hint::black_box, time::Instant};
        const N: usize = 200_000;
        fn median(pair: &[String; 2], mut convert: impl FnMut(&String) -> SharedString) -> f64 {
            let mut times = [0; 7];
            for t in &mut times {
                let start = Instant::now();
                for i in 0..N {
                    black_box(convert(black_box(&pair[i % 2])));
                }
                *t = start.elapsed().as_nanos();
            }
            times.sort_unstable();
            times[3] as f64 / N as f64
        }
        for (name, left, right) in [
            ("short", "App.rui", "App.rui"),
            (
                "same",
                "试着更换主题色或编辑项目名称",
                "试着更换主题色或编辑项目名称",
            ),
            (
                "changed",
                "任务进度已经更新到 40%",
                "任务进度已经更新到 60%",
            ),
        ] {
            let pair = [left.to_owned(), right.to_owned()];
            let mut values = TextValues {
                saved: &mut None,
                count: 1,
            };
            let plain = median(&pair, |s| s.to_string().into());
            let shared = median(&pair, |s| values.text(0, s).unwrap());
            eprintln!("{name}: plain={plain:.2} ns/value shared={shared:.2} ns/value");
        }
    }

    #[derive(Default)]
    struct State {
        right: bool,
        left_value: String,
        right_value: String,
        reads: Cell<usize>,
    }

    fn value(s: &State, bits: &mut u64) -> String {
        s.reads.update(|n| n + 1);
        if record_read(bits, 1, s.right) {
            record_read(bits, 4, &s.right_value).clone()
        } else {
            record_read(bits, 2, &s.left_value).clone()
        }
    }

    fn plan() -> BindingPlan<State> {
        BindingPlan::new(
            3,
            |s: &State, i| match i {
                0 => FieldRef::Scalar(s.right.into()),
                1 => FieldRef::string(&s.left_value),
                _ => FieldRef::string(&s.right_value),
            },
            const {
                &[
                    TextBinding::new(0, Some(100.), 32., value),
                    TextBinding::new(0, Some(120.), 32., value),
                ]
            },
        )
    }

    #[test]
    fn equal_branch_changes_dependencies_and_duplicate_sites_share_only_the_value() {
        let app = TestAppContext::single();
        app.update(|cx| {
            let mut state = State::default();
            let (mut cache, safe) = Cache::mount(&state, plan(), cx);
            assert!(safe);
            assert_eq!(state.reads.get(), 1);
            assert!(cache.saved[2].is_none());
            assert_ne!(cache.slots[0].view, cache.slots[1].view);
            state.right = true;
            cache.commit(&state, cx);
            assert!(cache.saved[1].is_none());
            assert!(cache.saved[2].is_some());
            state.left_value = "inactive".repeat(1024);
            cache.commit(&state, cx);
            assert_eq!(state.reads.get(), 2);
            state.right_value.push('好');
            cache.commit(&state, cx);
            assert_eq!(state.reads.get(), 3);
            for slot in &cache.slots {
                assert_eq!(slot.view.read(cx).text.as_str(), "好");
            }
        });
    }

    #[test]
    fn opaque_field_rejects_both_reuse_and_deduplication() {
        let app = TestAppContext::single();
        app.update(|cx| {
            let state = State::default();
            let mut plan = plan();
            plan.read = |s, _| FieldRef::string(&s.right);
            let (_, safe) = Cache::mount(&state, plan, cx);
            assert!(!safe);
            assert_eq!(state.reads.get(), 2);
        });
    }

    #[test]
    fn unchanged_preserves_clean_leaves_but_cannot_hide_a_write_on_future_refresh() {
        let app = TestAppContext::single();
        app.update(|cx| {
            let instance = cx.new(|cx| {
                let mut i = Instance::new(State::default(), None);
                i.publication = Publication::Leaves(Box::new(Cache::mount(&i.state, plan(), cx).0));
                i
            });
            instance.update(cx, |i, cx| {
                i.dispatch(cx, |_| Update::Unchanged);
                assert!(matches!(i.publication, Publication::Leaves(_)));
                i.dispatch(cx, |s| {
                    s.left_value.push('a');
                    Update::Unchanged
                });
                assert!(matches!(i.publication, Publication::Plain));
            });
        });
    }
}
