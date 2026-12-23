mod cart {
    include!(concat!(env!("OUT_DIR"), "/cart.rs"));
}
mod bench;
mod pricing;
mod proxy;
mod ui;
fn main() {
    if std::env::args().any(|s| s == "--bench") {
        bench::run()
    } else {
        ui::open()
    }
}
