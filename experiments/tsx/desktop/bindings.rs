use crate::gpui::{App, Context, Entity, Window, div, prelude::*, px};
use crate::{
    bridge::{Script, Store},
    records::List,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

pub enum Source {
    Native(&'static str),
    Script(usize),
}
type Size = Option<(f32, f32)>;
const PLAN: &[(Source, Size)] = include!(concat!(env!("OUT_DIR"), "/labels.rs"));

pub struct Label {
    pub value: String,
    pub builds: u64,
    size: Size,
}
impl Render for Label {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.builds += 1;
        div()
            .when_some(self.size, |d, (w, h)| {
                d.w(px(w)).h(px(h)).flex().items_center().overflow_hidden()
            })
            .child(self.value.clone())
    }
}

// Coalesce across window occlusion as well as producer bursts. The values
// stay in the shared Store; a hidden window retains only a bit set.
#[derive(Default)]
struct Gate {
    visible: Cell<bool>,
    pending: Cell<u64>,
}
impl Gate {
    fn changes(&self, mask: u64) -> u64 {
        let combined = self.pending.get() | mask;
        if self.visible.get() {
            self.pending.set(0);
            combined
        } else {
            self.pending.set(combined);
            0
        }
    }
}
#[test]
fn hidden_window_gets_a_single_catchup() {
    let gate = Gate::default();
    assert_eq!(gate.changes(1), 0);
    assert_eq!(gate.changes(2), 0);
    assert_eq!(gate.changes(1), 0);
    gate.visible.set(true);
    assert_eq!(gate.changes(0), 3);
    assert_eq!(gate.changes(0), 0);
    assert_eq!(gate.changes(8), 8);
}

pub struct Bindings {
    gate: Gate,
    script: RefCell<Script>,
    store: Store,
    native: Vec<u64>,
    pub list: Entity<List>,
    pub labels: Vec<Entity<Label>>,
    pub updates: Cell<u64>,
    pub crossings: Cell<u64>,
    pub errors: Cell<u64>,
}
impl Bindings {
    pub fn new(script: Script, list: Entity<List>, cx: &mut App) -> Rc<Self> {
        let store = script.store();
        let mut native = Vec::new();
        let labels = PLAN
            .iter()
            .map(|(source, size)| {
                let (mask, value) = match source {
                    Source::Script(i) => (0, script.text(*i).to_owned()),
                    Source::Native(key) => store.field(key),
                };
                native.push(mask);
                cx.new(|_| Label {
                    value,
                    builds: 0,
                    size: *size,
                })
            })
            .collect();
        Rc::new(Self {
            gate: Gate::default(),
            script: RefCell::new(script),
            store,
            native,
            list,
            labels,
            updates: Cell::default(),
            crossings: Cell::default(),
            errors: Cell::default(),
        })
    }
    fn set(&self, index: usize, value: String, cx: &mut App) {
        let label = &self.labels[index];
        if label.read(cx).value != value {
            label.update(cx, |label, cx| {
                label.value = value;
                cx.notify()
            });
            self.updates.set(self.updates.get() + 1);
        }
    }
    fn patch(&self, changes: Result<Option<Vec<usize>>, String>, cx: &mut App) {
        let slots = match changes {
            Ok(None) => return,
            Ok(Some(slots)) => slots,
            Err(e) => {
                eprintln!("JS binding error: {e}");
                self.errors.set(self.errors.get() + 1);
                return;
            }
        };
        self.crossings.set(self.crossings.get() + 1);
        let vm = self.script.borrow();
        for (i, (source, _)) in PLAN.iter().enumerate() {
            if let Source::Script(slot) = source
                && slots.contains(slot)
            {
                self.set(i, vm.text(*slot).to_owned(), cx);
            }
        }
    }
    pub fn observe(self: &Rc<Self>, window: &Window) {
        self.gate.visible.set(window.is_visible());
        let weak = Rc::downgrade(self);
        window
            .observe_window_visibility(move |visibility, _, cx| {
                if let Some(model) = weak.upgrade() {
                    model.gate.visible.set(visibility.is_visible());
                    model.refresh(0, cx);
                }
            })
            .detach();
    }
    pub fn visible(&self) -> bool {
        self.gate.visible.get()
    }
    pub fn refresh(&self, mask: u64, cx: &mut App) {
        let mask = self.gate.changes(mask);
        if mask == 0 {
            return;
        }
        for (i, (source, _)) in PLAN.iter().enumerate() {
            if self.native[i] & mask != 0
                && let Source::Native(key) = source
            {
                self.set(i, self.store.field(key).1, cx);
            }
        }
        let changes = self.script.borrow_mut().refresh(mask);
        self.patch(changes, cx);
    }
    pub fn callback(self: &Rc<Self>, id: usize) -> rui::Callback {
        let weak = Rc::downgrade(self);
        rui::native::callback(move |(), cx| {
            if let Some(this) = weak.upgrade() {
                let changes = this.script.borrow_mut().action(id).map(Some);
                this.patch(changes, cx)
            }
        })
    }
}
pub mod label {
    use super::*;
    pub use rui::native::builder_props as Props;
    #[derive(rui::native::typed_builder::TypedBuilder)]
    #[builder(crate_module_path = ::rui::native::typed_builder, build_method(name = finish_props))]
    pub struct Props {
        pub data: Entity<Label>,
    }
    pub fn render(scope: &mut rui::native::Scope<'_>, props: Props) -> rui::native::View {
        let size = scope.with_context(|_, cx| props.data.read(cx).size);
        if let Some((w, h)) = size
            && crate::cache_enabled()
        {
            return props
                .data
                .cached(div().w(px(w)).h(px(h)).flex_shrink_0().style().clone())
                .into_any_element();
        }
        props.data.into_any_element()
    }
}
