use crate::cart::{ALL, SLOTS, State};
use rquickjs::{Array, Context, Function, Persistent, Runtime};
use std::{
    cell::RefCell,
    rc::{Rc, Weak},
};
type Handle = Persistent<Function<'static>>;
const FACTORY: &str = include_str!(concat!(env!("OUT_DIR"), "/view.js"));
include!("../src/engine.rs");

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Opaque,
    Tracked,
}

fn change(state: &RefCell<State>, f: impl FnOnce(&mut State)) -> u32 {
    let mut state = state.borrow_mut();
    let before = state.keys();
    f(&mut state);
    before
        .into_iter()
        .zip(state.keys())
        .enumerate()
        .fold(0, |bits, (i, (a, b))| bits | (u32::from(a != b) << i))
}

pub struct Machine {
    handle: Handle,
    engine: Rc<Engine>,
    state: Rc<RefCell<State>>,
    pub values: Vec<String>,
    pub reads: [usize; SLOTS],
    pub deps: [u32; SLOTS],
}
impl Machine {
    pub fn new(mode: Mode) -> Self {
        let state = Rc::new(RefCell::new(State::default()));
        let (a, b, c) = (state.clone(), state.clone(), state.clone());
        let engine = Engine::open().unwrap();
        let handle = engine
            .context
            .with(|cx| -> rquickjs::Result<_> {
                let factory = engine.factory.clone().restore(&cx)?;
                // rquickjs 0.14's u32 -> i32 -> u32 round trip also succeeds
                // for negative i32 values. Every u32 fits exactly in a JS double.
                let field =
                    Function::new(cx.clone(), move |id: usize| f64::from(a.borrow().field(id)))?;
                let method = Function::new(cx.clone(), move |id: usize| {
                    b.borrow()
                        .method(id, mode == Mode::Tracked)
                        .map(f64::from)
                        .to_vec()
                })?;
                let invoke =
                    Function::new(cx.clone(), move |id: usize| change(&c, |s| s.invoke(id)))?;
                let handle: Function = factory.call((field, method, invoke))?;
                Ok(Persistent::save(&cx, handle))
            })
            .unwrap();
        let mut model = Self {
            handle,
            engine,
            state,
            values: vec![String::new(); SLOTS],
            reads: [0; SLOTS],
            deps: [0; SLOTS],
        };
        model.run(-1, ALL);
        model
    }
    fn run(&mut self, event: i32, mask: u32) -> Vec<usize> {
        self.engine
            .context
            .with(|cx| -> rquickjs::Result<_> {
                let dispatch = self.handle.clone().restore(&cx)?;
                let patch: Array = dispatch.call((event, mask))?;
                let mut changed = vec![];
                for row in patch.iter::<Array>() {
                    let row = row?;
                    let i: usize = row.get(0)?;
                    let value: String = row.get(1)?;
                    self.reads[i] += 1;
                    self.deps[i] = row.get(2)?;
                    if self.values[i] != value {
                        self.values[i] = value;
                        changed.push(i);
                    }
                }
                Ok(changed)
            })
            .unwrap()
    }
    pub fn event(&mut self, id: usize) -> Vec<usize> {
        self.run(id.try_into().unwrap(), 0)
    }
    pub fn publish(&mut self, f: impl FnOnce(&mut State)) -> Vec<usize> {
        let mask = change(&self.state, f);
        if mask == 0 {
            return vec![];
        }
        self.run(-1, mask)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unsigned_field_and_method_do_not_turn_negative() {
        for mode in [Mode::Opaque, Mode::Tracked] {
            let mut m = Machine::new(mode);
            for x in [i32::MAX as u32, 1 << 31, 2_479_403_867, u32::MAX] {
                m.publish(|s| {
                    s.flat = true;
                    s.fixed = x;
                });
                assert_eq!(m.values, m.state.borrow().reference());
                assert_eq!(m.values[5], x.to_string());
            }
        }
    }
    #[test]
    fn dynamically_detach_inactive_branch_even_when_value_is_equal() {
        for mode in [Mode::Opaque, Mode::Tracked] {
            let mut m = Machine::new(mode);
            let method = |bits| if mode == Mode::Opaque { ALL } else { bits };
            assert_eq!(&m.deps[4..6], &[11, method(11)]);
            assert_eq!(m.publish(|s| s.fixed = 50), [3]);
            assert_eq!(m.event(0), [0]); // same displayed amount, new sources
            assert_eq!(&m.deps[4..6], &[12, method(12)]);
            let before = m.reads;
            assert_eq!(m.event(1), [2]);
            assert_eq!(m.publish(|s| s.revision += 1), [6]);
            assert_eq!(m.reads[4], before[4]);
            assert_eq!(
                m.reads[5] - before[5],
                if mode == Mode::Opaque { 2 } else { 0 }
            );
            assert_eq!(m.event(2), [3, 4, 5]);
            assert_eq!(m.event(0), [0, 4, 5]);
            assert_eq!(m.values[4], "52");
            assert_eq!(&m.deps[4..6], &[11, method(11)]);
        }
    }
    #[test]
    fn one_recalculation_for_a_multi_field_change_and_none_for_noop() {
        let mut m = Machine::new(Mode::Tracked);
        assert_eq!(
            m.publish(|s| {
                s.price = 42;
                s.quantity = 4;
                s.fixed = 52
            }),
            [1, 2, 3, 4, 5]
        );
        assert_eq!(m.reads, [1, 2, 2, 2, 2, 2, 1]);
        assert!(m.publish(|s| s.price = 42).is_empty());
        assert_eq!(m.reads, [1, 2, 2, 2, 2, 2, 1]);
        assert_eq!(m.values[4], "168");
    }
    #[test]
    fn generated_js_matches_original_rust_and_separates_instances() {
        let mut a = Machine::new(Mode::Opaque);
        let mut b = Machine::new(Mode::Tracked);
        assert!(Rc::ptr_eq(&a.engine, &b.engine));
        let mut x = 42u32;
        for i in 1..=10_000 {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            let mutate = |s: &mut State| match x % 6 {
                0 => s.price = (x >> 8) % 1000,
                1 => s.fixed = x,
                2 => s.quantity = (x >> 8) % 20,
                3 => s.flat = !s.flat,
                4 => s.revision = i,
                _ => {
                    s.flat = !s.flat;
                    s.fixed = x;
                    s.price = 5;
                    s.quantity = 3;
                }
            };
            assert_eq!(a.publish(mutate), b.publish(mutate));
            assert_eq!(a.values, b.values);
            assert_eq!(a.values, a.state.borrow().reference());
            assert_eq!(b.deps[4], b.deps[5]);
            assert_eq!(b.reads[4], b.reads[5]);
        }
        println!(
            "10k reads JS={} opaque={} traced={}",
            a.reads[4], a.reads[5], b.reads[5]
        );
        let old = b.values.clone();
        a.event(0);
        assert_eq!(old, b.values);
    }
}
