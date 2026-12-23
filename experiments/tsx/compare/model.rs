#[path = "../src/bridge.rs"]
mod bridge;
#[path = "../src/cart.rs"]
mod cart;
use std::{hint::black_box, time::Instant};
#[allow(dead_code)]
mod native {
    include!(concat!(env!("OUT_DIR"), "/native.rs"));

    // Compute and consume the same six dynamic values as the generated UI.
    pub fn model() -> impl FnMut(usize) {
        let mut state = State::default();
        move |id| {
            state.click(id);
            std::hint::black_box((
                state.quantity == 1,
                state.quantity.to_string(),
                state.quantity == 9,
                if state.gift { "已选择" } else { "未选择" }.to_owned(),
                format!("合计   {}", crate::cart::total(2500, state.quantity)),
                state.quantity == 1 && !state.gift,
            ));
        }
    }
}
fn script() -> impl FnMut(usize) {
    let mut vm = bridge::Script::open().unwrap();
    move |id| {
        vm.dispatch(id).unwrap();
        black_box((
            vm.flag(0),
            vm.text(1),
            vm.flag(2),
            vm.text(3).to_owned(),
            vm.text(4),
            vm.flag(5),
        ));
    }
}
fn instances<T>(init: impl Fn() -> T) {
    let mut v = Vec::with_capacity(100);
    for count in [0, 1, 10, 50, 100] {
        let start = Instant::now();
        while v.len() < count {
            v.push(init());
        }
        let ns = start.elapsed().as_nanos();
        println!("{count},{ns}");
        let mut input = String::new();
        assert!(std::io::stdin().read_line(&mut input).unwrap() > 0);
        black_box(&v);
    }
}
fn measure(f: &mut impl FnMut(usize)) -> f64 {
    let start = Instant::now();
    for _ in 0..1000 {
        for i in [1, 2, 3] {
            f(black_box(i));
        }
    }
    start.elapsed().as_nanos() as f64 / 3000.
}
fn main() {
    match std::env::args().nth(1).as_deref() {
        Some("native") => return instances(native::model),
        Some("script") => return instances(script),
        _ => {}
    }
    let (mut a, mut b) = (native::model(), script());
    for i in 0..32 {
        let (aa, bb) = if i % 2 == 0 {
            (measure(&mut a), measure(&mut b))
        } else {
            let bb = measure(&mut b);
            (measure(&mut a), bb)
        };
        if i >= 2 {
            println!("{i},{aa},{bb}");
        }
    }
}
