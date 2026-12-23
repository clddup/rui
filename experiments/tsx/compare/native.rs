mod app {
    include!(concat!(env!("OUT_DIR"), "/native.rs"));
}
include!("window.rs");
