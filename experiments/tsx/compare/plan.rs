#[path = "../src/cart.rs"]
mod cart;
#[allow(dead_code)]
mod bridge {
    include!("../src/bridge.rs");
    pub fn bench(dynamic: bool) {
        let source = if dynamic {
            include_str!(concat!(env!("OUT_DIR"), "/Dynamic.js"))
        } else {
            include_str!(concat!(env!("OUT_DIR"), "/App.js"))
        };
        let engine = Engine::new(source).unwrap();
        let make = || {
            Script::mount(
                engine.clone(),
                include_bytes!(concat!(env!("OUT_DIR"), "/slots.txt")),
            )
            .unwrap()
        };
        let heap = || {
            let rt = engine.context.runtime();
            rt.run_gc();
            rt.memory_usage().memory_used_size
        };
        let mut vm = make();
        for i in 0..14 {
            let start = Instant::now();
            for _ in 0..1000 {
                for action in [1, 2, 3] {
                    vm.dispatch(action).unwrap();
                    std::hint::black_box((vm.text(1), vm.text(4), vm.flag(5)));
                }
            }
            let ns = start.elapsed().as_nanos() / 3000;
            assert_eq!(vm.text(1), "1");
            if i >= 2 {
                println!("event,{ns}")
            }
        }
        let single = heap();
        let keep: Vec<_> = (0..200).map(|_| make()).collect();
        let many = heap();
        drop(keep);
        println!("heap,{single},{many},{}", heap());
    }
}
fn main() {
    bridge::bench(std::env::args().nth(1).unwrap() == "dynamic");
}
