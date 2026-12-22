fn main() {
    // Match rui-build's live profile gate, including dev profiles that override
    // debug-assertions. Normal builds contain no file watcher.
    println!("cargo:rustc-check-cfg=cfg(rui_live)");
    println!("cargo:rerun-if-env-changed=RUI_LIVE_PACKAGE");
    if std::env::var("PROFILE").as_deref() == Ok("debug")
        && std::env::var_os("RUI_LIVE_PACKAGE").is_some()
    {
        println!("cargo:rustc-cfg=rui_live");
    }
}
