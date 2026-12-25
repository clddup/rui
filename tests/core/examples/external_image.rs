//! cargo run -p rui-core-probe --example external_image -- /path/to/profile.json
use rui_core_probe::ExternalImage;
use std::{env, io};

fn main() -> io::Result<()> {
    let config = env::args_os().nth(1).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "expected a profile.json path")
    })?;
    rui::Application::new()
        .assets(rui::assets!()?)
        .window_with(
            rui::Window::new("外置头像").size(360., 200.),
            ExternalImage::render,
            ExternalImage::Props::open(config.into()),
        )
        .try_run()
}
