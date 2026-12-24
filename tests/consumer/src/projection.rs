//! Common driver for the desktop probe and the deterministic GPUI test.
use rui::{Callback, Memo, Task};
use rui_kit::{Row, Rows};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Noise,
    Tick,
    Switch,
    Left,
    Right,
    Retarget,
    Invoke,
    Load,
    Wait,
    Cancel,
    Edit,
    Sort,
    Toggle,
    Theme,
}

#[derive(Default, Debug, Clone)]
pub struct Trace {
    pub builds: usize,
    pub calculations: usize,
    pub projections: usize,
    pub items: usize,
    pub slots: usize,
    pub applied: usize,
    pub target: usize,
    pub displayed: (usize, usize),
    pub child: (usize, usize, usize),
    pub first: String,
    pub selected: String,
}

thread_local! {
    static TRACE:RefCell<Trace>=RefCell::default();
    static ACTION:RefCell<Option<Callback<Action>>>=const{RefCell::new(None)};
}

pub fn sample() -> Trace {
    TRACE.with_borrow_mut(|c| {
        let before = c.clone();
        c.builds = 0;
        c.calculations = 0;
        c.items = 0;
        c.projections = 0;
        c.slots = 0;
        before
    })
}
pub fn callback() -> Callback<Action> {
    ACTION.with_borrow(|a| a.clone().expect("mounted callback"))
}

#[derive(Clone, PartialEq)]
pub struct Screen {
    pub tick: usize,
    pub value: usize,
    pub target: usize,
    pub rows: Rows,
    pub selected: String,
    pub show: bool,
    pub theme: bool,
}

fn source(edited: bool) -> Rows {
    Rows::new((0..10_000).map(|i| {
        Row::new(
            i.to_string(),
            [if edited && i == 0 {
                "changed".to_owned()
            } else {
                format!("row {i:05}")
            }],
        )
    }))
}
fn calculate(input: &usize) -> usize {
    TRACE.with_borrow_mut(|c| c.calculations += 1);
    *input
}

pub(crate) struct Model {
    noise: usize,
    tick: usize,
    right: bool,
    a: usize,
    b: usize,
    target: usize,
    rows: Rows,
    selected: String,
    show: bool,
    theme: bool,
    memo: Memo<usize, usize>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            noise: 0,
            tick: 0,
            right: false,
            a: 0,
            b: 0,
            target: 0,
            rows: source(false),
            selected: "0".into(),
            show: true,
            theme: false,
            memo: Memo::new(calculate),
        }
    }
}
impl Model {
    pub fn screen(&self, plain: bool) -> Screen {
        let input = if self.right { self.b } else { self.a };
        if !plain {
            TRACE.with_borrow_mut(|c| c.projections += 1);
        }
        Screen {
            tick: self.tick,
            value: if plain {
                calculate(&input)
            } else {
                self.memo.get(input)
            },
            target: self.target,
            rows: self.rows.clone(),
            selected: self.selected.clone(),
            show: self.show,
            theme: self.theme,
        }
    }
    pub fn apply<S: 'static>(
        &mut self,
        target: usize,
        action: Action,
        plain: bool,
        complete: fn(&mut S, usize),
    ) -> Task<S> {
        match action {
            Action::Noise => self.noise += 1,
            Action::Tick => self.tick += 1,
            Action::Switch => self.right = !self.right,
            Action::Left => self.a += 1,
            Action::Right => self.b += 1,
            Action::Retarget => self.target = 37,
            Action::Invoke => TRACE.with_borrow_mut(|c| c.target = target),
            Action::Load => return Task::run("load", async { 100 }, complete),
            Action::Wait => {
                let result = crate::wait_for_result();
                return Task::run("load", async move { result.await as usize }, complete);
            }
            Action::Cancel => return Task::cancel("load"),
            Action::Edit if plain => self.rows = source(true),
            Action::Edit => {
                self.rows.replace(Row::new("0", ["changed"])).unwrap();
            }
            Action::Sort => self.rows = self.rows.sorted_by(|a, b| b.cells.cmp(&a.cells)),
            Action::Toggle => self.show = !self.show,
            Action::Theme => self.theme = !self.theme,
        }
        ().into()
    }
    pub fn finish(&mut self, n: usize) {
        self.b = n;
        TRACE.with_borrow_mut(|c| c.applied += 1);
    }
}

pub(crate) fn observe(s: &Screen, cb: Callback<Action>) {
    TRACE.with_borrow_mut(|c| {
        c.builds += 1;
        c.displayed = (s.tick, s.value);
        c.first.clone_from(&s.rows.get("0").unwrap().cells[0]);
        c.selected.clone_from(&s.selected);
    });
    ACTION.replace(Some(cb));
}
pub(crate) fn slot(value: usize) -> usize {
    TRACE.with_borrow_mut(|c| c.slots += 1);
    value
}
pub(crate) fn row(index: usize) -> usize {
    TRACE.with_borrow_mut(|c| c.items += 1);
    index
}
pub(crate) fn child(n: usize, value: usize, theme: usize) {
    TRACE.with_borrow_mut(|c| c.child = (n, value, theme));
}
#[cfg(test)]
mod tests;
