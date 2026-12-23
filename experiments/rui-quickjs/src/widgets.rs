use crate::proxy::{Machine, Mode};
use rui::native::gpui::{App, Context, Entity, Window, prelude::*};
use std::{cell::RefCell, rc::Rc};
pub struct Label {
    value: String,
    pub painted: Option<String>,
}
impl Render for Label {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        self.painted = Some(self.value.clone());
        self.value.clone()
    }
}
pub mod label {
    pub struct Props {
        pub data: super::Entity<super::Label>,
    }
    pub fn render(_: &mut rui::native::Scope<'_>, props: Props) -> rui::native::View {
        rui::native::gpui::IntoElement::into_any_element(props.data)
    }
}
pub struct Model {
    pub machine: RefCell<Machine>,
    pub labels: Vec<Entity<Label>>,
}
impl Model {
    pub fn new(mode: Mode, cx: &mut App) -> Rc<Self> {
        let machine = Machine::new(mode);
        let labels = machine
            .values
            .iter()
            .map(|v| {
                cx.new(|_| Label {
                    value: v.clone(),
                    painted: None,
                })
            })
            .collect();
        Rc::new(Self {
            machine: RefCell::new(machine),
            labels,
        })
    }
    pub fn update(&self, cx: &mut App, f: impl FnOnce(&mut Machine) -> Vec<usize>) {
        let mut machine = self.machine.borrow_mut();
        let changed = f(&mut machine);
        println!(
            "changed={changed:?} values={:?} reads={:?}",
            machine.values, machine.reads
        );
        for i in changed {
            self.labels[i].update(cx, |label, cx| {
                label.value.clone_from(&machine.values[i]);
                cx.notify();
            });
        }
    }
    pub fn callback(self: &Rc<Self>, id: usize) -> rui::Callback {
        let weak = Rc::downgrade(self);
        rui::native::callback(move |(), cx| {
            if let Some(model) = weak.upgrade() {
                model.update(cx, |m| m.event(id))
            }
        })
    }
}
