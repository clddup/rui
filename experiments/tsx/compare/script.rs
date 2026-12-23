#[path = "../src/bridge.rs"]
mod bridge;
mod app {
    include!(concat!(env!("OUT_DIR"), "/app.rs"));
}
include!("window.rs");
