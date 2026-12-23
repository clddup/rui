use rui::native::Root;
use rui_kit::{Row, Rows, range_probe};
#[path = "../../src/cart.rs"]
mod cart;
#[allow(dead_code)]
mod bridge {
    include!("../../src/bridge.rs");
    include!("../records/js.rs");
    pub fn scroll_script() -> Result<Script, String> {
        Script::mount(
            scroll_engine()?,
            include_bytes!(concat!(env!("OUT_DIR"), "/scroll.slots")),
        )
    }
    impl Script {
        pub fn change(&mut self, id: usize, key: &str) -> Result<(), String> {
            self.invoke(i32::try_from(id).map_err(|e| e.to_string())?, Some(key))
        }
    }
}
mod native {
    include!(concat!(env!("OUT_DIR"), "/scroll_native.rs"));
}
mod script {
    include!(concat!(env!("OUT_DIR"), "/scroll_script.rs"));
}

include!("driver.rs");
include!("../records/adapter.rs");
fn init(cx: &mut gpui::App) {
    rui::native::init(cx);
}
fn js_calls() -> usize {
    bridge::JS_CALLS.get()
}
fn script_mode(kind: &str) -> bool {
    assert!(matches!(kind, "native" | "script" | "full"));
    kind != "native"
}
fn open(
    cx: &mut HeadlessAppContext,
    bounds: gpui::Size<gpui::Pixels>,
    rows: Rows,
    js: bool,
) -> Result<AnyWindowHandle> {
    let w = cx
        .open_window(bounds, |w, cx| {
            cx.new(|cx| {
                if js {
                    Root::mount_with(script::render, script::Props { rows }, w, cx)
                } else {
                    Root::mount_with(native::render, native::Props { rows }, w, cx)
                }
            })
        })?
        .into();
    Ok(w)
}
