rui::components!();

#[cfg(test)]
mod tests;

fn assets() -> std::io::Result<rui::Assets> {
    rui::Assets::default().with("icons/records.svg", include_bytes!("records.svg"))
}

fn main() -> std::io::Result<()> {
    let window = rui::Window::new("Rui Kit · 组件工作台")
        .size(980., 676.)
        .min_size(810., 540.);
    rui::Application::new()
        .assets(assets()?)
        .window(window, Workbench::render)
        .try_run()
}

#[test]
fn records_icon_is_a_renderable_embedded_asset() {
    use gpui::AssetSource;
    let assets = std::sync::Arc::new(assets().unwrap());
    let bytes = assets.load("icons/records.svg").unwrap().unwrap();
    gpui::SvgRenderer::new(assets)
        .render_single_frame(&bytes, 2.)
        .unwrap();
}
