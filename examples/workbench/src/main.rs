rui::components!();

#[cfg(test)]
mod sort_cost;
#[cfg(test)]
mod tests;

fn main() -> std::io::Result<()> {
    let window = rui::Window::new("Rui Kit · 组件工作台")
        .size(980., 676.)
        .min_size(810., 540.);
    rui::run!(window, Workbench::render)
}

#[test]
fn records_icon_is_a_renderable_embedded_asset() {
    use gpui::AssetSource;
    let assets = std::sync::Arc::new(rui::assets!().unwrap());
    let bytes = assets.load("icons/records.svg").unwrap().unwrap();
    gpui::SvgRenderer::new(assets)
        .render_single_frame(&bytes, 2.)
        .unwrap();
}
