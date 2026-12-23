use crate::cart::{MASKS, State};
use rquickjs::{Array, Context, Function, Persistent, Runtime};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};

type Handle = Persistent<Function<'static>>;
type Patch = Vec<(usize, String)>;
type Owner = Rc<RefCell<State>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Rust,
    Schedule,
    Proxy,
}

const FACTORY: &str = include_str!(concat!(env!("OUT_DIR"), "/cart.js"));
include!("engine.rs");

// Only the generated getters and actions call these closures. No arbitrary
// scripts, raw pointers or references borrowed across an engine call.
struct Script {
    dispatch: Handle,
    engine: Rc<Engine>,
    schedule: bool,
}

fn change(owner: &Owner, f: impl FnOnce(&mut State)) -> u32 {
    let mut state = owner.borrow_mut();
    let before = state.keys();
    f(&mut state);
    let mut mask = 0;
    for (i, (a, b)) in before.into_iter().zip(state.keys()).enumerate() {
        if a != b {
            mask |= 1 << i;
        }
    }
    mask
}

impl Script {
    fn new(owner: &Owner, schedule: bool) -> rquickjs::Result<Self> {
        let engine = Engine::open()?;
        let a = owner.clone();
        let b = owner.clone();
        let dispatch = engine.context.with(|cx| {
            let factory = engine.factory.clone().restore(&cx)?;
            let read = Function::new(cx.clone(), move |id: usize| a.borrow().read(id))?;
            let invoke = Function::new(cx.clone(), move |id: usize| change(&b, |s| s.invoke(id)))?;
            let dispatch: Function = factory.call((read, invoke, schedule))?;
            Ok::<_, rquickjs::Error>(Persistent::save(&cx, dispatch))
        })?;
        Ok(Self {
            dispatch,
            engine,
            schedule,
        })
    }
    fn run(&self, event: i32, mask: u32, owner: &Owner) -> rquickjs::Result<Patch> {
        self.engine.context.with(|cx| {
            let function = self.dispatch.clone().restore(&cx)?;
            if self.schedule {
                let slots: u32 = function.call((event, mask))?;
                let state = owner.borrow();
                return Ok((0..MASKS.len())
                    .filter(|i| slots & (1 << i) != 0)
                    .map(|i| (i, state.read(i)))
                    .collect());
            }
            let patch: Array = function.call((event, mask))?;
            patch
                .iter::<Array>()
                .map(|row| {
                    let row = row?;
                    Ok((row.get(0)?, row.get(1)?))
                })
                .collect()
        })
    }
}

pub struct Machine {
    state: Owner,
    script: Option<Script>,
    pub values: Vec<String>,
    pub reads: Vec<usize>,
}
impl Machine {
    pub fn new(mode: Mode) -> Self {
        let state = Rc::new(RefCell::new(State::default()));
        let script = (mode != Mode::Rust).then(|| {
            Script::new(&state, mode == Mode::Schedule).expect("generated .rui accessors")
        });
        let mut model = Self {
            state,
            script,
            values: vec![String::new(); MASKS.len()],
            reads: vec![0; MASKS.len()],
        };
        model.run(-1, i32::MAX as u32);
        model
    }
    pub fn event(&mut self, id: usize) -> Vec<usize> {
        self.run(i32::try_from(id).unwrap(), 0)
    }
    pub fn publish(&mut self, f: impl FnOnce(&mut State)) -> Vec<usize> {
        let mask = change(&self.state, f);
        if mask == 0 {
            return vec![];
        }
        self.run(-1, mask)
    }
    fn run(&mut self, event: i32, mut mask: u32) -> Vec<usize> {
        let patch = if let Some(vm) = &self.script {
            vm.run(event, mask, &self.state)
                .expect("generated dispatcher")
        } else {
            if event >= 0 {
                mask = change(&self.state, |s| s.invoke(event as usize));
            }
            let state = self.state.borrow();
            MASKS
                .iter()
                .enumerate()
                .filter(|(_, deps)| **deps & mask != 0)
                .map(|(i, _)| (i, state.read(i)))
                .collect::<Patch>()
        };
        let mut changed = Vec::new();
        for (i, value) in patch {
            self.reads[i] += 1;
            if self.values[i] != value {
                self.values[i] = value;
                changed.push(i);
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn external_method_operates_on_exact_original_state() {
        let mut m = Machine::new(Mode::Proxy);
        let ptr = std::ptr::from_ref(&*m.state.borrow());
        assert_eq!(m.values, ["2", "25", "50", "¥50", "0"]);
        assert_eq!(m.event(1), [0, 2, 3]);
        assert_eq!(m.state.borrow().quantity, 3);
        assert_eq!(m.values, ["3", "25", "75", "¥70", "0"]);
        crate::pricing::LAST.with(|last| assert_eq!(last.get(), ptr));
        // This mutation deliberately bypasses the notifier. It is visible
        // to the next native getter but cannot schedule its own refresh.
        m.state.borrow_mut().price = 60;
        assert_eq!(m.values[1], "25");
        assert_eq!(m.run(-1, 2), [1, 2, 3]);
        assert_eq!(m.values[3], "¥175");
    }
    #[test]
    fn opaque_rust_method_falls_back_without_patching_same_text() {
        let mut m = Machine::new(Mode::Proxy);
        assert_eq!(m.publish(|s| s.revision += 1), [4]);
        assert_eq!(m.reads, [1, 1, 1, 2, 2]);
        assert!(m.event(0).is_empty());
        assert_eq!(m.reads, [1, 1, 1, 2, 2]);
        assert_eq!(
            m.publish(|s| {
                s.price = 10;
                s.quantity = 4
            }),
            [0, 1, 2, 3]
        );
        assert_eq!(m.values, ["4", "10", "40", "¥35", "1"]);
        assert_eq!(m.reads, [2, 2, 2, 3, 2]);
    }
    #[test]
    fn shared_vm_separate_mounts_release_rust_owners() {
        let mut a = Machine::new(Mode::Proxy);
        let b = Machine::new(Mode::Proxy);
        assert!(Rc::ptr_eq(
            &a.script.as_ref().unwrap().engine,
            &b.script.as_ref().unwrap().engine
        ));
        let weak = Rc::downgrade(&a.state);
        a.event(1);
        assert_eq!(b.values[0], "2");
        drop(a);
        b.script.as_ref().unwrap().engine.context.runtime().run_gc();
        assert!(weak.upgrade().is_none());
        drop(b);
        SHARED.with(|cache| assert!(cache.borrow().upgrade().is_none()));
    }
    #[test]
    fn same_changes_as_native() {
        for mode in [Mode::Proxy, Mode::Schedule] {
            let (mut a, mut b) = (Machine::new(mode), Machine::new(Mode::Rust));
            for i in 0..500 {
                let p = |s: &mut State| {
                    s.price = 10 + i % 19;
                    s.revision = i
                };
                assert_eq!(a.publish(p), b.publish(p));
                let id = usize::from(i % 7 != 0);
                assert_eq!(a.event(id), b.event(id));
                assert_eq!(a.values, b.values);
                assert_eq!(a.reads, b.reads);
            }
        }
    }
}
